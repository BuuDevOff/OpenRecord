//! Adding an input heard at once, and removing one (TASK.md 6.2,
//! ADR-0323): what Settings > Audio does with a microphone, a playback
//! device or an application.

use openrecord_domain::audio_routing::limits::MAX_NAME_CHARS;
use openrecord_domain::audio_routing::{
    validate, DeviceRef, InputId, InputKind, NodeRef, RoutingCommand, RoutingDocument, TapPoint,
};

use super::{AudioRoutingError, AudioRoutingService, EditOutcome};

/// Whether two inputs capture the same thing. A device is the same under
/// another remembered name.
#[must_use]
pub fn same_capture(a: &InputKind, b: &InputKind) -> bool {
    let same = |a: &DeviceRef, b: &DeviceRef| a.endpoint_id == b.endpoint_id;
    match (a, b) {
        (InputKind::Capture(a), InputKind::Capture(b))
        | (InputKind::Loopback(a), InputKind::Loopback(b)) => same(a, b),
        (InputKind::Application { executable: a }, InputKind::Application { executable: b }) => {
            a.eq_ignore_ascii_case(b)
        }
        (a, b) => a == b,
    }
}

/// `name` as the routing takes it: trimmed, without control characters
/// and as much of it as fits.
fn input_name(name: &str) -> String {
    let fitted: String = name
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_NAME_CHARS)
        .collect();
    fitted.trim_end().to_owned()
}

/// The command that adds an input of `kind` to `draft`, fed after its
/// fader into the Master bus, if there is one.
fn add_command(draft: &mut RoutingDocument, name: String, kind: InputKind) -> RoutingCommand {
    let add = draft.add_input_command(name, kind);
    let master = draft.master().map(|bus| NodeRef::Bus(bus.id));
    match (&add, master) {
        (RoutingCommand::AddInput { input, .. }, Some(master)) => {
            let from = NodeRef::Input(input.id);
            let connect = draft.connect_command(from, master, TapPoint::PostFader);
            RoutingCommand::Batch(vec![add, connect])
        }
        _ => add,
    }
}

impl AudioRoutingService {
    /// Add an input named `name` that captures `kind`, sent to the Master
    /// bus after its fader, as one undo step. An input that captures the
    /// same thing already changes nothing: two would be heard twice.
    ///
    /// # Errors
    ///
    /// [`AudioRoutingError::NoRoom`] when the routing is valid and could
    /// not hold the input: nothing changes then. The other errors of an
    /// edit (storage, engine).
    pub fn add_input(&self, name: &str, kind: InputKind) -> Result<EditOutcome, AudioRoutingError> {
        let mut full = None;
        let outcome = self.edit_with(|draft| {
            if draft.inputs.iter().any(|i| same_capture(&i.kind, &kind)) {
                return None;
            }
            let valid = validate(draft).is_ok();
            let command = add_command(draft, input_name(name), kind);
            let mut with = draft.clone();
            command.apply(&mut with).ok()?;
            // A draft the user left invalid stays pending as it was.
            match validate(&with) {
                Err(issues) if valid => {
                    full = Some(issues);
                    None
                }
                _ => Some(command),
            }
        })?;
        match full {
            Some(issues) => Err(AudioRoutingError::NoRoom(issues)),
            None => Ok(outcome),
        }
    }

    /// Remove `input` with its connections, its effects and its place in
    /// the channels' mixes, as one undo step.
    ///
    /// # Errors
    ///
    /// An input the draft does not have, and the errors of an edit.
    pub fn remove_input(&self, input: InputId) -> Result<EditOutcome, AudioRoutingError> {
        self.edit(&RoutingCommand::Remove {
            node: NodeRef::Input(input),
        })
    }
}

#[cfg(test)]
mod tests {
    use openrecord_domain::audio_routing::limits::MAX_INPUTS;

    use super::super::tests::rig;
    use super::*;
    use crate::ports::audio_engine::SourceKey;

    fn microphone(id: &str) -> InputKind {
        InputKind::Capture(DeviceRef {
            endpoint_id: id.into(),
            name_hint: Some(format!("The {id}")),
            stable_id: None,
        })
    }

    #[test]
    fn an_input_added_feeds_master_and_leaves_in_one_step_each() {
        let rig = rig();
        let service = &rig.service;
        let before = service.document();
        let outcome = service.add_input("  Line in\n", microphone("line"));
        assert_eq!(outcome.unwrap(), EditOutcome::Applied);
        let document = service.document();
        let added = document.inputs.last().unwrap();
        assert_eq!(added.name, "Line in");
        assert_eq!(added.kind, microphone("line"));
        let master = document.master().unwrap().id;
        let feeds: Vec<NodeRef> = document
            .connections
            .iter()
            .filter(|c| c.from == NodeRef::Input(added.id))
            .map(|c| c.to)
            .collect();
        assert_eq!(feeds, [NodeRef::Bus(master)]);
        // The engine has its source.
        let key = SourceKey(added.id.get());
        assert!(rig.engine.last().sources.iter().any(|s| s.key == key));

        let id = added.id;
        assert_eq!(service.remove_input(id).unwrap(), EditOutcome::Applied);
        assert_eq!(service.document().inputs, before.inputs);
        service.undo().unwrap();
        assert_eq!(service.document(), document);
        service.undo().unwrap();
        assert_eq!(service.document().connections, before.connections);
        assert!(service.remove_input(id).is_err());
    }

    #[test]
    fn the_same_capture_is_not_added_twice() {
        let rig = rig();
        let service = &rig.service;
        let app = |executable: &str| InputKind::Application {
            executable: executable.into(),
        };
        service.add_input("Game", app("game.exe")).unwrap();
        service.add_input("Mic", microphone("mic")).unwrap();
        let count = service.document().inputs.len();
        let mut renamed = microphone("mic");
        if let InputKind::Capture(device) = &mut renamed {
            device.name_hint = Some("Another name".into());
        }
        for kind in [app("GAME.EXE"), renamed, InputKind::DefaultLoopback] {
            assert_eq!(
                service.add_input("Again", kind).unwrap(),
                EditOutcome::Unchanged
            );
        }
        assert_eq!(service.document().inputs.len(), count);
        // The default microphone and one device are two choices.
        service.add_input("Mic", InputKind::DefaultCapture).unwrap();
        assert_eq!(service.document().inputs.len(), count + 1);
    }

    #[test]
    fn a_full_routing_refuses_an_input_and_stays_editable() {
        let rig = rig();
        let service = &rig.service;
        for index in service.document().inputs.len()..MAX_INPUTS {
            let kind = microphone(&format!("mic {index}"));
            service.add_input("Mic", kind).unwrap();
        }
        let full = service.document();
        let refused = service.add_input("One more", InputKind::DefaultCapture);
        assert!(matches!(refused, Err(AudioRoutingError::NoRoom(_))));
        assert_eq!(service.draft(), full);
        assert_eq!(service.issues(), []);
    }
}

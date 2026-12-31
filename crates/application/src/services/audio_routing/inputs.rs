//! Adding an input heard at once, giving it another device, and removing
//! it (TASK.md 6.2, ADR-0323); adding a device output that plays the
//! whole mix, and removing it (ADR-0361): what the audio devices of
//! Settings > Audio and of the mixer do.

use openrecord_domain::audio_routing::limits::MAX_NAME_CHARS;
use openrecord_domain::audio_routing::{
    monitor_feedback, validate, BusId, BusKind, ChannelLayout, DeviceRef, Input, InputId,
    InputKind, MonitorError, NodeRef, RoutingCommand, RoutingDocument, TapPoint,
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
/// fader into the Master bus, if there is one, and into each device
/// output that hears every input of Master: one that plays the whole mix
/// goes on playing it whole.
fn add_command(draft: &mut RoutingDocument, name: String, kind: InputKind) -> RoutingCommand {
    let add = draft.add_input_command(name, kind);
    let master = draft.master().map(|bus| NodeRef::Bus(bus.id));
    match (&add, master) {
        (RoutingCommand::AddInput { input, .. }, Some(master)) => {
            let from = NodeRef::Input(input.id);
            let whole: Vec<NodeRef> = whole_outputs(draft).into_iter().map(NodeRef::Bus).collect();
            let mut commands = vec![add];
            commands.extend(
                std::iter::once(master)
                    .chain(whole)
                    .map(|to| draft.connect_command(from, to, TapPoint::PostFader)),
            );
            RoutingCommand::Batch(commands)
        }
        _ => add,
    }
}

/// The inputs connected to `bus` directly, in the document's order.
fn inputs_of(document: &RoutingDocument, bus: BusId) -> Vec<InputId> {
    let feeds = |input: InputId| {
        document
            .connections
            .iter()
            .any(|c| c.from == NodeRef::Input(input) && c.to == NodeRef::Bus(bus))
    };
    let inputs = document.inputs.iter().map(|input| input.id);
    inputs.filter(|input| feeds(*input)).collect()
}

/// The device outputs that hear every input Master hears, when it hears
/// any.
fn whole_outputs(document: &RoutingDocument) -> Vec<BusId> {
    let Some(master) = document.master() else {
        return Vec::new();
    };
    let heard = inputs_of(document, master.id);
    if heard.is_empty() {
        return Vec::new();
    }
    let outputs = document.buses.iter().filter(|b| b.kind == BusKind::Output);
    outputs
        .map(|bus| bus.id)
        .filter(|bus| {
            let of_bus = inputs_of(document, *bus);
            heard.iter().all(|input| of_bus.contains(input))
        })
        .collect()
}

/// The name `input` has once it captures `kind`: a name that was only its
/// device's follows the device, one the user gave stays.
fn name_after(input: &Input, kind: &InputKind) -> String {
    let device = |kind: &InputKind| match kind {
        InputKind::Capture(device) | InputKind::Loopback(device) => device.name_hint.clone(),
        _ => None,
    };
    match (device(&input.kind), device(kind)) {
        (Some(old), Some(new)) if input_name(&old) == input.name => input_name(&new),
        _ => input.name.clone(),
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
        crate::services::breadcrumbs::leave(
            crate::services::breadcrumbs::Breadcrumb::adding_audio_input(&kind),
        );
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

    /// Make `input` capture `kind` instead, keeping its fader, effects,
    /// connections and delay, as one undo step. What another input
    /// captures already is refused, as two would be heard twice; the same
    /// again changes nothing.
    ///
    /// # Errors
    ///
    /// [`AudioRoutingError::AlreadyCaptured`] for what another input
    /// captures, [`AudioRoutingError::Monitor`] for an input the draft
    /// does not have or a monitored one that would record the monitoring
    /// device; nothing changes then. The other errors of an edit
    /// (storage, engine).
    pub fn set_input_capture(
        &self,
        input: InputId,
        kind: InputKind,
    ) -> Result<EditOutcome, AudioRoutingError> {
        let mut refused = None;
        let outcome = self.edit_with(|draft| {
            let Some(current) = draft.inputs.iter().find(|i| i.id == input) else {
                refused = Some(MonitorError::UnknownInput(input).into());
                return None;
            };
            if same_capture(&current.kind, &kind) {
                return None;
            }
            let others = draft.inputs.iter().filter(|other| other.id != input);
            if let Some(other) = others.into_iter().find(|i| same_capture(&i.kind, &kind)) {
                refused = Some(AudioRoutingError::AlreadyCaptured(other.name.clone()));
                return None;
            }
            let next = Input {
                name: name_after(current, &kind),
                kind,
                ..current.clone()
            };
            let feedback = monitor_feedback(draft, &next);
            if let (true, Some(reason)) = (next.monitor.is_monitored(), feedback) {
                let name = next.name;
                refused = Some(
                    MonitorError::Feedback {
                        input,
                        name,
                        reason,
                    }
                    .into(),
                );
                return None;
            }
            Some(RoutingCommand::UpdateInput(Box::new(next)))
        })?;
        match refused {
            Some(error) => Err(error),
            None => Ok(outcome),
        }
    }

    /// Add a device output named `name` that plays on `device` what
    /// Master hears: each of its inputs, connected one by one so that an
    /// input recording `device` is kept off it alone and the others are
    /// heard. One undo step.
    ///
    /// # Errors
    ///
    /// [`AudioRoutingError::NoRoom`] when the routing is valid and could
    /// not hold the output: nothing changes then. The other errors of an
    /// edit (storage, engine).
    pub fn add_device_output(
        &self,
        name: &str,
        device: &DeviceRef,
    ) -> Result<EditOutcome, AudioRoutingError> {
        let mut full = None;
        let outcome = self.edit_with(|draft| {
            let valid = validate(draft).is_ok();
            let mut with = draft.clone();
            let add =
                draft.add_bus_command(input_name(name), BusKind::Output, ChannelLayout::Stereo);
            let RoutingCommand::AddBus { bus, .. } = &add else {
                return None;
            };
            let bus = bus.id;
            let heard = draft.master().map(|master| inputs_of(draft, master.id));
            let mut commands = vec![add];
            for input in heard.unwrap_or_default() {
                let (from, to) = (NodeRef::Input(input), NodeRef::Bus(bus));
                commands.push(draft.connect_command(from, to, TapPoint::PostFader));
            }
            for command in &commands {
                command.apply(&mut with).ok()?;
            }
            let play = with
                .device_output_command(bus, Some(device.clone()))
                .ok()??;
            play.apply(&mut with).ok()?;
            commands.push(play);
            match validate(&with) {
                Err(issues) if valid => {
                    full = Some(issues);
                    None
                }
                _ => Some(RoutingCommand::Batch(commands)),
            }
        })?;
        match full {
            Some(issues) => Err(AudioRoutingError::NoRoom(issues)),
            None => Ok(outcome),
        }
    }

    /// Remove the device output `bus` with its connections and effects,
    /// as one undo step: its device is closed.
    ///
    /// # Errors
    ///
    /// A bus the draft does not have, and the errors of an edit.
    pub fn remove_device_output(&self, bus: BusId) -> Result<EditOutcome, AudioRoutingError> {
        self.edit(&RoutingCommand::Remove {
            node: NodeRef::Bus(bus),
        })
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
    use openrecord_domain::audio_routing::limits::{MAX_DEVICE_OUTPUTS, MAX_INPUTS};
    use openrecord_domain::audio_routing::MonitorMode;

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

    #[test]
    fn an_input_takes_another_device_and_keeps_the_rest() {
        let rig = rig();
        let service = &rig.service;
        service.add_input("The line", microphone("line")).unwrap();
        let line = service.document().inputs[1].clone();
        service.set_input_sync_offset(line.id, 40, None).unwrap();
        let feeds = service.document().connections;
        service
            .set_input_capture(line.id, microphone("usb"))
            .unwrap();
        let now = service.document();
        assert_eq!(now.inputs[1].kind, microphone("usb"));
        // Named after its device: the name follows it.
        assert_eq!(now.inputs[1].name, "The usb");
        assert_eq!(now.inputs[1].sync_offset_ms, 40);
        assert_eq!(now.connections, feeds);
        service.undo().unwrap();
        assert_eq!(service.document().inputs[1].name, "The line");

        // What Desktop Audio captures already is refused in its name.
        let same = service.set_input_capture(line.id, InputKind::DefaultLoopback);
        let desktop = now.inputs[0].name.clone();
        assert!(matches!(same, Err(AudioRoutingError::AlreadyCaptured(name)) if name == desktop));
        // A monitored input may not record the monitoring device.
        service
            .set_input_monitoring(line.id, MonitorMode::MonitorOnly)
            .unwrap();
        let phones = DeviceRef {
            endpoint_id: "phones".into(),
            name_hint: None,
            stable_id: None,
        };
        service.set_monitoring_device(Some(&phones)).unwrap();
        assert!(matches!(
            service.set_input_capture(line.id, InputKind::Loopback(phones.clone())),
            Err(AudioRoutingError::Monitor(_))
        ));
        // The monitoring device twice is refused, and leaves nothing
        // pending.
        assert!(matches!(
            service.set_monitoring_devices(Some(&phones), std::slice::from_ref(&phones)),
            Err(AudioRoutingError::NoRoom(_))
        ));
        assert_eq!(service.draft(), service.document());
    }

    #[test]
    fn an_output_plays_the_whole_mix_and_goes_on_doing_so() {
        let rig = rig();
        let service = &rig.service;
        let device = |id: &str| DeviceRef {
            endpoint_id: id.into(),
            name_hint: None,
            stable_id: None,
        };
        service
            .add_device_output("Cable", &device("cable"))
            .unwrap();
        let document = service.document();
        let output = document.buses.last().unwrap().id;
        assert_eq!(document.device_output(output), Some(&device("cable")));
        assert_eq!(inputs_of(&document, output).len(), 1);

        // A source added later is heard there too.
        service.add_input("Line", microphone("line")).unwrap();
        assert_eq!(inputs_of(&service.document(), output).len(), 2);
        service.undo().unwrap();
        service.undo().unwrap();
        assert_eq!(service.document().buses.len(), document.buses.len() - 1);

        for index in 0..MAX_DEVICE_OUTPUTS {
            let id = format!("cable {index}");
            service.add_device_output(&id, &device(&id)).unwrap();
        }
        let more = service.add_device_output("One more", &device("more"));
        assert!(matches!(more, Err(AudioRoutingError::NoRoom(_))));
        let last = service.document().buses.last().unwrap().id;
        service.remove_device_output(last).unwrap();
        assert_eq!(service.document().device_output(last), None);
    }
}

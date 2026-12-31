//! Faders and mutes that rules move (ADR-0466). They are not undo steps of
//! the user's.

use openrecord_domain::audio_routing::{NodeRef, RoutingCommand, Strip};

use super::{AudioRoutingError, AudioRoutingService};

impl AudioRoutingService {
    /// Change the strip of `node` with `change`. Returns whether the node
    /// is there.
    ///
    /// # Errors
    ///
    /// When the engine refuses the change.
    pub fn set_strip_by_rule(
        &self,
        node: NodeRef,
        change: impl FnOnce(&mut Strip),
    ) -> Result<bool, AudioRoutingError> {
        let mut inner = self.lock();
        let Some(before) = inner.draft.strip(node) else {
            return Ok(false);
        };
        let mut strip = before;
        change(&mut strip);
        if strip == before {
            return Ok(true);
        }
        let mut draft = inner.draft.clone();
        RoutingCommand::SetStrip { node, strip }.apply(&mut draft)?;
        inner.draft = draft;
        self.commit(&mut inner)?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use openrecord_domain::audio_routing::InputId;

    use super::*;
    use crate::in_memory::InMemoryAudioRoutingRepository;
    use crate::services::audio_routing::tests::MemoryCodec;

    #[test]
    fn a_fader_moved_by_a_rule_is_no_undo_step() {
        let service = AudioRoutingService::open(
            Arc::new(InMemoryAudioRoutingRepository::default()),
            Arc::new(MemoryCodec::default()),
        )
        .unwrap();
        let node = NodeRef::Input(service.document().inputs[0].id);
        let mute = |strip: &mut Strip| strip.muted = true;
        assert!(service.set_strip_by_rule(node, mute).unwrap());
        assert!(service.document().strip(node).unwrap().muted);
        assert!(!service.can_undo());
        let gone = NodeRef::Input(InputId::from_raw(999));
        assert!(!service.set_strip_by_rule(gone, mute).unwrap());
    }
}

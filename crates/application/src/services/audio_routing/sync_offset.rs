//! Per-input sync offset (ADR-0155): how much later than it was
//! captured an input is mixed, set as one undoable edit.

use openrecord_domain::audio_routing::limits::MAX_SYNC_OFFSET_MS;
use openrecord_domain::audio_routing::{CommandError, Input, InputId, NodeRef, RoutingCommand};

use super::{AudioRoutingError, AudioRoutingService, EditGesture, EditOutcome, Gestured};

impl AudioRoutingService {
    /// Mix `input` `offset_ms` milliseconds later than it was captured,
    /// to line it up with video that reaches the canvas late. Edits under
    /// the same `gesture` on the same input, one after the other, make
    /// one undo step, as [`set_input_trim`](Self::set_input_trim) does.
    /// The same offset again changes nothing.
    ///
    /// # Errors
    ///
    /// [`AudioRoutingError::InvalidSyncOffset`] for an offset beyond
    /// [`MAX_SYNC_OFFSET_MS`], and [`CommandError::UnknownNode`] for an
    /// input the draft does not have; nothing changes then. The other
    /// errors of an edit (storage, engine).
    pub fn set_input_sync_offset(
        &self,
        input: InputId,
        offset_ms: u32,
        gesture: Option<EditGesture>,
    ) -> Result<EditOutcome, AudioRoutingError> {
        let node = NodeRef::Input(input);
        if offset_ms > MAX_SYNC_OFFSET_MS {
            return Err(AudioRoutingError::InvalidSyncOffset(node));
        }
        let mut unknown = false;
        let outcome = self.edit_in(gesture.map(|g| (g, Gestured::Node(node))), |draft| {
            let Some(current) = draft.inputs.iter().find(|i| i.id == input) else {
                unknown = true;
                return None;
            };
            if current.sync_offset_ms == offset_ms {
                return None;
            }
            Some(RoutingCommand::UpdateInput(Box::new(Input {
                sync_offset_ms: offset_ms,
                ..current.clone()
            })))
        })?;
        if unknown {
            return Err(CommandError::UnknownNode(node).into());
        }
        Ok(outcome)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::super::tests::rig;
    use super::*;

    #[test]
    fn offsets_of_one_gesture_are_one_undo_step_and_reach_the_engine() {
        let rig = rig();
        let service = &rig.service;
        let document = service.document();
        let input = document.inputs[0].id;
        let offset_of = |service: &AudioRoutingService| service.document().inputs[0].sync_offset_ms;
        let drag = Some(EditGesture(4));
        for offset_ms in [40, 80, 120] {
            assert_eq!(
                service
                    .set_input_sync_offset(input, offset_ms, drag)
                    .unwrap(),
                EditOutcome::Applied
            );
        }
        assert_eq!(offset_of(service), 120);
        // The engine's source carries the offset.
        assert_eq!(
            rig.engine.last().sources[0].sync_offset,
            Duration::from_millis(120)
        );
        // The same offset again changes nothing.
        assert_eq!(
            service.set_input_sync_offset(input, 120, drag).unwrap(),
            EditOutcome::Unchanged
        );
        service.undo().unwrap();
        assert_eq!(offset_of(service), 0);
        assert!(!service.can_undo(), "the drag was one step");
        assert_eq!(rig.engine.last().sources[0].sync_offset, Duration::ZERO);

        // The longest offset is accepted; beyond it, or an unknown input,
        // is refused and nothing changes.
        let saves = rig.repository.saves();
        assert!(matches!(
            service.set_input_sync_offset(input, MAX_SYNC_OFFSET_MS + 1, None),
            Err(AudioRoutingError::InvalidSyncOffset(NodeRef::Input(id))) if id == input
        ));
        let missing = InputId::from_raw(999);
        assert!(matches!(
            service.set_input_sync_offset(missing, 20, None),
            Err(AudioRoutingError::Command(CommandError::UnknownNode(_)))
        ));
        assert_eq!(rig.repository.saves(), saves);
        assert_eq!(service.document(), document);
        assert!(service.can_redo(), "a refused edit keeps the redo");
        service
            .set_input_sync_offset(input, MAX_SYNC_OFFSET_MS, None)
            .unwrap();
        assert_eq!(
            rig.engine.last().sources[0].sync_offset,
            Duration::from_secs(1)
        );

        // A trim gesture and an offset gesture with different numbers are
        // two steps.
        service
            .set_input_trim(input, 2.0, Some(EditGesture(5)))
            .unwrap();
        service
            .set_input_sync_offset(input, 30, Some(EditGesture(6)))
            .unwrap();
        service.undo().unwrap();
        assert_eq!(offset_of(service), MAX_SYNC_OFFSET_MS);
        assert_eq!(
            service.document().inputs[0].trim.to_bits(),
            2.0_f32.to_bits()
        );
    }
}

//! Per-input monitoring (ADR-0154): the mode of each input, set as one
//! undoable edit.

use openrecord_domain::audio_routing::{InputId, MonitorMode};

use super::{AudioRoutingError, AudioRoutingService, EditOutcome};

impl AudioRoutingService {
    /// Set how `input` is monitored: off, on the monitoring bus only, or
    /// there and in its other routes. One undo step; when the routing
    /// has no monitoring bus yet, the same step adds one and names it the
    /// monitoring route
    /// ([`RoutingDocument::monitor_command`](openrecord_domain::audio_routing::RoutingDocument::monitor_command)).
    /// The same mode again changes nothing.
    ///
    /// # Errors
    ///
    /// [`AudioRoutingError::Monitor`] for an input the draft does not
    /// have, or a monitored mode on a loopback of the monitoring device,
    /// which would feed back; nothing changes then. The other errors of
    /// an edit (storage, engine).
    pub fn set_input_monitoring(
        &self,
        input: InputId,
        mode: MonitorMode,
    ) -> Result<EditOutcome, AudioRoutingError> {
        let mut refused = None;
        let outcome = self.edit_in(None, |draft| match draft.monitor_command(input, mode) {
            Ok(command) => command,
            Err(error) => {
                refused = Some(error);
                None
            }
        })?;
        match refused {
            Some(error) => Err(error.into()),
            None => Ok(outcome),
        }
    }
}

#[cfg(test)]
mod tests {
    use openrecord_domain::audio_routing::{
        BusKind, InputKind, MonitorError, MonitorFeedback, NodeRef,
    };

    use super::super::tests::rig;
    use super::*;
    use crate::ports::audio_engine::NodeKey;
    use crate::services::audio_plan::node_key;

    #[test]
    fn a_mode_reaches_the_plan_as_one_undo_step_and_comes_back() {
        let rig = rig();
        let service = &rig.service;
        let add = service
            .draft()
            .add_input_command("Microphone", InputKind::DefaultCapture);
        service.edit(&add).unwrap();
        let mic = service.document().inputs.last().unwrap().id;
        let before = service.document();
        let plans = rig.engine.count();

        let outcome = service
            .set_input_monitoring(mic, MonitorMode::MonitorOnly)
            .unwrap();
        assert_eq!(outcome, EditOutcome::Applied);
        assert_eq!(rig.engine.count(), plans + 1);
        let document = service.document();
        let monitor = document.monitoring_bus().unwrap().id;
        assert_eq!(
            document.input(mic).unwrap().monitor,
            MonitorMode::MonitorOnly
        );
        let graph = rig.engine.last().graph.unwrap();
        let from_mic: Vec<NodeKey> = graph
            .connections
            .iter()
            .filter(|c| c.from == node_key(NodeRef::Input(mic)))
            .map(|c| c.to)
            .collect();
        assert_eq!(from_mic, [NodeKey::Bus(monitor)]);

        // The same mode again: nothing.
        assert_eq!(
            service
                .set_input_monitoring(mic, MonitorMode::MonitorOnly)
                .unwrap(),
            EditOutcome::Unchanged
        );
        // One undo takes back the mode and the bus it brought.
        service.undo().unwrap();
        let undone = service.document();
        assert_eq!(undone.inputs, before.inputs);
        assert_eq!(undone.buses, before.buses);
        assert_eq!(undone.routes, before.routes);
        service.redo().unwrap();
        assert_eq!(service.document().monitoring_bus().unwrap().id, monitor);
    }

    #[test]
    fn monitoring_desktop_audio_on_the_default_speakers_is_refused() {
        let rig = rig();
        let service = &rig.service;
        let document = service.document();
        let desktop = document.inputs[0].id;
        let plans = rig.engine.count();
        let refused = service
            .set_input_monitoring(desktop, MonitorMode::MonitorAndOutput)
            .unwrap_err();
        assert!(matches!(
            refused,
            AudioRoutingError::Monitor(MonitorError::Feedback {
                reason: MonitorFeedback::LoopbackOfMonitorDevice,
                ..
            })
        ));
        assert_eq!(service.document(), document);
        assert_eq!(service.draft().buses.len(), document.buses.len());
        assert!(!service
            .draft()
            .buses
            .iter()
            .any(|b| b.kind == BusKind::Monitor));
        assert_eq!(rig.engine.count(), plans);
        assert!(!service.can_undo());
        let unknown = InputId::from_raw(4242);
        assert!(matches!(
            service.set_input_monitoring(unknown, MonitorMode::MonitorOnly),
            Err(AudioRoutingError::Monitor(MonitorError::UnknownInput(id))) if id == unknown
        ));
    }
}

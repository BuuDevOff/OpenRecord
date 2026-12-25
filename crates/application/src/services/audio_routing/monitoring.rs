//! Per-input monitoring (ADR-0154): the mode of each input, set as one
//! undoable edit, the device the monitoring bus plays on (ADR-0199), and
//! the monitoring buses that feed an output which leaves the program
//! (ADR-0136).

use openrecord_domain::audio_routing::{
    separation_issues, validate, BusId, DeviceRef, InputId, MonitorMode, RoutingCommand,
    RoutingDocument, RoutingIssue,
};

use super::{AudioRoutingError, AudioRoutingService, EditOutcome};

/// `command`, unless it makes a valid `draft` invalid: that would stay
/// pending, with nothing to show where. A draft left invalid by the user
/// takes it as it is.
fn fitting(
    draft: &RoutingDocument,
    command: RoutingCommand,
) -> Result<RoutingCommand, AudioRoutingError> {
    let mut with = draft.clone();
    command.apply(&mut with)?;
    match validate(&with) {
        Err(issues) if validate(draft).is_ok() => Err(AudioRoutingError::NoRoom(issues)),
        _ => Ok(command),
    }
}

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

    /// Make `device` the device the monitoring bus plays on (`None`: the
    /// default playback device), as one undoable edit (ADR-0199). The
    /// same device again changes nothing. The plan does not change: the
    /// owner of the monitor output reopens it on the new device
    /// ([`monitor_output_request`](crate::services::audio_plan::monitoring::monitor_output_request)).
    ///
    /// # Errors
    ///
    /// [`AudioRoutingError::Monitor`] for a device that a monitored
    /// input records, which would feed back; nothing changes then. The
    /// other errors of an edit (storage, engine).
    pub fn set_monitoring_device(
        &self,
        device: Option<&DeviceRef>,
    ) -> Result<EditOutcome, AudioRoutingError> {
        let mut refused = None;
        let outcome = self.edit_in(None, |draft| {
            match draft.monitoring_device_command(device.cloned()) {
                Ok(command) => command,
                Err(error) => {
                    refused = Some(error);
                    None
                }
            }
        })?;
        match refused {
            Some(error) => Err(error.into()),
            None => Ok(outcome),
        }
    }

    /// Make the monitoring bus play on `device` (`None`: the default
    /// playback device) and on each device of `also` at the same time, as
    /// one undoable edit (ADR-0361). The same devices again change
    /// nothing. The plan does not change: the owner of the outputs opens
    /// and closes the devices.
    ///
    /// # Errors
    ///
    /// [`AudioRoutingError::Monitor`] for a device that a monitored
    /// input records, and [`AudioRoutingError::NoRoom`], when the routing
    /// is valid, for a device given twice or more of them than
    /// [`MAX_MONITOR_DEVICES`](openrecord_domain::audio_routing::limits::MAX_MONITOR_DEVICES):
    /// nothing changes then. The other errors of an edit (storage,
    /// engine).
    pub fn set_monitoring_devices(
        &self,
        device: Option<&DeviceRef>,
        also: &[DeviceRef],
    ) -> Result<EditOutcome, AudioRoutingError> {
        let mut refused = None;
        let outcome = self.edit_in(None, |draft| {
            let command = match draft.monitoring_devices_command(device.cloned(), also.to_vec()) {
                Ok(command) => command?,
                Err(error) => {
                    refused = Some(error.into());
                    return None;
                }
            };
            fitting(draft, command)
                .map_err(|error| refused = Some(error))
                .ok()
        })?;
        match refused {
            Some(error) => Err(error),
            None => Ok(outcome),
        }
    }

    /// Make the device output `bus` play on `device` (`None`: nowhere),
    /// as one undoable edit (ADR-0323). The same device again changes
    /// nothing. The plan does not change: the owner of the outputs opens
    /// the bus on its device, and keeps what records that device off it.
    ///
    /// # Errors
    ///
    /// [`AudioRoutingError::Command`] for a bus that is no device output,
    /// and [`AudioRoutingError::NoRoom`], when the routing is valid, for
    /// more outputs than play at once: nothing changes then. The other
    /// errors of an edit (storage, engine).
    pub fn set_device_output(
        &self,
        bus: BusId,
        device: Option<&DeviceRef>,
    ) -> Result<EditOutcome, AudioRoutingError> {
        let mut refused = None;
        let outcome = self.edit_in(None, |draft| {
            let command = match draft.device_output_command(bus, device.cloned()) {
                Ok(command) => command?,
                Err(error) => {
                    refused = Some(error.into());
                    return None;
                }
            };
            fitting(draft, command)
                .map_err(|error| refused = Some(error))
                .ok()
        })?;
        match refused {
            Some(error) => Err(error),
            None => Ok(outcome),
        }
    }

    /// Every monitoring bus of the applied routing that feeds an output
    /// other than monitoring (a recorded track, the streaming mix, the
    /// VOD track or a destination), as
    /// [`RoutingIssue::MonitorFeedsOutput`], in the order of the outputs
    /// ([`separation_issues`], TASK.md 6.1i, ADR-0136). Such a routing is
    /// valid, so it loads and runs, but solo and the monitor's fader
    /// would change what leaves the program; the plan therefore sends no
    /// monitored-only input into that bus (ADR-0154). An editor shows
    /// these next to the bus. Empty when monitoring stays apart.
    #[must_use]
    pub fn separation_issues(&self) -> Vec<RoutingIssue> {
        separation_issues(&self.document())
    }
}

#[cfg(test)]
mod tests {
    use openrecord_domain::audio_routing::{
        BusKind, ChannelLayout, InputKind, MonitorError, MonitorFeedback, NodeRef, Output, TapPoint,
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

    #[test]
    fn a_monitoring_bus_feeding_a_recorded_track_is_reported_apart_from_validation() {
        let rig = rig();
        let service = &rig.service;
        assert_eq!(service.separation_issues(), Vec::<RoutingIssue>::new());

        let add =
            service
                .draft()
                .add_bus_command("Monitor", BusKind::Monitor, ChannelLayout::Stereo);
        service.edit(&add).unwrap();
        let monitor = service.document().buses.last().unwrap().id;
        let third = service.document().tracks[2].id;
        // Monitoring that feeds nothing else is apart.
        assert_eq!(service.separation_issues(), Vec::<RoutingIssue>::new());

        // Connected into a recorded track, the bus is reported, and the
        // edit still applies: the routing is valid.
        let plans = rig.engine.count();
        let leak = service.draft().connect_command(
            NodeRef::Bus(monitor),
            NodeRef::Track(third),
            TapPoint::PostFader,
        );
        assert_eq!(service.edit(&leak).unwrap(), EditOutcome::Applied);
        assert_eq!(service.issues(), Vec::<RoutingIssue>::new());
        assert_eq!(rig.engine.count(), plans + 1);
        let issues = service.separation_issues();
        assert_eq!(
            issues,
            vec![RoutingIssue::MonitorFeedsOutput {
                bus: monitor,
                output: Output::Recording(third),
            }]
        );
        let message = issues[0].to_string();
        assert!(message.contains("monitoring bus"), "{message}");
        assert!(
            message.contains(&format!("recorded track {}", third.get())),
            "{message}"
        );

        // Undone, monitoring is apart again.
        service.undo().unwrap();
        assert_eq!(service.separation_issues(), Vec::<RoutingIssue>::new());
    }

    #[test]
    fn the_monitoring_device_is_stored_as_one_undo_step_and_a_feedback_one_is_refused() {
        let rig = rig();
        let service = &rig.service;
        let phones = DeviceRef {
            endpoint_id: "phones".into(),
            name_hint: Some("Headphones".into()),
            stable_id: None,
        };
        let saves = rig.repository.saves();
        assert_eq!(
            service.set_monitoring_device(Some(&phones)).unwrap(),
            EditOutcome::Applied
        );
        assert_eq!(
            service.document().routes.monitoring.device,
            Some(phones.clone())
        );
        assert_eq!(rig.repository.saves(), saves + 1);
        assert_eq!(
            service.set_monitoring_device(Some(&phones)).unwrap(),
            EditOutcome::Unchanged
        );
        service.undo().unwrap();
        assert_eq!(service.document().routes.monitoring.device, None);
        service.redo().unwrap();

        // Desktop Audio monitored on the headphones; back on the default
        // playback device, which it records, would feed back.
        let desktop = service.document().inputs[0].id;
        service
            .set_input_monitoring(desktop, MonitorMode::MonitorOnly)
            .unwrap();
        let document = service.document();
        assert!(matches!(
            service.set_monitoring_device(None),
            Err(AudioRoutingError::Monitor(MonitorError::Feedback { input, .. })) if input == desktop
        ));
        assert_eq!(service.document(), document);
    }
}

//! Per-source monitoring (TASK.md 6.5, 6.6; ADR-0154).
//!
//! Each input has a [`MonitorMode`]:
//!
//! - [`MonitorMode::Off`]: the input has no monitor send of its own. It
//!   is heard on the Monitor bus only through the connections the user
//!   drew (Master into the Monitor bus, for instance), as before.
//! - [`MonitorMode::MonitorOnly`]: the input is heard on the monitoring
//!   bus and nowhere else: none of its connections and none of the
//!   custom destination mixes that list it reach a recorded track, the
//!   streaming mix, the VOD track or a destination.
//! - [`MonitorMode::MonitorAndOutput`]: the input keeps every route it
//!   has and is heard on the monitoring bus as well.
//!
//! The application layer turns a mode into the engine's plan: a
//! post-fader send from the input into the bus of
//! [`Monitoring::bus`](super::routes::Monitoring::bus), and for
//! *monitor only* the input's other connections left out. The document
//! keeps the mode on the input only; the graph is not rewritten, so
//! setting a mode back to off gives back the routing as it was.
//!
//! [`monitor_feedback`] names the inputs that must not be monitored
//! because they record the device the monitor plays on, where the
//! document alone can tell (ADR-0113 resolves the rest against the
//! devices present). [`RoutingDocument::monitor_command`] refuses to
//! monitor them, and creates the monitoring bus a document lacks in the
//! same undo step. [`RoutingDocument::monitoring_device_command`] chooses
//! the device the monitoring bus plays on (ADR-0199) and refuses one
//! that a monitored input records.

use std::fmt;

use openrecord_media_core::ChannelLayout;
use thiserror::Error;

use super::commands::RoutingCommand;
use super::ids::{BusId, InputId};
use super::model::{Bus, BusKind, DeviceRef, Input, InputKind, Rgb, RoutingDocument, Strip};
use super::routes::Routes;

/// Colour of a monitoring bus created for per-source monitoring.
pub const MONITOR_COLOR: Rgb = Rgb::new(0x8A, 0x8F, 0x98);

/// How an input is monitored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum MonitorMode {
    /// No monitor send of its own (the default).
    #[default]
    Off,
    /// Heard on the monitoring bus only, never in a recording or a
    /// stream.
    MonitorOnly,
    /// Heard on the monitoring bus and kept in its other routes.
    MonitorAndOutput,
}

impl MonitorMode {
    /// Every mode, in menu order.
    pub const ALL: [Self; 3] = [Self::Off, Self::MonitorOnly, Self::MonitorAndOutput];

    /// Whether the input gets a send to the monitoring bus.
    #[must_use]
    pub const fn is_monitored(self) -> bool {
        !matches!(self, Self::Off)
    }

    /// Whether the input keeps its routes to recordings and streams.
    #[must_use]
    pub const fn reaches_outputs(self) -> bool {
        !matches!(self, Self::MonitorOnly)
    }
}

impl fmt::Display for MonitorMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Off => "Monitor off",
            Self::MonitorOnly => "Monitor only (mute output)",
            Self::MonitorAndOutput => "Monitor and output",
        })
    }
}

/// Why an input must not be monitored, as far as the document tells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MonitorFeedback {
    /// The input records what the monitoring device plays: the monitor
    /// would hear itself on every pass, louder each time.
    LoopbackOfMonitorDevice,
}

impl fmt::Display for MonitorFeedback {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::LoopbackOfMonitorDevice => {
                "it records the device the monitor plays on, so the monitor would hear itself over and over"
            }
        })
    }
}

/// Why [`RoutingDocument::monitor_command`] refused a mode.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum MonitorError {
    /// The input does not exist.
    #[error("{0} does not exist")]
    UnknownInput(InputId),
    /// Monitoring the input would feed back.
    #[error("{name} cannot be monitored: {reason}")]
    Feedback {
        /// The input.
        input: InputId,
        /// Its name.
        name: String,
        /// Why.
        reason: MonitorFeedback,
    },
}

/// Whether monitoring `input` would feed back, as far as `document`
/// tells.
///
/// The monitoring device of [`Monitoring::device`](super::routes::Monitoring::device)
/// is the default playback device when the document names none. So a
/// loopback of the default playback device ("Desktop Audio") feeds back
/// when no monitoring device is named, and a loopback of one endpoint
/// feeds back when a monitoring device is that endpoint, the first or
/// one of [`Monitoring::also`](super::routes::Monitoring::also). Whether a
/// default loopback is the named device, or a microphone shares the
/// monitoring device's hardware, depends on the devices present: the
/// application checks it against them when it applies the plan
/// (ADR-0113).
#[must_use]
pub fn monitor_feedback(document: &RoutingDocument, input: &Input) -> Option<MonitorFeedback> {
    let mut devices = document.routes.monitoring.devices();
    let loops = devices.any(|device| match (&input.kind, device) {
        (InputKind::DefaultLoopback, None) => true,
        (InputKind::Loopback(source), Some(monitor)) => source.endpoint_id == monitor.endpoint_id,
        _ => false,
    });
    loops.then_some(MonitorFeedback::LoopbackOfMonitorDevice)
}

/// The input that records what the monitor plays, as far as `document`
/// tells ([`monitor_feedback`]): while another input is monitored, it is
/// heard a second time through this one in every recording and stream,
/// even [`MonitorMode::MonitorOnly`]. `None` when nothing is monitored, or
/// when the input that would record it is muted or kept from the outputs.
#[must_use]
pub fn monitor_recorded_by(document: &RoutingDocument) -> Option<&Input> {
    let plays = |input: &Input| input.monitor.is_monitored() && !input.strip.muted;
    if !document.inputs.iter().any(plays) {
        return None;
    }
    document.inputs.iter().find(|input| {
        monitor_feedback(document, input).is_some()
            && !input.strip.muted
            && input.monitor.reaches_outputs()
    })
}

impl RoutingDocument {
    /// The monitoring bus of the routes, if it names one that exists and
    /// is a monitoring bus.
    #[must_use]
    pub fn monitoring_bus(&self) -> Option<&Bus> {
        let id = self.routes.monitoring.bus?;
        self.bus(id).filter(|b| b.kind == BusKind::Monitor)
    }

    /// The command making `bus`, a monitoring bus being added, the one
    /// the user hears, or `None` when the routes already name one: a
    /// monitoring bus that is no route is played on no device.
    pub(super) fn monitoring_route_command(&self, bus: BusId) -> Option<RoutingCommand> {
        if self.monitoring_bus().is_some() {
            return None;
        }
        let mut routes: Routes = self.routes.clone();
        routes.monitoring.bus = Some(bus);
        Some(RoutingCommand::SetRoutes(Box::new(routes)))
    }

    /// A command giving `input` the monitoring mode `mode`, as one undo
    /// step, or `None` when it already has it and the monitoring bus the
    /// mode needs.
    ///
    /// A monitored mode needs a monitoring bus: when the routes name
    /// none, the first monitoring bus of the document becomes the route,
    /// or a stereo one named "Monitor" is added. Turning monitoring off
    /// leaves the bus and the route as they are.
    ///
    /// # Errors
    ///
    /// [`MonitorError::UnknownInput`] for an input the document lacks;
    /// [`MonitorError::Feedback`] for a monitored mode on an input that
    /// [`monitor_feedback`] flags. Nothing changes then (the identifier
    /// counter aside).
    pub fn monitor_command(
        &mut self,
        input: InputId,
        mode: MonitorMode,
    ) -> Result<Option<RoutingCommand>, MonitorError> {
        let current = self
            .input(input)
            .ok_or(MonitorError::UnknownInput(input))?
            .clone();
        // The mode it has, unless its monitoring bus was removed since.
        if current.monitor == mode && !(mode.is_monitored() && self.monitoring_bus().is_none()) {
            return Ok(None);
        }
        if mode.is_monitored() {
            if let Some(reason) = monitor_feedback(self, &current) {
                return Err(MonitorError::Feedback {
                    input,
                    name: current.name,
                    reason,
                });
            }
        }
        let mut commands = Vec::new();
        if mode.is_monitored() && self.monitoring_bus().is_none() {
            let existing = self
                .buses
                .iter()
                .find(|b| b.kind == BusKind::Monitor)
                .map(|b| b.id);
            let bus = existing.unwrap_or_else(|| {
                let bus = Bus {
                    id: BusId::from_raw(self.allocate_id()),
                    name: "Monitor".into(),
                    kind: BusKind::Monitor,
                    layout: ChannelLayout::Stereo,
                    color: MONITOR_COLOR,
                    strip: Strip::default(),
                };
                let id = bus.id;
                commands.push(RoutingCommand::AddBus { bus, index: None });
                id
            });
            commands.extend(self.monitoring_route_command(bus));
        }
        commands.push(RoutingCommand::UpdateInput(Box::new(Input {
            monitor: mode,
            ..current
        })));
        Ok(Some(if commands.len() == 1 {
            commands.remove(0)
        } else {
            RoutingCommand::Batch(commands)
        }))
    }
}

impl RoutingDocument {
    /// A command making `device` the device the monitoring bus plays on
    /// (`None`: the default playback device), as one undo step, or
    /// `None` when it already is (ADR-0199).
    ///
    /// # Errors
    ///
    /// [`MonitorError::Feedback`] for the first monitored input that
    /// would then record the monitoring device ([`monitor_feedback`]):
    /// its monitoring must be turned off first. Nothing changes then.
    pub fn monitoring_device_command(
        &self,
        device: Option<DeviceRef>,
    ) -> Result<Option<RoutingCommand>, MonitorError> {
        // A device taken as the first one is not played on twice.
        let mut also = self.routes.monitoring.also.clone();
        if let Some(first) = &device {
            also.retain(|other| other.endpoint_id != first.endpoint_id);
        }
        self.monitoring_devices_command(device, also)
    }

    /// A command making the monitoring bus play on `device` (`None`: the
    /// default playback device) and on every device of `also` at the same
    /// time, as one undo step, or `None` when it already does (ADR-0361).
    /// How many there may be, and that none is there twice, is the
    /// validation's to say.
    ///
    /// # Errors
    ///
    /// Those of [`monitoring_device_command`](Self::monitoring_device_command),
    /// for any of the devices.
    pub fn monitoring_devices_command(
        &self,
        device: Option<DeviceRef>,
        also: Vec<DeviceRef>,
    ) -> Result<Option<RoutingCommand>, MonitorError> {
        let now = &self.routes.monitoring;
        if now.device == device && now.also == also {
            return Ok(None);
        }
        let mut routes: Routes = self.routes.clone();
        routes.monitoring.device = device;
        routes.monitoring.also = also;
        let mut after = self.clone();
        after.routes = routes.clone();
        for input in self.inputs.iter().filter(|i| i.monitor.is_monitored()) {
            if let Some(reason) = monitor_feedback(&after, input) {
                return Err(MonitorError::Feedback {
                    input: input.id,
                    name: input.name.clone(),
                    reason,
                });
            }
        }
        Ok(Some(RoutingCommand::SetRoutes(Box::new(routes))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio_routing::{default_document, validate, DeviceRef, NodeRef};

    fn device(id: &str) -> DeviceRef {
        DeviceRef {
            endpoint_id: id.into(),
            name_hint: None,
            stable_id: None,
        }
    }

    fn add_input(document: &mut RoutingDocument, kind: InputKind) -> InputId {
        let add = document.add_input_command("Source", kind);
        add.apply(document).unwrap();
        document.inputs.last().unwrap().id
    }

    #[test]
    fn a_loopback_of_the_monitoring_device_records_what_is_monitored() {
        let mut document = default_document();
        add_input(&mut document, InputKind::DefaultCapture);
        assert_eq!(monitor_recorded_by(&document), None, "nothing monitored");
        document.inputs[1].monitor = MonitorMode::MonitorOnly;
        let desktop = document.inputs[0].id;
        let recorded = |document: &RoutingDocument| monitor_recorded_by(document).map(|i| i.id);
        assert_eq!(recorded(&document), Some(desktop));
        // A headset of its own for the monitor.
        document.routes.monitoring.device = Some(device("headset"));
        assert_eq!(recorded(&document), None);
        document.routes.monitoring.device = None;
        // Either of the two muted.
        document.inputs[1].strip.muted = true;
        assert_eq!(recorded(&document), None);
        document.inputs[1].strip.muted = false;
        document.inputs[0].strip.muted = true;
        assert_eq!(recorded(&document), None);
    }

    #[test]
    fn the_monitor_plays_on_a_few_devices_each_once() {
        use crate::audio_routing::limits::MAX_MONITOR_DEVICES;
        use crate::audio_routing::RoutingIssue;

        let mut document = default_document();
        let two = document
            .monitoring_devices_command(None, vec![device("a"), device("b")])
            .unwrap()
            .unwrap();
        let undo = two.apply(&mut document).unwrap();
        validate(&document).unwrap();
        assert_eq!(document.routes.monitoring.devices().count(), 3);
        // One taken as the first is not kept among the others.
        let first = document
            .monitoring_device_command(Some(device("a")))
            .unwrap()
            .unwrap();
        first.apply(&mut document).unwrap();
        assert_eq!(document.routes.monitoring.also, [device("b")]);
        // A loopback of any of them would feed back.
        let loopback = add_input(&mut document, InputKind::Loopback(device("b")));
        assert!(document
            .monitor_command(loopback, MonitorMode::MonitorOnly)
            .is_err());
        document.routes.monitoring.also.clear();
        let monitor = document
            .monitor_command(loopback, MonitorMode::MonitorOnly)
            .unwrap()
            .unwrap();
        monitor.apply(&mut document).unwrap();
        assert!(document
            .monitoring_devices_command(None, vec![device("b")])
            .is_err());

        document.routes.monitoring.also = vec![device("a")];
        let issues = validate(&document).unwrap_err();
        assert!(
            matches!(issues[0], RoutingIssue::InvalidValue { .. }),
            "{issues:?}"
        );
        document.routes.monitoring.also = (0..MAX_MONITOR_DEVICES)
            .map(|index| device(&format!("device {index}")))
            .collect();
        assert!(matches!(
            validate(&document).unwrap_err()[0],
            RoutingIssue::TooMany { .. }
        ));
        undo.apply(&mut document).unwrap();
        assert_eq!(document.routes.monitoring.devices().count(), 1);
    }

    #[test]
    fn modes_say_what_they_monitor_and_what_they_keep() {
        assert_eq!(MonitorMode::default(), MonitorMode::Off);
        assert!(!MonitorMode::Off.is_monitored());
        assert!(MonitorMode::Off.reaches_outputs());
        assert!(MonitorMode::MonitorOnly.is_monitored());
        assert!(!MonitorMode::MonitorOnly.reaches_outputs());
        assert!(MonitorMode::MonitorAndOutput.is_monitored());
        assert!(MonitorMode::MonitorAndOutput.reaches_outputs());
        let names: Vec<String> = MonitorMode::ALL.iter().map(ToString::to_string).collect();
        assert_eq!(
            names,
            [
                "Monitor off",
                "Monitor only (mute output)",
                "Monitor and output"
            ]
        );
    }

    #[test]
    fn a_first_monitored_input_brings_its_monitoring_bus_in_one_undo_step() {
        let mut document = default_document();
        let mic = add_input(&mut document, InputKind::DefaultCapture);
        let before = document.clone();
        let command = document
            .monitor_command(mic, MonitorMode::MonitorOnly)
            .unwrap()
            .unwrap();
        assert!(matches!(command, RoutingCommand::Batch(_)));
        let inverse = command.apply(&mut document).unwrap();
        let monitor = document.monitoring_bus().unwrap().clone();
        assert_eq!(monitor.name, "Monitor");
        assert_eq!(monitor.layout, ChannelLayout::Stereo);
        assert_eq!(
            document.input(mic).unwrap().monitor,
            MonitorMode::MonitorOnly
        );
        assert!(validate(&document).is_ok());
        // Nothing feeds the new bus: the plan adds the send.
        assert!(!document
            .connections
            .iter()
            .any(|c| c.to == NodeRef::Bus(monitor.id)));
        inverse.apply(&mut document).unwrap();
        assert_eq!(document.inputs, before.inputs);
        assert_eq!(document.buses, before.buses);
        assert_eq!(document.routes, before.routes);

        // The same mode again changes nothing.
        let mut document = before;
        let set = document
            .monitor_command(mic, MonitorMode::MonitorAndOutput)
            .unwrap()
            .unwrap();
        set.apply(&mut document).unwrap();
        let buses = document.buses.len();
        assert_eq!(
            document
                .monitor_command(mic, MonitorMode::MonitorAndOutput)
                .unwrap(),
            None
        );
        // A second monitored input uses the same bus; off keeps it.
        let second = add_input(&mut document, InputKind::DefaultCapture);
        let set = document
            .monitor_command(second, MonitorMode::MonitorOnly)
            .unwrap()
            .unwrap();
        assert!(matches!(set, RoutingCommand::UpdateInput(_)));
        set.apply(&mut document).unwrap();
        let off = document
            .monitor_command(second, MonitorMode::Off)
            .unwrap()
            .unwrap();
        off.apply(&mut document).unwrap();
        assert_eq!(document.buses.len(), buses);
        assert!(document.monitoring_bus().is_some());
    }

    #[test]
    fn an_existing_monitoring_bus_becomes_the_route() {
        let mut document = default_document();
        let add = document.add_bus_command("Phones", BusKind::Monitor, ChannelLayout::Stereo);
        add.apply(&mut document).unwrap();
        let phones = document.buses.last().unwrap().id;
        let mic = add_input(&mut document, InputKind::DefaultCapture);
        let buses = document.buses.len();
        let command = document
            .monitor_command(mic, MonitorMode::MonitorAndOutput)
            .unwrap()
            .unwrap();
        command.apply(&mut document).unwrap();
        assert_eq!(document.buses.len(), buses);
        assert_eq!(document.routes.monitoring.bus, Some(phones));
    }

    #[test]
    fn a_loopback_of_the_monitoring_device_is_refused() {
        let mut document = default_document();
        let desktop = document.inputs[0].id;
        // No monitoring device: the monitor plays on the default speakers,
        // which Desktop Audio records.
        for mode in [MonitorMode::MonitorOnly, MonitorMode::MonitorAndOutput] {
            let refused = document.monitor_command(desktop, mode).unwrap_err();
            assert_eq!(
                refused,
                MonitorError::Feedback {
                    input: desktop,
                    name: "Desktop Audio".into(),
                    reason: MonitorFeedback::LoopbackOfMonitorDevice,
                }
            );
            assert_eq!(
                refused.to_string(),
                "Desktop Audio cannot be monitored: it records the device the monitor plays on, \
                 so the monitor would hear itself over and over"
            );
        }
        assert_eq!(
            document.monitor_command(desktop, MonitorMode::Off).unwrap(),
            None
        );
        assert!(document.monitoring_bus().is_none());

        // A loopback of the named monitoring device is refused; one of
        // another device is not, nor is a microphone.
        document.routes.monitoring.device = Some(device("headset"));
        let headset = add_input(&mut document, InputKind::Loopback(device("headset")));
        let speakers = add_input(&mut document, InputKind::Loopback(device("speakers")));
        let mic = add_input(&mut document, InputKind::Capture(device("headset")));
        assert!(matches!(
            document.monitor_command(headset, MonitorMode::MonitorOnly),
            Err(MonitorError::Feedback { .. })
        ));
        for input in [speakers, mic, desktop] {
            assert!(
                document
                    .monitor_command(input, MonitorMode::MonitorOnly)
                    .unwrap()
                    .is_some(),
                "{input}"
            );
        }
        let unknown = InputId::from_raw(999);
        assert_eq!(
            document.monitor_command(unknown, MonitorMode::MonitorOnly),
            Err(MonitorError::UnknownInput(unknown))
        );
    }

    #[test]
    fn the_monitoring_device_is_one_undo_step_and_never_one_a_monitored_input_records() {
        let mut document = default_document();
        let headset = add_input(&mut document, InputKind::Loopback(device("headset")));
        let set = document
            .monitor_command(headset, MonitorMode::MonitorAndOutput)
            .unwrap()
            .unwrap();
        set.apply(&mut document).unwrap();
        let before = document.clone();

        // Speakers: nothing monitored records them.
        let command = document
            .monitoring_device_command(Some(device("speakers")))
            .unwrap()
            .unwrap();
        let inverse = command.apply(&mut document).unwrap();
        assert_eq!(document.routes.monitoring.device, Some(device("speakers")));
        assert!(validate(&document).is_ok());
        assert_eq!(
            document
                .monitoring_device_command(Some(device("speakers")))
                .unwrap(),
            None
        );
        inverse.apply(&mut document).unwrap();
        assert_eq!(document.routes, before.routes);

        // The headset is what a monitored input records: refused, and
        // the document is unchanged.
        let refused = document
            .monitoring_device_command(Some(device("headset")))
            .unwrap_err();
        assert_eq!(
            refused,
            MonitorError::Feedback {
                input: headset,
                name: "Source".into(),
                reason: MonitorFeedback::LoopbackOfMonitorDevice,
            }
        );
        assert_eq!(document, before);

        // Back to the default playback device: Desktop Audio is not
        // monitored, so it is accepted; once it is, the default is
        // refused.
        let command = document
            .monitoring_device_command(Some(device("speakers")))
            .unwrap()
            .unwrap();
        command.apply(&mut document).unwrap();
        assert!(document.monitoring_device_command(None).unwrap().is_some());
        let desktop = document.inputs[0].id;
        let monitored = document
            .monitor_command(desktop, MonitorMode::MonitorOnly)
            .unwrap()
            .unwrap();
        monitored.apply(&mut document).unwrap();
        assert!(matches!(
            document.monitoring_device_command(None),
            Err(MonitorError::Feedback { input, .. }) if input == desktop
        ));
    }

    #[test]
    fn the_same_mode_again_brings_back_a_monitoring_bus_that_was_removed() {
        let mut document = default_document();
        let mic = add_input(&mut document, InputKind::DefaultCapture);
        let set = document.monitor_command(mic, MonitorMode::MonitorAndOutput);
        set.unwrap().unwrap().apply(&mut document).unwrap();
        let bus = document.monitoring_bus().unwrap().id;
        let remove = RoutingCommand::Remove {
            node: NodeRef::Bus(bus),
        };
        remove.apply(&mut document).unwrap();
        assert!(document.monitoring_bus().is_none());
        let set = document.monitor_command(mic, MonitorMode::MonitorAndOutput);
        set.unwrap().unwrap().apply(&mut document).unwrap();
        assert!(document.monitoring_bus().is_some());
        assert_eq!(
            document.input(mic).unwrap().monitor,
            MonitorMode::MonitorAndOutput
        );
        // Off needs no bus.
        let off = document.monitor_command(mic, MonitorMode::Off);
        off.unwrap().unwrap().apply(&mut document).unwrap();
        document.routes.monitoring.bus = None;
        assert_eq!(document.monitor_command(mic, MonitorMode::Off), Ok(None));
    }
}

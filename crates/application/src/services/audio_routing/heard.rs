//! What the monitoring bus hears, for the mixer's monitoring indicators
//! (ADR-0154, ADR-0186).

use openrecord_domain::audio_routing::{BusId, NodeRef};

use super::{applied, AudioRoutingService};
use crate::services::audio_plan::heard::{heard_on, heard_on_monitor};

impl AudioRoutingService {
    /// The nodes the monitoring bus hears in the applied routing, as the
    /// engine's plan has it
    /// ([`heard_on_monitor`](crate::services::audio_plan::heard::heard_on_monitor)):
    /// what the mixer's monitoring indicators show.
    pub fn heard_on_monitor(&self) -> Vec<NodeRef> {
        heard_on_monitor(&applied(&self.lock()))
    }

    /// Whether an input's signal reaches `bus` in the applied routing: a
    /// device output that hears none opens no device (ADR-0323).
    pub fn hears_input(&self, bus: BusId) -> bool {
        heard_on(&applied(&self.lock()), bus)
            .iter()
            .any(|node| matches!(node, NodeRef::Input(_)))
    }
}

#[cfg(test)]
mod tests {
    use openrecord_domain::audio_routing::{InputKind, MonitorMode, NodeRef};

    use super::super::tests::rig;

    #[test]
    fn a_monitored_input_is_heard_until_its_mode_is_undone() {
        let rig = rig();
        let service = &rig.service;
        assert_eq!(service.heard_on_monitor(), Vec::<NodeRef>::new());
        let add = service
            .draft()
            .add_input_command("Microphone", InputKind::DefaultCapture);
        service.edit(&add).unwrap();
        let mic = service.document().inputs.last().unwrap().id;
        service
            .set_input_monitoring(mic, MonitorMode::MonitorOnly)
            .unwrap();
        assert_eq!(service.heard_on_monitor(), [NodeRef::Input(mic)]);
        service.undo().unwrap();
        assert_eq!(service.heard_on_monitor(), Vec::<NodeRef>::new());
    }
}

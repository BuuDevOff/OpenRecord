//! Which nodes the monitoring bus hears: what a mixer strip's monitoring
//! indicator shows (ADR-0154, ADR-0186).
//!
//! The answer is read from the plan the engine would run, not from the
//! document's connections or modes: a monitored input whose send the plan
//! leaves out (a monitoring bus that leaks into a recording, a loopback of
//! the monitoring device) is not heard, an input that reaches the bus
//! through Master is, and while something is soloed only the soloed
//! nodes are. The view never has to repeat the rules of `build_plan`.

use openrecord_domain::audio_routing::{NodeRef, ValidatedRouting};

use super::{already_reaches, build_plan, node_key};
use crate::ports::audio_engine::NodeKey;

/// The nodes whose signal reaches the routes' monitoring bus in the plan
/// of `routing`, in the document's order; the bus itself is not listed.
/// Empty when the routes name no monitoring bus.
#[must_use]
pub fn heard_on_monitor(routing: &ValidatedRouting) -> Vec<NodeRef> {
    let document = routing.document();
    let Some(bus) = document.monitoring_bus().map(|b| b.id) else {
        return Vec::new();
    };
    let target = NodeKey::Bus(bus);
    let plan = build_plan(routing);
    let Some(graph) = plan.graph else {
        return Vec::new();
    };
    document
        .nodes()
        .filter(|node| *node != NodeRef::Bus(bus))
        .filter(|node| already_reaches(document, &graph.connections, node_key(*node), target))
        .collect()
}

#[cfg(test)]
mod tests {
    use openrecord_domain::audio_routing::{
        default_document, validate, BusKind, InputKind, MonitorMode, RoutingDocument, TapPoint,
    };
    use openrecord_media_core::ChannelLayout;

    use super::*;

    fn heard(document: &RoutingDocument) -> Vec<NodeRef> {
        heard_on_monitor(&validate(document).expect("a valid routing"))
    }

    /// The default routing with a microphone into Master and a monitoring
    /// bus that nothing feeds yet.
    fn document() -> (RoutingDocument, NodeRef, NodeRef, NodeRef) {
        let mut document = default_document();
        let master = NodeRef::Bus(document.master().unwrap().id);
        let add = document.add_input_command("Microphone", InputKind::DefaultCapture);
        add.apply(&mut document).unwrap();
        let mic = NodeRef::Input(document.inputs[1].id);
        document
            .connect_command(mic, master, TapPoint::PostFader)
            .apply(&mut document)
            .unwrap();
        let add = document.add_bus_command("Monitor", BusKind::Monitor, ChannelLayout::Stereo);
        add.apply(&mut document).unwrap();
        let bus = document.buses.last().unwrap().id;
        document.routes.monitoring.bus = Some(bus);
        (document, mic, master, NodeRef::Bus(bus))
    }

    #[test]
    fn nothing_is_heard_without_a_monitoring_bus_or_a_route_into_it() {
        assert_eq!(heard(&default_document()), Vec::<NodeRef>::new());
        let (document, ..) = document();
        assert_eq!(heard(&document), Vec::<NodeRef>::new());
    }

    #[test]
    fn a_monitored_input_is_heard_through_its_send_and_nothing_else_is() {
        let (mut document, mic, ..) = document();
        let NodeRef::Input(id) = mic else {
            unreachable!()
        };
        let input = document.inputs.iter_mut().find(|i| i.id == id).unwrap();
        input.monitor = MonitorMode::MonitorAndOutput;
        assert_eq!(heard(&document), [mic]);
        let input = document.inputs.iter_mut().find(|i| i.id == id).unwrap();
        input.monitor = MonitorMode::MonitorOnly;
        assert_eq!(heard(&document), [mic]);
    }

    #[test]
    fn whatever_feeds_master_is_heard_when_master_feeds_the_monitor() {
        let (mut document, mic, master, monitor) = document();
        document
            .connect_command(master, monitor, TapPoint::PostFader)
            .apply(&mut document)
            .unwrap();
        let desktop = NodeRef::Input(document.inputs[0].id);
        assert_eq!(heard(&document), [desktop, mic, master]);
        // A muted Master carries nothing past its fader.
        document.buses[0].strip.muted = true;
        assert_eq!(document.buses[0].kind, BusKind::Master);
        assert_eq!(heard(&document), [master]);
    }

    #[test]
    fn solo_leaves_only_the_soloed_node_heard() {
        let (mut document, mic, master, monitor) = document();
        document
            .connect_command(master, monitor, TapPoint::PostFader)
            .apply(&mut document)
            .unwrap();
        let NodeRef::Input(id) = mic else {
            unreachable!()
        };
        document
            .inputs
            .iter_mut()
            .find(|i| i.id == id)
            .unwrap()
            .strip
            .solo = true;
        assert_eq!(heard(&document), [mic]);
    }
}

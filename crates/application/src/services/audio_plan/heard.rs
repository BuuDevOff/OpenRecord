//! Which nodes the monitoring bus hears: what a mixer strip's monitoring
//! indicator shows (ADR-0154, ADR-0186).
//!
//! The answer is read from the plan the engine would run, not from the
//! document's connections or modes: a monitored input whose send the plan
//! leaves out (a monitoring bus that leaks into a recording, a loopback of
//! the monitoring device) is not heard, an input that reaches the bus
//! through Master is, and while something is soloed only the soloed
//! nodes are. The view never has to repeat the rules of `build_plan`.
//!
//! A node is heard when its signal reaches the bus through connections
//! that carry it: unmuted, and not reading the post-fader signal of a
//! muted node, the node itself included. A muted strip is therefore not
//! heard through its post-fader routes, unlike in the plan's own check
//! for doubled sends (`already_reaches`), which leaves the input's mute
//! aside because the send it decides on would be silenced by it too.

use std::collections::BTreeSet;

use openrecord_domain::audio_routing::{
    BusId, InputId, NodeRef, RoutingDocument, TapPoint, ValidatedRouting,
};

use super::{build_plan, node_key};
use crate::ports::audio_engine::{ConnectionPlan, MixPlan, NodeKey};

/// The nodes whose signal reaches the routes' monitoring bus in the plan
/// of `routing`, in the document's order; the bus itself is not listed.
/// Empty when the routes name no monitoring bus.
#[must_use]
pub fn heard_on_monitor(routing: &ValidatedRouting) -> Vec<NodeRef> {
    let document = routing.document();
    let Some(bus) = document.monitoring_bus().map(|b| b.id) else {
        return Vec::new();
    };
    heard_on(routing, bus)
}

/// The nodes whose signal reaches `bus` in the plan of `routing`, in the
/// document's order; the bus itself is not listed.
#[must_use]
pub fn heard_on(routing: &ValidatedRouting, bus: BusId) -> Vec<NodeRef> {
    heard_in(routing.document(), build_plan(routing), bus)
}

/// The nodes of `document` whose signal reaches `bus` in `plan`, which was
/// built from it, in the document's order; the bus itself is not listed.
#[must_use]
pub fn heard_in(document: &RoutingDocument, plan: MixPlan, bus: BusId) -> Vec<NodeRef> {
    let target = NodeKey::Bus(bus);
    let Some(graph) = plan.graph else {
        return Vec::new();
    };
    document
        .nodes()
        .filter(|node| *node != NodeRef::Bus(bus))
        .filter(|node| carries(document, &graph.connections, node_key(*node), target))
        .collect()
}

/// The nodes that hand `input`'s signal to `bus` in the plan of
/// `routing`: the last step of every path it is heard through, `input`
/// itself for its own send (ADR-0427).
#[must_use]
pub fn feeders(routing: &ValidatedRouting, input: InputId, bus: BusId) -> Vec<NodeRef> {
    let document = routing.document();
    let target = NodeKey::Bus(bus);
    let from = node_key(NodeRef::Input(input));
    let Some(graph) = build_plan(routing).graph else {
        return Vec::new();
    };
    let connections = &graph.connections;
    document
        .nodes()
        .filter(|node| {
            let key = node_key(*node);
            let muted = document.strip(*node).is_some_and(|strip| strip.muted);
            connections
                .iter()
                .any(|c| c.from == key && c.to == target && passes(c, muted))
                && (key == from || carries(document, connections, from, key))
        })
        .collect()
}

/// Whether `connection` carries sound out of a node that is `muted` or
/// not.
fn passes(connection: &ConnectionPlan, muted: bool) -> bool {
    !connection.muted && (!muted || connection.tap != TapPoint::PostFader)
}

/// Whether `from`'s signal reaches `target` through `connections` that
/// carry it: unmuted, and not reading the post-fader signal of a muted
/// node, `from` included.
fn carries(
    document: &RoutingDocument,
    connections: &[ConnectionPlan],
    from: NodeKey,
    target: NodeKey,
) -> bool {
    let muted = |key: NodeKey| -> bool {
        let node = match key {
            NodeKey::Input(source) => NodeRef::Input(InputId::from_raw(source.0)),
            NodeKey::Bus(id) => NodeRef::Bus(id),
            NodeKey::Track(id) => NodeRef::Track(id),
            NodeKey::Processor(id) => NodeRef::Processor(id),
            NodeKey::Destination(_) => return false,
        };
        document.strip(node).is_some_and(|s| s.muted)
    };
    let mut seen = BTreeSet::from([from]);
    let mut stack = vec![from];
    while let Some(node) = stack.pop() {
        if node == target {
            return true;
        }
        let silenced = muted(node);
        for connection in connections.iter().filter(|c| c.from == node) {
            if passes(connection, silenced) && seen.insert(connection.to) {
                stack.push(connection.to);
            }
        }
    }
    false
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
        // Muted, its post-fader send carries nothing.
        let input = document.inputs.iter_mut().find(|i| i.id == id).unwrap();
        input.strip.muted = true;
        assert_eq!(heard(&document), Vec::<NodeRef>::new());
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
        // A muted Master carries nothing past its fader, its own signal
        // included.
        document.buses[0].strip.muted = true;
        assert_eq!(document.buses[0].kind, BusKind::Master);
        assert_eq!(heard(&document), Vec::<NodeRef>::new());
        // A pre-fader route out of a muted node still carries it.
        document.buses[0].strip.muted = false;
        let NodeRef::Input(id) = mic else {
            unreachable!()
        };
        let input = document.inputs.iter_mut().find(|i| i.id == id).unwrap();
        input.strip.muted = true;
        assert_eq!(heard(&document), [desktop, master]);
        document
            .connect_command(mic, monitor, TapPoint::PreFader)
            .apply(&mut document)
            .unwrap();
        assert_eq!(heard(&document), [desktop, mic, master]);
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

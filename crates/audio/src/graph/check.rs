//! The last check of a compiled graph before it is sent to the mixer
//! (control thread, TASK.md 6.1x).
//!
//! [`GraphPlan::validate`](openrecord_application::ports::audio_engine::GraphPlan::validate)
//! refuses every plan the engine cannot run, and the compiler lays out
//! what it accepted. This check reads the compiled layout the way
//! [`CompiledGraph::render`](super::compiled::CompiledGraph::render)
//! will, and refuses it if any read or write could leave the node's own
//! region of the arena: a connection reading a signal that is not
//! entirely before the node it feeds, a channel route naming a channel
//! the signal does not have, a range outside its table, a slot outside
//! its bank. Render slices without further checks, so a graph that
//! passed here cannot panic on the mixer thread; a graph that fails here
//! is a compiler fault and never reaches the mixer.
//!
//! It also bounds the latency compensation: no line longer than
//! [`MAX_DELAY_FRAMES`], and no more than [`MAX_LINE_SAMPLES`] samples of
//! delay line in one graph, so a plan cannot make the engine allocate
//! without limit.

use std::ops::Range;

use super::compiled::{ConnRt, NodeOp, NodeRt, RouteRt, MAX_CHANNELS};
pub use super::compiled::{MAX_DELAY_FRAMES, MAX_LINE_SAMPLES};
use crate::config::BLOCK_FRAMES;

const B: usize = BLOCK_FRAMES;

/// The parts of a compiled graph the check reads.
#[derive(Debug, Clone, Copy)]
pub struct Layout<'a> {
    /// Nodes, in render order.
    pub nodes: &'a [NodeRt],
    /// Connections, ghosts included.
    pub connections: &'a [ConnRt],
    /// Channel routes of connections and channel maps.
    pub routes: &'a [RouteRt],
    /// Samples in the arena.
    pub arena_len: usize,
    /// Slots of the parameter bank.
    pub params: usize,
    /// Slots of the meter bank.
    pub meters: usize,
}

fn table(range: (u32, u32), len: usize) -> Option<Range<usize>> {
    let (start, end) = (range.0 as usize, range.1 as usize);
    (start <= end && end <= len).then_some(start..end)
}

fn routes_fit(routes: &[RouteRt], inputs: u8, outputs: u8) -> bool {
    routes
        .iter()
        .all(|r| r.input < inputs && r.output < outputs && r.gain.is_finite())
}

/// Check `layout`. The error names the node at fault and what is wrong.
pub fn check(layout: &Layout<'_>) -> Result<(), String> {
    let mut end_of_previous = 0_usize;
    for node in layout.nodes {
        check_node(layout, node, end_of_previous)
            .map_err(|fault| format!("{}: {fault}", node.key))?;
        end_of_previous = node.end();
    }
    let line = |delay: u32, channels: u8| {
        if delay == 0 {
            0
        } else {
            (delay as usize + B) * usize::from(channels)
        }
    };
    let samples: usize = layout
        .connections
        .iter()
        .map(|c| line(c.delay, c.source_channels))
        .chain(layout.nodes.iter().map(|n| line(n.delay, n.out_channels)))
        .sum();
    if samples > MAX_LINE_SAMPLES {
        return Err(format!(
            "{samples} samples of delay line, at most {MAX_LINE_SAMPLES} are allowed"
        ));
    }
    Ok(())
}

fn check_node(layout: &Layout<'_>, node: &NodeRt, previous_end: usize) -> Result<(), String> {
    let channels = 1..=MAX_CHANNELS;
    if !channels.contains(&usize::from(node.in_channels))
        || !channels.contains(&usize::from(node.out_channels))
    {
        return Err(format!(
            "{} -> {} channels is not a layout",
            node.in_channels, node.out_channels
        ));
    }
    let pre = node.pre as usize;
    let post = node.post as usize;
    let after = post + usize::from(node.out_channels) * B;
    if pre < previous_end
        || post != pre + usize::from(node.in_channels) * B
        || node.dry.is_some_and(|dry| dry as usize != after)
        || node.end() > layout.arena_len
    {
        return Err("its signals are not where the arena has room for them".into());
    }
    let slot = |slot: u32| (slot as usize) < layout.params;
    if !slot(node.fader) || node.pan.is_some_and(|pan| !slot(pan)) {
        return Err("a parameter slot is outside the bank".into());
    }
    if node
        .meter
        .is_some_and(|meter| meter as usize >= layout.meters)
    {
        return Err("its meter slot is outside the bank".into());
    }
    if node.pan.is_some() && node.out_channels != 2 {
        return Err("only a stereo signal is panned".into());
    }
    if node.delay as usize > MAX_DELAY_FRAMES {
        return Err("its output delay is longer than a delay line may be".into());
    }
    if let Some(key) = node.sidechain {
        let channels = usize::from(key.channels);
        if !(1..=MAX_CHANNELS).contains(&channels)
            || key.source as usize + channels * B > node.pre as usize
        {
            return Err("its sidechain is not a signal before the node".into());
        }
    }
    match node.op {
        NodeOp::Input { .. } if node.in_channels != 2 || node.out_channels != 2 => {
            return Err("an input node is stereo".into());
        }
        NodeOp::Fader if node.in_channels != node.out_channels => {
            return Err("a fader keeps its layout".into());
        }
        NodeOp::Conditional { aux } => {
            if node.in_channels != node.out_channels {
                return Err("a conditional node keeps its layout".into());
            }
            if !slot(aux) {
                return Err("its gate slot is outside the bank".into());
            }
        }
        NodeOp::Balance { aux } => {
            if node.in_channels != 2 || node.out_channels != 2 {
                return Err("a balance is stereo".into());
            }
            if !slot(aux) {
                return Err("its balance slot is outside the bank".into());
            }
        }
        NodeOp::Map { routes } => {
            let routes = table(routes, layout.routes.len())
                .ok_or("its channel map is outside the route table")?;
            if !routes_fit(&layout.routes[routes], node.in_channels, node.out_channels) {
                return Err("a channel of its map is outside its layouts".into());
            }
        }
        _ => {}
    }
    let connections = table(node.connections, layout.connections.len())
        .ok_or("its connections are outside the connection table")?;
    for connection in &layout.connections[connections] {
        check_connection(layout, node, connection)?;
    }
    Ok(())
}

fn check_connection(layout: &Layout<'_>, node: &NodeRt, connection: &ConnRt) -> Result<(), String> {
    let channels = usize::from(connection.source_channels);
    if !(1..=MAX_CHANNELS).contains(&channels) {
        return Err(format!("a connection reads {channels} channels"));
    }
    // Render reads the source from the part of the arena before the
    // node's own signals.
    if connection.source as usize + channels * B > node.pre as usize {
        return Err("a connection reads a signal that is not before the node".into());
    }
    if connection.slot as usize >= layout.params {
        return Err("a connection's gain slot is outside the bank".into());
    }
    if connection.delay as usize > MAX_DELAY_FRAMES {
        return Err("a connection's delay is longer than a delay line may be".into());
    }
    let routes = table(connection.routes, layout.routes.len())
        .ok_or("a connection's routes are outside the route table")?;
    if !routes_fit(
        &layout.routes[routes],
        connection.source_channels,
        node.in_channels,
    ) {
        return Err(format!(
            "a connection's channel route does not fit {} -> {} channels",
            connection.source_channels, node.in_channels
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::audio_engine::{NodeKey, SourceKey};
    use openrecord_domain::audio_routing::BusId;

    use super::*;

    fn input() -> NodeRt {
        NodeRt {
            key: NodeKey::Input(SourceKey(1)),
            op: NodeOp::Input {
                slot: 0,
                key: SourceKey(1),
            },
            in_channels: 2,
            out_channels: 2,
            pre: 0,
            post: u32::try_from(2 * B).unwrap(),
            dry: None,
            fader: 0,
            pan: Some(1),
            meter: Some(0),
            connections: (0, 0),
            master: false,
            delay: 0,
            sidechain: None,
        }
    }

    fn bus() -> NodeRt {
        NodeRt {
            key: NodeKey::Bus(BusId::from_raw(7)),
            op: NodeOp::Fader,
            in_channels: 2,
            out_channels: 2,
            pre: u32::try_from(4 * B).unwrap(),
            post: u32::try_from(6 * B).unwrap(),
            dry: None,
            fader: 2,
            pan: None,
            meter: Some(1),
            connections: (0, 1),
            master: true,
            delay: 0,
            sidechain: None,
        }
    }

    fn connection(source: u32, source_channels: u8) -> ConnRt {
        ConnRt {
            source,
            source_channels,
            slot: 3,
            routes: (0, 2),
            ghost: false,
            delay: 0,
        }
    }

    fn identity() -> Vec<RouteRt> {
        vec![
            RouteRt {
                output: 0,
                input: 0,
                gain: 1.0,
            },
            RouteRt {
                output: 1,
                input: 1,
                gain: 1.0,
            },
        ]
    }

    fn run(nodes: &[NodeRt], connections: &[ConnRt], routes: &[RouteRt]) -> Result<(), String> {
        check(&Layout {
            nodes,
            connections,
            routes,
            arena_len: 8 * B,
            params: 4,
            meters: 2,
        })
    }

    #[test]
    fn a_compiled_input_into_a_bus_passes() {
        let post = u32::try_from(2 * B).unwrap();
        run(&[input(), bus()], &[connection(post, 2)], &identity()).unwrap();
    }

    #[test]
    fn a_connection_reading_its_own_node_or_a_later_one_fails() {
        // The bus's own pre-fader signal starts at 4 B.
        let own = u32::try_from(4 * B).unwrap();
        let error = run(&[input(), bus()], &[connection(own, 2)], &identity()).unwrap_err();
        assert_eq!(
            error,
            "bus-7: a connection reads a signal that is not before the node"
        );
        // Three channels from 2 B run into the bus's own region.
        let post = u32::try_from(2 * B).unwrap();
        let error = run(&[input(), bus()], &[connection(post, 3)], &identity()).unwrap_err();
        assert!(error.contains("not before the node"), "{error}");
    }

    #[test]
    fn a_route_outside_the_signal_it_reads_fails() {
        let post = u32::try_from(2 * B).unwrap();
        let mut routes = identity();
        routes[1].input = 2;
        let error = run(&[input(), bus()], &[connection(post, 2)], &routes).unwrap_err();
        assert_eq!(
            error,
            "bus-7: a connection's channel route does not fit 2 -> 2 channels"
        );
        let mut routes = identity();
        routes[0].gain = f32::NAN;
        assert!(run(&[input(), bus()], &[connection(post, 2)], &routes).is_err());
    }

    #[test]
    fn ranges_and_slots_outside_their_tables_fail() {
        let post = u32::try_from(2 * B).unwrap();
        let mut far = connection(post, 2);
        far.routes = (0, 3);
        assert!(run(&[input(), bus()], &[far], &identity())
            .unwrap_err()
            .contains("outside the route table"));
        let mut node = bus();
        node.connections = (0, 2);
        assert!(run(&[input(), node], &[connection(post, 2)], &identity())
            .unwrap_err()
            .contains("outside the connection table"));
        let mut gain = connection(post, 2);
        gain.slot = 4;
        assert!(run(&[input(), bus()], &[gain], &identity())
            .unwrap_err()
            .contains("gain slot"));
        let mut node = bus();
        node.meter = Some(2);
        assert!(run(&[input(), node], &[connection(post, 2)], &identity())
            .unwrap_err()
            .contains("meter slot"));
    }

    #[test]
    fn signals_that_overlap_or_overrun_the_arena_fail() {
        let post = u32::try_from(2 * B).unwrap();
        let mut node = bus();
        node.pre = u32::try_from(3 * B).unwrap();
        node.post = u32::try_from(5 * B).unwrap();
        assert!(run(&[input(), node], &[connection(post, 2)], &identity())
            .unwrap_err()
            .contains("arena"));
        let mut node = bus();
        node.pre = u32::try_from(6 * B).unwrap();
        node.post = u32::try_from(8 * B).unwrap();
        assert!(run(&[input(), node], &[connection(post, 2)], &identity())
            .unwrap_err()
            .contains("arena"));
    }

    #[test]
    fn a_map_outside_its_layouts_fails() {
        let post = u32::try_from(2 * B).unwrap();
        let mut node = bus();
        node.op = NodeOp::Map { routes: (0, 2) };
        node.out_channels = 1;
        node.post = u32::try_from(6 * B).unwrap();
        let error = run(&[input(), node], &[connection(post, 2)], &identity()).unwrap_err();
        assert_eq!(error, "bus-7: a channel of its map is outside its layouts");
    }

    #[test]
    fn delays_past_a_line_or_past_the_graph_budget_fail() {
        let post = u32::try_from(2 * B).unwrap();
        let longest = u32::try_from(MAX_DELAY_FRAMES).unwrap();
        let mut delayed = connection(post, 2);
        delayed.delay = longest;
        run(&[input(), bus()], &[delayed.clone()], &identity()).unwrap();
        delayed.delay = longest + 1;
        assert!(run(&[input(), bus()], &[delayed], &identity())
            .unwrap_err()
            .contains("delay is longer"));
        let mut node = bus();
        node.delay = longest + 1;
        assert!(run(&[input(), node], &[connection(post, 2)], &identity())
            .unwrap_err()
            .contains("output delay is longer"));
        // Every connection at the longest delay, on eight channels, is
        // far past the budget of one graph.
        let many: Vec<ConnRt> = (0..64)
            .map(|_| ConnRt {
                delay: longest,
                source_channels: 8,
                ..connection(0, 2)
            })
            .collect();
        let error = check(&Layout {
            nodes: &[],
            connections: &many,
            routes: &[],
            arena_len: 0,
            params: 4,
            meters: 2,
        })
        .unwrap_err();
        assert!(error.contains("samples of delay line"), "{error}");
    }

    #[test]
    fn a_sidechain_after_its_node_and_a_gate_outside_the_bank_fail() {
        use super::super::compiled::SidechainRt;
        let post = u32::try_from(2 * B).unwrap();
        let mut node = bus();
        node.sidechain = Some(SidechainRt {
            source: post,
            channels: 2,
        });
        run(
            &[input(), node.clone()],
            &[connection(post, 2)],
            &identity(),
        )
        .unwrap();
        node.sidechain = Some(SidechainRt {
            source: node.pre,
            channels: 2,
        });
        assert!(run(&[input(), node], &[connection(post, 2)], &identity())
            .unwrap_err()
            .contains("sidechain"));
        let mut node = bus();
        node.op = NodeOp::Conditional { aux: 4 };
        assert!(run(&[input(), node], &[connection(post, 2)], &identity())
            .unwrap_err()
            .contains("gate slot"));
    }
}

//! What each output hears (TASK.md 6.1i, 6.1j; ADR-0136).
//!
//! The routes name five kinds of output, each with a mix of its own:
//!
//! - **monitoring**: the Monitor bus, what the user hears;
//! - **recording**: each recorded track, in file order;
//! - **live streaming**: the streaming mix, sent to every destination
//!   that has no mix of its own;
//! - **VOD**: a track kept for video on demand where a platform carries
//!   a second audio track;
//! - **destinations**: one mix per streaming destination, following a bus
//!   or a track, or a mix of inputs of its own.
//!
//! Monitoring stays apart from the others: solo rewires what a Monitor bus
//! hears (ADR-0021), and the monitor's own fader is a listening level, so
//! a Monitor bus may feed no recorded, streamed, VOD or destination mix,
//! directly or through other nodes. [`separation_issues`] reports
//! [`RoutingIssue::MonitorFeedsOutput`] otherwise. It is checked apart
//! from [`validate`](super::validate()), as
//! [`encoding_issues`](super::encoding_issues) is: a routing saved before
//! the rule still loads and runs, and an editor refuses the edit that
//! would break it.

use std::collections::BTreeSet;
use std::fmt;

use super::ids::BusId;
use super::model::{BusKind, NodeRef, RoutingDocument};
use super::routes::{DestinationMix, MixRef, Routes};
use super::validate::RoutingIssue;
use crate::ids::{AudioTrackId, DestinationId};

/// An output of the program's sound.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Output {
    /// What the user hears.
    Monitor,
    /// A recorded track.
    Recording(AudioTrackId),
    /// The live stream of destinations without a mix of their own.
    Streaming,
    /// The VOD track.
    Vod,
    /// A streaming destination with its own mix.
    Destination(DestinationId),
}

impl fmt::Display for Output {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Monitor => f.write_str("monitoring"),
            Self::Recording(track) => write!(f, "recorded track {}", track.get()),
            Self::Streaming => f.write_str("the streaming mix"),
            Self::Vod => f.write_str("the VOD track"),
            Self::Destination(id) => write!(f, "the mix of destination {}", id.get()),
        }
    }
}

/// The mix an output reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OutputMix {
    /// The post-fader output of a bus or a track.
    Mix(MixRef),
    /// The destination's own mix of inputs.
    Custom(DestinationId),
}

impl Routes {
    /// Every output the routes feed and the mix it reads: monitoring,
    /// the recorded tracks in file order, the streaming mix, the VOD
    /// track, then each destination with a mix of its own, in order.
    /// Outputs without a route are left out.
    #[must_use]
    pub fn outputs(&self) -> Vec<(Output, OutputMix)> {
        let mut outputs =
            Vec::with_capacity(self.recording.len() + self.destination_mixes.len() + 3);
        if let Some(bus) = self.monitoring.bus {
            outputs.push((Output::Monitor, OutputMix::Mix(MixRef::Bus(bus))));
        }
        outputs.extend(self.recording.iter().map(|route| {
            (
                Output::Recording(route.track),
                OutputMix::Mix(MixRef::Track(route.track)),
            )
        }));
        if let Some(mix) = self.streaming {
            outputs.push((Output::Streaming, OutputMix::Mix(mix)));
        }
        if let Some(track) = self.vod {
            outputs.push((Output::Vod, OutputMix::Mix(MixRef::Track(track))));
        }
        outputs.extend(
            self.destination_mixes
                .iter()
                .map(|(id, mix)| (Output::Destination(*id), destination_output(*id, mix))),
        );
        outputs
    }

    /// What destination `id` streams: its own mix, or the streaming mix
    /// when it has none. `None` when neither exists.
    #[must_use]
    pub fn destination_output(&self, id: DestinationId) -> Option<OutputMix> {
        match self.destination_mix(id) {
            Some(mix) => Some(destination_output(id, mix)),
            None => self.streaming.map(OutputMix::Mix),
        }
    }
}

fn destination_output(id: DestinationId, mix: &DestinationMix) -> OutputMix {
    match mix {
        DestinationMix::Follow(mix) => OutputMix::Mix(*mix),
        DestinationMix::Custom(_) => OutputMix::Custom(id),
    }
}

fn mix_node(mix: MixRef) -> NodeRef {
    match mix {
        MixRef::Bus(id) => NodeRef::Bus(id),
        MixRef::Track(id) => NodeRef::Track(id),
    }
}

/// The Monitor buses `node` hears, itself included, through any path.
fn monitors_upstream(document: &RoutingDocument, node: NodeRef) -> BTreeSet<BusId> {
    let mut monitors = BTreeSet::new();
    let mut seen = BTreeSet::from([node]);
    let mut stack = vec![node];
    while let Some(node) = stack.pop() {
        if let NodeRef::Bus(id) = node {
            if document.bus(id).is_some_and(|b| b.kind == BusKind::Monitor) {
                monitors.insert(id);
            }
        }
        for connection in document.connections.iter().filter(|c| c.to == node) {
            if seen.insert(connection.from) {
                stack.push(connection.from);
            }
        }
    }
    monitors
}

/// Every Monitor bus that feeds an output other than monitoring, with
/// the output, in the order of [`Routes::outputs`]. A custom destination
/// mix reads inputs only, which nothing feeds.
#[must_use]
pub fn separation_issues(document: &RoutingDocument) -> Vec<RoutingIssue> {
    let mut issues = Vec::new();
    for (output, mix) in document.routes.outputs() {
        let OutputMix::Mix(mix) = mix else {
            continue;
        };
        if output == Output::Monitor {
            continue;
        }
        for bus in monitors_upstream(document, mix_node(mix)) {
            issues.push(RoutingIssue::MonitorFeedsOutput { bus, output });
        }
    }
    issues
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio_routing::defaults::default_document;
    use crate::audio_routing::model::{InputKind, TapPoint};
    use crate::audio_routing::routes::CustomMixEntry;
    use crate::audio_routing::validate::validate;
    use openrecord_media_core::ChannelLayout;

    fn add_bus(document: &mut RoutingDocument, name: &str, kind: BusKind) -> BusId {
        let add = document.add_bus_command(name, kind, ChannelLayout::Stereo);
        add.apply(document).unwrap();
        document.buses.last().unwrap().id
    }

    fn connect(document: &mut RoutingDocument, from: NodeRef, to: NodeRef) {
        let connect = document.connect_command(from, to, TapPoint::PostFader);
        connect.apply(document).unwrap();
    }

    #[test]
    fn every_output_reads_its_own_route() {
        let mut document = default_document();
        let monitor = add_bus(&mut document, "Monitor", BusKind::Monitor);
        let master = document.master().unwrap().id;
        let desktop = document.inputs[0].id;
        let (first, sixth) = (document.tracks[0].id, document.tracks[5].id);
        document.routes.monitoring.bus = Some(monitor);
        document.routes.vod = Some(sixth);
        let (own, follow, other) = (
            DestinationId::from_raw(1),
            DestinationId::from_raw(2),
            DestinationId::from_raw(3),
        );
        document.routes.destination_mixes = vec![
            (
                own,
                DestinationMix::Custom(vec![CustomMixEntry {
                    input: desktop,
                    gain: 0.5,
                    muted: false,
                    tap: TapPoint::PostFader,
                }]),
            ),
            (follow, DestinationMix::Follow(MixRef::Track(first))),
        ];
        validate(&document).unwrap();

        let routes = &document.routes;
        let outputs = routes.outputs();
        let mut expected = vec![(Output::Monitor, OutputMix::Mix(MixRef::Bus(monitor)))];
        expected.extend(routes.recording.iter().map(|r| {
            (
                Output::Recording(r.track),
                OutputMix::Mix(MixRef::Track(r.track)),
            )
        }));
        expected.extend([
            (Output::Streaming, OutputMix::Mix(MixRef::Bus(master))),
            (Output::Vod, OutputMix::Mix(MixRef::Track(sixth))),
            (Output::Destination(own), OutputMix::Custom(own)),
            (
                Output::Destination(follow),
                OutputMix::Mix(MixRef::Track(first)),
            ),
        ]);
        assert_eq!(outputs, expected);
        assert_eq!(routes.destination_output(own), Some(OutputMix::Custom(own)));
        assert_eq!(
            routes.destination_output(other),
            Some(OutputMix::Mix(MixRef::Bus(master)))
        );
        let mut without = document.routes.clone();
        without.streaming = None;
        assert_eq!(without.destination_output(other), None);
    }

    #[test]
    fn a_monitor_bus_may_hear_anything_but_feed_no_other_output() {
        let mut document = default_document();
        let monitor = add_bus(&mut document, "Monitor", BusKind::Monitor);
        let master = document.master().unwrap().id;
        let desktop = NodeRef::Input(document.inputs[0].id);
        document.routes.monitoring.bus = Some(monitor);
        // Hearing the Master bus, an input and a track is fine.
        connect(&mut document, NodeRef::Bus(master), NodeRef::Bus(monitor));
        connect(&mut document, desktop, NodeRef::Bus(monitor));
        let first = NodeRef::Track(document.tracks[0].id);
        connect(&mut document, first, NodeRef::Bus(monitor));
        validate(&document).unwrap();
        assert_eq!(separation_issues(&document), vec![]);

        // Through an Aux bus into a recorded track, which is also the VOD
        // track and the mix a destination follows.
        let aux = add_bus(&mut document, "Aux", BusKind::Aux);
        let track = document.tracks[2].id;
        connect(&mut document, NodeRef::Bus(monitor), NodeRef::Bus(aux));
        connect(&mut document, NodeRef::Bus(aux), NodeRef::Track(track));
        document.routes.vod = Some(track);
        let destination = DestinationId::from_raw(9);
        document.routes.destination_mixes =
            vec![(destination, DestinationMix::Follow(MixRef::Bus(aux)))];
        // A routing saved like this still loads and runs.
        validate(&document).unwrap();
        let issues = separation_issues(&document);
        assert_eq!(
            issues,
            vec![
                RoutingIssue::MonitorFeedsOutput {
                    bus: monitor,
                    output: Output::Recording(track),
                },
                RoutingIssue::MonitorFeedsOutput {
                    bus: monitor,
                    output: Output::Vod,
                },
                RoutingIssue::MonitorFeedsOutput {
                    bus: monitor,
                    output: Output::Destination(destination),
                },
            ]
        );
        assert_eq!(
            issues[2].to_string(),
            format!("{monitor} is a monitoring bus and feeds the mix of destination 9")
        );

        // Streaming the Monitor bus itself is refused too.
        let mut streamed = default_document();
        let monitor = add_bus(&mut streamed, "Monitor", BusKind::Monitor);
        streamed.routes.streaming = Some(MixRef::Bus(monitor));
        validate(&streamed).unwrap();
        assert_eq!(
            separation_issues(&streamed),
            vec![RoutingIssue::MonitorFeedsOutput {
                bus: monitor,
                output: Output::Streaming,
            }]
        );
    }

    #[test]
    fn a_custom_destination_mix_never_hears_a_monitor_bus() {
        let mut document = default_document();
        let monitor = add_bus(&mut document, "Monitor", BusKind::Monitor);
        let add = document.add_input_command("Mic", InputKind::DefaultCapture);
        add.apply(&mut document).unwrap();
        let mic = document.inputs[1].id;
        connect(&mut document, NodeRef::Input(mic), NodeRef::Bus(monitor));
        document.routes.destination_mixes = vec![(
            DestinationId::from_raw(4),
            DestinationMix::Custom(vec![CustomMixEntry {
                input: mic,
                gain: 1.0,
                muted: false,
                tap: TapPoint::PreFader,
            }]),
        )];
        validate(&document).unwrap();
        assert_eq!(separation_issues(&document), vec![]);
    }
}

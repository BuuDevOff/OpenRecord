//! The searchable node creation menu, and the search for nodes already
//! in the graph.
//!
//! The menu lists the nodes the routing can run without a further
//! choice. A device, an application and an audio file are added where
//! they are chosen: in Settings > Audio and in the scenes.

use super::scene::{Item, Scene};
use crate::audio_routing::commands::RoutingCommand;
use crate::audio_routing::model::{
    BusKind, ChannelMap, ChannelRoute, InputKind, NodeRef, Point, ProcessorKind, RoutingCondition,
    RoutingDocument,
};
use crate::audio_routing::ChannelLayout;

/// What a menu entry creates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TemplateKind {
    /// An input on the default playback endpoint (desktop audio).
    DesktopAudio,
    /// An input on the default recording endpoint (a microphone).
    Microphone,
    /// A stereo bus of this role.
    Bus(BusKind),
    /// A stereo output track.
    Track,
    /// A stereo gain stage at unity.
    Gain,
    /// A stereo balance, centred.
    Balance,
    /// Mono to stereo: the one channel on both sides.
    MonoToStereo,
    /// Stereo to mono: both channels at half gain.
    StereoToMono,
    /// The left channel of a stereo signal, as mono.
    LeftChannel,
    /// The right channel of a stereo signal, as mono.
    RightChannel,
    /// A mono signal on the left of a stereo one.
    ToLeft,
    /// A mono signal on the right of a stereo one.
    ToRight,
    /// A sidechain input, keying nothing until a node is chosen.
    Sidechain,
    /// A stereo gate open while the condition has this value.
    Conditional(RoutingCondition, bool),
}

/// An entry of the node creation menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NodeTemplate {
    /// What the menu shows, and the new node's name.
    pub label: &'static str,
    /// Its section of the menu.
    pub category: &'static str,
    /// Other words it is found by.
    pub keywords: &'static str,
    /// What it creates.
    pub kind: TemplateKind,
}

const fn template(
    label: &'static str,
    category: &'static str,
    keywords: &'static str,
    kind: TemplateKind,
) -> NodeTemplate {
    NodeTemplate {
        label,
        category,
        keywords,
        kind,
    }
}

/// Every entry of the menu, in its order.
pub const TEMPLATES: &[NodeTemplate] = &[
    template(
        "Desktop audio",
        "Input",
        "system playback loopback speakers",
        TemplateKind::DesktopAudio,
    ),
    template(
        "Microphone",
        "Input",
        "mic capture voice device recording",
        TemplateKind::Microphone,
    ),
    template(
        "Master mix",
        "Routing",
        "main output bus",
        TemplateKind::Bus(BusKind::Master),
    ),
    template(
        "Submix",
        "Routing",
        "bus mix",
        TemplateKind::Bus(BusKind::Submix),
    ),
    template(
        "Group bus",
        "Routing",
        "fader together",
        TemplateKind::Bus(BusKind::Group),
    ),
    template(
        "Auxiliary send",
        "Routing",
        "aux bus return effects",
        TemplateKind::Bus(BusKind::Aux),
    ),
    template(
        "Monitoring bus",
        "Routing",
        "headphones listen solo",
        TemplateKind::Bus(BusKind::Monitor),
    ),
    template(
        "Track",
        "Output",
        "recording stream vod output",
        TemplateKind::Track,
    ),
    template(
        "Device output",
        "Output",
        "physical virtual cable speakers headphones interface play playback",
        TemplateKind::Bus(BusKind::Output),
    ),
    template(
        "Gain",
        "Processing",
        "volume level amplify attenuate",
        TemplateKind::Gain,
    ),
    template(
        "Stereo balance",
        "Processing",
        "pan left right",
        TemplateKind::Balance,
    ),
    template(
        "Mono to stereo",
        "Processing",
        "upmix channel duplicate",
        TemplateKind::MonoToStereo,
    ),
    template(
        "Stereo to mono",
        "Processing",
        "downmix channel fold merge",
        TemplateKind::StereoToMono,
    ),
    template(
        "Left channel",
        "Processing",
        "split splitter extract mono",
        TemplateKind::LeftChannel,
    ),
    template(
        "Right channel",
        "Processing",
        "split splitter extract mono",
        TemplateKind::RightChannel,
    ),
    template(
        "To the left channel",
        "Processing",
        "merge merger combine stereo place",
        TemplateKind::ToLeft,
    ),
    template(
        "To the right channel",
        "Processing",
        "merge merger combine stereo place",
        TemplateKind::ToRight,
    ),
    template(
        "Sidechain input",
        "Routing",
        "duck ducking key compressor voice over music",
        TemplateKind::Sidechain,
    ),
    template(
        "While recording",
        "Routing",
        "conditional condition gate record only",
        TemplateKind::Conditional(RoutingCondition::Recording, true),
    ),
    template(
        "Except while recording",
        "Routing",
        "conditional condition gate record not",
        TemplateKind::Conditional(RoutingCondition::Recording, false),
    ),
    template(
        "While live",
        "Routing",
        "conditional condition gate stream only",
        TemplateKind::Conditional(RoutingCondition::Live, true),
    ),
    template(
        "Except while live",
        "Routing",
        "conditional condition gate stream not",
        TemplateKind::Conditional(RoutingCondition::Live, false),
    ),
];

/// How well `term` matches an entry, lower is better; `None` when it
/// does not.
fn score(template: &NodeTemplate, term: &str) -> Option<u8> {
    let label = template.label.to_lowercase();
    if label.starts_with(term) {
        Some(0)
    } else if label.split_whitespace().any(|w| w.starts_with(term)) {
        Some(1)
    } else if label.contains(term) {
        Some(2)
    } else if template
        .keywords
        .split_whitespace()
        .any(|w| w.starts_with(term))
        || template.category.to_lowercase().starts_with(term)
    {
        Some(3)
    } else {
        None
    }
}

/// The menu entries matching `query`, best first: every word of the
/// query must start a word of the entry's label, keywords or section (or
/// appear in its label); entries are ranked by how close their label is.
/// An empty query lists everything. A Master mix is not offered to a
/// document that has one.
#[must_use]
pub fn search(document: &RoutingDocument, query: &str) -> Vec<&'static NodeTemplate> {
    let query = query.to_lowercase();
    let terms: Vec<&str> = query.split_whitespace().collect();
    let mut found: Vec<(u32, usize, &'static NodeTemplate)> = TEMPLATES
        .iter()
        .enumerate()
        .filter(|(_, t)| {
            t.kind != TemplateKind::Bus(BusKind::Master) || document.master().is_none()
        })
        .filter_map(|(i, t)| {
            let mut total = 0_u32;
            for term in &terms {
                total += u32::from(score(t, term)?);
            }
            Some((total, i, t))
        })
        .collect();
    found.sort_by_key(|(total, i, _)| (*total, *i));
    found.into_iter().map(|(_, _, t)| t).collect()
}

/// The command creating the node of `template` at `at`, as one step,
/// with the node it creates. Identifiers are allocated from `document`.
/// A track is named after its place ("Track 7") and added unrecorded. A
/// monitoring bus becomes the one the user hears when there is none. A
/// device output plays nowhere until its device is chosen.
pub fn create_command(
    document: &mut RoutingDocument,
    template: &NodeTemplate,
    at: Point,
) -> (RoutingCommand, NodeRef) {
    let stereo = ChannelLayout::Stereo;
    let route = |from, to, gain| ChannelRoute { from, to, gain };
    let map = |output, routes| ProcessorKind::ChannelMap(ChannelMap { output, routes });
    let add = match template.kind {
        TemplateKind::DesktopAudio => {
            document.add_input_command(template.label, InputKind::DefaultLoopback)
        }
        TemplateKind::Microphone => {
            document.add_input_command(template.label, InputKind::DefaultCapture)
        }
        TemplateKind::Bus(kind) => document.add_bus_command(template.label, kind, stereo),
        TemplateKind::Track => {
            let name = format!("Track {}", document.tracks.len() + 1);
            document.add_track_command(name)
        }
        TemplateKind::Gain => document.add_processor_command(
            template.label,
            stereo,
            ProcessorKind::Gain { gain: 1.0 },
        ),
        TemplateKind::Balance => document.add_processor_command(
            template.label,
            stereo,
            ProcessorKind::Balance { balance: 0.0 },
        ),
        TemplateKind::MonoToStereo => document.add_processor_command(
            template.label,
            ChannelLayout::Mono,
            map(stereo, vec![route(0, 0, 1.0), route(0, 1, 1.0)]),
        ),
        TemplateKind::StereoToMono => document.add_processor_command(
            template.label,
            stereo,
            map(
                ChannelLayout::Mono,
                vec![route(0, 0, 0.5), route(1, 0, 0.5)],
            ),
        ),
        TemplateKind::LeftChannel => document.add_processor_command(
            template.label,
            stereo,
            map(ChannelLayout::Mono, vec![route(0, 0, 1.0)]),
        ),
        TemplateKind::RightChannel => document.add_processor_command(
            template.label,
            stereo,
            map(ChannelLayout::Mono, vec![route(1, 0, 1.0)]),
        ),
        TemplateKind::ToLeft => document.add_processor_command(
            template.label,
            ChannelLayout::Mono,
            map(stereo, vec![route(0, 0, 1.0)]),
        ),
        TemplateKind::ToRight => document.add_processor_command(
            template.label,
            ChannelLayout::Mono,
            map(stereo, vec![route(0, 1, 1.0)]),
        ),
        TemplateKind::Sidechain => document.add_processor_command(
            template.label,
            stereo,
            ProcessorKind::Sidechain { target: None },
        ),
        TemplateKind::Conditional(condition, pass_when) => document.add_processor_command(
            template.label,
            stereo,
            ProcessorKind::Conditional {
                condition,
                pass_when,
            },
        ),
    };
    let node = match &add {
        RoutingCommand::AddInput { input, .. } => NodeRef::Input(input.id),
        RoutingCommand::AddBus { bus, .. } => NodeRef::Bus(bus.id),
        RoutingCommand::AddTrack { track, .. } => NodeRef::Track(track.id),
        RoutingCommand::AddProcessor { processor, .. } => NodeRef::Processor(processor.id),
        // The builders above only make additions.
        _ => unreachable!("a node addition"),
    };
    let route = match &add {
        RoutingCommand::AddBus { bus, .. } if bus.kind == BusKind::Monitor => {
            document.monitoring_route_command(bus.id)
        }
        _ => None,
    };
    let mut commands = vec![add, RoutingCommand::MoveNode { node, position: at }];
    commands.extend(route);
    (RoutingCommand::Batch(commands), node)
}

/// The boxes whose title contains `query` (case ignored), those it
/// starts first, then in drawing order. An empty query finds nothing.
#[must_use]
pub fn find_nodes(scene: &Scene, query: &str) -> Vec<Item> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<(bool, usize, Item)> = scene
        .nodes()
        .iter()
        .enumerate()
        .filter_map(|(i, n)| {
            let title = n.title.to_lowercase();
            title
                .contains(&query)
                .then(|| (!title.starts_with(&query), i, n.item))
        })
        .collect();
    found.sort_unstable();
    found.into_iter().map(|(_, _, item)| item).collect()
}

#[cfg(test)]
// Positions on the grid and simple fractions are exact.
#[allow(clippy::float_cmp)]
mod tests {
    use super::*;
    use crate::audio_routing::defaults::default_document;
    use crate::audio_routing::node_editor::geometry::point;
    use crate::audio_routing::validate::validate;

    fn labels(found: &[&NodeTemplate]) -> Vec<&'static str> {
        found.iter().map(|t| t.label).collect()
    }

    #[test]
    fn search_ranks_labels_before_keywords() {
        let empty = RoutingDocument::empty();
        assert_eq!(search(&empty, "").len(), TEMPLATES.len());
        assert_eq!(labels(&search(&empty, "mic"))[0], "Microphone");
        assert_eq!(
            labels(&search(&empty, "MONO")),
            vec![
                "Mono to stereo",
                "Stereo to mono",
                "Left channel",
                "Right channel"
            ]
        );
        assert_eq!(
            labels(&search(&empty, "split")),
            vec!["Left channel", "Right channel"]
        );
        assert_eq!(labels(&search(&empty, "aux bus")), vec!["Auxiliary send"]);
        assert_eq!(search(&empty, "zzz").len(), 0);
        // A document with a Master is not offered another.
        let document = default_document();
        assert_eq!(search(&document, "master").len(), 0);
        assert_eq!(labels(&search(&empty, "master")), vec!["Master mix"]);
    }

    #[test]
    fn every_entry_creates_a_valid_node_where_asked() {
        for template in TEMPLATES {
            let mut document = default_document();
            if template.kind == TemplateKind::Bus(BusKind::Master) {
                continue;
            }
            let (command, node) = create_command(&mut document, template, point(48.0, 96.0));
            let before = document.clone();
            let inverse = command.apply(&mut document).unwrap();
            assert!(document.contains(node), "{}", template.label);
            assert!(document
                .editor
                .positions
                .contains(&(node, point(48.0, 96.0))));
            validate(&document).unwrap_or_else(|e| panic!("{}: {e:?}", template.label));
            inverse.apply(&mut document).unwrap();
            assert_eq!(document, before);
        }
        let mut document = default_document();
        let track = TEMPLATES
            .iter()
            .find(|t| t.kind == TemplateKind::Track)
            .unwrap();
        let (command, node) = create_command(&mut document, track, point(0.0, 0.0));
        command.apply(&mut document).unwrap();
        let NodeRef::Track(id) = node else {
            panic!("a track")
        };
        assert_eq!(document.track(id).unwrap().name, "Track 7");
    }

    #[test]
    fn nodes_are_found_by_name() {
        let document = default_document();
        let scene = Scene::build(&document, &[]);
        let found = find_nodes(&scene, "track 1");
        assert_eq!(
            found,
            vec![Item::Node(NodeRef::Track(document.tracks[0].id))]
        );
        let audio = find_nodes(&scene, "audio");
        assert_eq!(
            audio,
            vec![Item::Node(NodeRef::Input(document.inputs[0].id))]
        );
        // "Master" starts with "mas"; nothing else contains it.
        assert_eq!(find_nodes(&scene, "MAS").len(), 1);
        assert_eq!(find_nodes(&scene, "  ").len(), 0);
    }

    #[test]
    fn the_first_monitoring_bus_added_is_the_one_the_user_hears() {
        let monitoring = TEMPLATES
            .iter()
            .find(|t| t.kind == TemplateKind::Bus(BusKind::Monitor))
            .unwrap();
        let mut document = default_document();
        let (command, first) = create_command(&mut document, monitoring, point(0.0, 0.0));
        let before = document.clone();
        let inverse = command.apply(&mut document).unwrap();
        assert_eq!(
            document.monitoring_bus().map(|b| NodeRef::Bus(b.id)),
            Some(first)
        );
        // One step: its undo takes back the route with the bus.
        inverse.apply(&mut document).unwrap();
        assert_eq!(document, before);
        command.apply(&mut document).unwrap();
        // A second one leaves the user on the first.
        let (command, second) = create_command(&mut document, monitoring, point(0.0, 96.0));
        command.apply(&mut document).unwrap();
        assert!(document.contains(second));
        assert_eq!(
            document.monitoring_bus().map(|b| NodeRef::Bus(b.id)),
            Some(first)
        );
        validate(&document).unwrap();
    }
}

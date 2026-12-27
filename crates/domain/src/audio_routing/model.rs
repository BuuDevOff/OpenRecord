//! Nodes, connections and the editor layout of a routing document.

use std::collections::BTreeMap;
use std::fmt;

use openrecord_media_core::ChannelLayout;

use super::effects::EffectChain;
use super::ids::{BusId, ConnectionId, GroupId, InputId, ProcessorId};
use super::monitoring::MonitorMode;
use super::network::NetworkSource;
use super::routes::Routes;
use crate::ids::{AudioTrackId, SourceId};

/// An sRGB colour, for inputs, tracks, buses, processors and editor
/// groups.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgb {
    /// Red.
    pub r: u8,
    /// Green.
    pub g: u8,
    /// Blue.
    pub b: u8,
}

impl Rgb {
    /// A colour from its components.
    #[must_use]
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }
}

/// An ISO 639-2/T language code: three lower-case ASCII letters, such as
/// `eng`, `fra` or `und` (undetermined). Only the form is checked; the
/// registry itself is not embedded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Language([u8; 3]);

impl Language {
    /// `und`: undetermined, the default of a new track.
    pub const UNDETERMINED: Self = Self(*b"und");

    /// Parse a three-letter lower-case code.
    #[must_use]
    pub fn parse(code: &str) -> Option<Self> {
        let bytes: [u8; 3] = code.as_bytes().try_into().ok()?;
        bytes
            .iter()
            .all(u8::is_ascii_lowercase)
            .then_some(Self(bytes))
    }

    /// The code.
    #[must_use]
    pub fn as_str(&self) -> &str {
        // Only ASCII lower-case letters are ever stored.
        std::str::from_utf8(&self.0).unwrap_or("und")
    }
}

impl fmt::Display for Language {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Fader, pan, mute and solo of a mixing node.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Strip {
    /// Linear gain of the fader (1.0 = unity), in `0..=MAX_GAIN`.
    pub gain: f32,
    /// Silences the post-fader signal. Pre-fader sends are unaffected.
    pub muted: bool,
    /// Monitoring only: while any node is soloed, monitoring buses hear
    /// the soloed nodes and nothing else.
    pub solo: bool,
    /// Stereo pan after the fader, in `-1.0..=1.0` (0 is centre): the
    /// side panned away from is scaled by `1 - |pan|`, the other stays at
    /// unity. Applied to stereo nodes only; a node of another layout keeps
    /// it without effect.
    pub pan: f32,
}

impl Default for Strip {
    fn default() -> Self {
        Self {
            gain: 1.0,
            muted: false,
            solo: false,
            pan: 0.0,
        }
    }
}

/// A remembered audio endpoint.
///
/// The endpoint identifier survives restarts and a USB unplug and replug
/// but changes when the driver is reinstalled or updated; the name is the
/// fallback the engine uses when the identifier no longer resolves.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DeviceRef {
    /// Backend-specific endpoint identifier (the MMDevice endpoint id on
    /// Windows).
    pub endpoint_id: String,
    /// Friendly name when the reference was saved.
    pub name_hint: Option<String>,
    /// A more durable identifier, reserved for the platforms that
    /// provide one. Not read yet.
    pub stable_id: Option<String>,
}

/// What an input captures.
///
/// The device kinds and applications are captured by the engine, the
/// network and plugins are received by it, and media files are played
/// (ADR-0173, ADR-0323, ADR-0342); a scene source is played by its scene
/// (ADR-0274).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum InputKind {
    /// What the default playback endpoint plays ("Desktop Audio"),
    /// following the user when the default changes.
    DefaultLoopback,
    /// What one playback endpoint plays.
    Loopback(DeviceRef),
    /// The default recording endpoint (microphone).
    DefaultCapture,
    /// One recording endpoint.
    Capture(DeviceRef),
    /// The audio of one application and its child processes, while it
    /// plays (ADR-0323).
    Application {
        /// Executable name, such as `game.exe`.
        executable: String,
    },
    /// Reserved: the audio of a scene source.
    SceneSource(SourceId),
    /// An audio file (WAV), played as an input (ADR-0173).
    MediaFile {
        /// Path of the file.
        path: String,
        /// Whether playback starts over at the end of the file instead of
        /// going silent.
        looping: bool,
    },
    /// A live sound another computer or program serves on the network,
    /// while it does (ADR-0323).
    Network(NetworkSource),
    /// The sound a plugin makes, while it runs (ADR-0342).
    Plugin {
        /// Plugin identifier.
        plugin: String,
        /// Which of its sounds: [`PLUGIN_SOUND`](super::PLUGIN_SOUND).
        source: String,
    },
}

impl InputKind {
    /// Whether this kind is a device the engine captures.
    #[must_use]
    pub fn is_device(&self) -> bool {
        matches!(
            self,
            Self::DefaultLoopback | Self::Loopback(_) | Self::DefaultCapture | Self::Capture(_)
        )
    }

    /// Whether this kind records a capture endpoint (a microphone or a
    /// line input), as opposed to playback audio.
    #[must_use]
    pub fn is_capture(&self) -> bool {
        matches!(self, Self::DefaultCapture | Self::Capture(_))
    }

    /// Whether the engine makes this kind heard today: the device kinds,
    /// media files (ADR-0173), applications and the network (ADR-0323),
    /// and the sound of a plugin (ADR-0342). A scene source is silent on
    /// its own.
    #[must_use]
    pub fn is_played(&self) -> bool {
        self.is_device()
            || matches!(
                self,
                Self::MediaFile { .. } | Self::Application { .. } | Self::Network(_)
            )
            || self.played_plugin().is_some()
    }
}

/// An input node. Its signal is stereo: the engine converts every device
/// to stereo (a mono device on both channels).
#[derive(Debug, Clone, PartialEq)]
pub struct Input {
    /// Identifier.
    pub id: InputId,
    /// User-visible name.
    pub name: String,
    /// What it captures.
    pub kind: InputKind,
    /// Linear gain trim of the device's signal (1.0 = unity), in
    /// `0..=MAX_GAIN`. It comes before everything else of the input: its
    /// effects, its fader, its meter and its pre-fader sends. A
    /// scene source keeps it without effect.
    pub trim: f32,
    /// Fader, mute and solo.
    pub strip: Strip,
    /// How the input is monitored (ADR-0154): off, on the monitoring bus
    /// only, or there and in its other routes.
    pub monitor: MonitorMode,
    /// How much later than it was captured the input is mixed, in
    /// milliseconds, in `0..=MAX_SYNC_OFFSET_MS` (ADR-0155): it lines the
    /// input up with video that reaches the canvas late. Everything of
    /// the input hears the delayed signal. A scene source keeps
    /// it without effect.
    pub sync_offset_ms: u32,
    /// Colour of its mixer strip and its box in the editor, if the user
    /// chose one (ADR-0182); `None` draws the neutral colour of an input.
    pub color: Option<Rgb>,
}

impl Input {
    /// Layout of every input's signal.
    pub const LAYOUT: ChannelLayout = ChannelLayout::Stereo;

    /// The trim of a new input: unity.
    pub const UNITY_TRIM: f32 = 1.0;
}

/// An output track: recorded, streamed, kept for VOD, or monitored.
#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    /// Identifier.
    pub id: AudioTrackId,
    /// User-visible name, written as the track's handler name.
    pub name: String,
    /// Colour in the mixer and the editor.
    pub color: Rgb,
    /// Channel layout of the track.
    pub layout: ChannelLayout,
    /// Language written to the container.
    pub language: Language,
    /// Free key-value metadata, at most `MAX_METADATA` entries.
    pub metadata: Vec<(String, String)>,
    /// Fader, mute and solo.
    pub strip: Strip,
}

/// Role of a bus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BusKind {
    /// The Master Mix. At most one per document.
    Master,
    /// A submix of several inputs.
    Submix,
    /// A group whose fader controls its members together.
    Group,
    /// An auxiliary send bus.
    Aux,
    /// A monitoring bus. Solo acts on monitoring buses only.
    Monitor,
    /// A device output: a bus played on a playback device of its own,
    /// physical or virtual, that
    /// [`Routes::device_outputs`](super::routes::Routes::device_outputs)
    /// names (ADR-0323).
    Output,
}

/// A summing bus.
#[derive(Debug, Clone, PartialEq)]
pub struct Bus {
    /// Identifier.
    pub id: BusId,
    /// User-visible name.
    pub name: String,
    /// Role.
    pub kind: BusKind,
    /// Channel layout.
    pub layout: ChannelLayout,
    /// Colour in the mixer and the editor.
    pub color: Rgb,
    /// Fader, mute and solo.
    pub strip: Strip,
}

/// One coefficient of a channel map: output channel `to` receives input
/// channel `from` times `gain`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChannelRoute {
    /// Input channel index.
    pub from: u8,
    /// Output channel index.
    pub to: u8,
    /// Linear gain.
    pub gain: f32,
}

/// An explicit channel matrix to another layout: split, merge, mono to
/// stereo and back, up- and downmix.
#[derive(Debug, Clone, PartialEq)]
pub struct ChannelMap {
    /// Layout of the output.
    pub output: ChannelLayout,
    /// Non-zero coefficients. Channels no route reaches are silent.
    pub routes: Vec<ChannelRoute>,
}

/// A state of the application that a conditional node follows
/// (ADR-0200).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RoutingCondition {
    /// A recording is running.
    Recording,
    /// The program is live on at least one destination.
    Live,
}

impl RoutingCondition {
    /// Every condition, in a fixed order.
    pub const ALL: [Self; 2] = [Self::Recording, Self::Live];

    /// Position of the condition in [`Self::ALL`].
    #[must_use]
    pub fn index(self) -> usize {
        match self {
            Self::Recording => 0,
            Self::Live => 1,
        }
    }
}

impl fmt::Display for RoutingCondition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Recording => "recording",
            Self::Live => "live",
        })
    }
}

/// What a processing node does.
#[derive(Debug, Clone, PartialEq)]
pub enum ProcessorKind {
    /// A gain stage.
    Gain {
        /// Linear gain, in `0..=MAX_GAIN`.
        gain: f32,
    },
    /// Stereo balance: `-1.0` keeps the left channel only, `1.0` the
    /// right one, `0.0` both at unity. The quieter side is attenuated
    /// linearly; the louder side stays at unity.
    Balance {
        /// Balance in `-1.0..=1.0`.
        balance: f32,
    },
    /// A channel matrix.
    ChannelMap(ChannelMap),
    /// A sidechain input (ADR-0200): the compressors of `target` listen
    /// to what is connected here instead of to their own signal, so a
    /// voice ducks the music. It feeds no node.
    Sidechain {
        /// The node keyed; `None` until one is chosen, and once it was
        /// removed. A node has at most one sidechain input.
        target: Option<NodeRef>,
    },
    /// A gate that follows the application (ADR-0200): the signal passes
    /// while `condition` has the value `pass_when` and is silent
    /// otherwise.
    Conditional {
        /// What it follows.
        condition: RoutingCondition,
        /// The value that lets the signal through.
        pass_when: bool,
    },
}

/// A processing node with one input layout.
#[derive(Debug, Clone, PartialEq)]
pub struct Processor {
    /// Identifier.
    pub id: ProcessorId,
    /// User-visible name.
    pub name: String,
    /// Layout of the input. Balance needs stereo.
    pub layout: ChannelLayout,
    /// What it does.
    pub kind: ProcessorKind,
    /// Colour in the editor, if the user chose one (ADR-0182); `None`
    /// draws the neutral colour of a processor.
    pub color: Option<Rgb>,
}

impl Processor {
    /// Layout of the output: the map's output for a channel map, the
    /// input layout otherwise.
    #[must_use]
    pub fn output_layout(&self) -> ChannelLayout {
        match &self.kind {
            ProcessorKind::ChannelMap(map) => map.output,
            _ => self.layout,
        }
    }
}

/// A node of the routing graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum NodeRef {
    /// An input.
    Input(InputId),
    /// A bus.
    Bus(BusId),
    /// A track.
    Track(AudioTrackId),
    /// A processor.
    Processor(ProcessorId),
}

impl fmt::Display for NodeRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Input(id) => id.fmt(f),
            Self::Bus(id) => id.fmt(f),
            Self::Track(id) => write!(f, "track {}", id.get()),
            Self::Processor(id) => id.fmt(f),
        }
    }
}

/// Which signal of its source node a connection reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TapPoint {
    /// Before the effects, the fader and mute (ADR-0352): the node's
    /// sources summed, or an input's signal after its trim and its sync
    /// offset.
    PreEffects,
    /// After the effects, before the fader and mute.
    PreFader,
    /// After the effects, the fader and mute.
    PostFader,
}

impl TapPoint {
    /// Every point, in the order of the signal.
    pub const ALL: [Self; 3] = [Self::PreEffects, Self::PreFader, Self::PostFader];
}

/// A connection from the output of one node into another.
#[derive(Debug, Clone, PartialEq)]
pub struct Connection {
    /// Identifier.
    pub id: ConnectionId,
    /// Source node.
    pub from: NodeRef,
    /// Destination node. Never an input.
    pub to: NodeRef,
    /// Linear gain of the connection.
    pub gain: f32,
    /// Silences this connection only.
    pub muted: bool,
    /// Signal read from the source node.
    pub tap: TapPoint,
    /// Explicit channel routes, from the source's output channels to the
    /// destination's input channels. `None` converts between the two
    /// layouts with the default matrices (ADR-0021).
    pub map: Option<Vec<ChannelRoute>>,
}

/// A position in the editor's canvas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    /// Horizontal coordinate.
    pub x: f32,
    /// Vertical coordinate.
    pub y: f32,
}

/// The visible area of the editor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Viewport {
    /// Canvas coordinate at the centre of the view.
    pub center: Point,
    /// Zoom factor, `0.1..=8.0`.
    pub zoom: f32,
}

impl Default for Viewport {
    fn default() -> Self {
        Self {
            center: Point { x: 0.0, y: 0.0 },
            zoom: 1.0,
        }
    }
}

/// A named, collapsible group of nodes in the editor. Groups organise
/// the canvas only; they do not change the signal.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeGroup {
    /// Identifier.
    pub id: GroupId,
    /// User-visible name.
    pub name: String,
    /// Members.
    pub nodes: Vec<NodeRef>,
    /// Whether the group is drawn collapsed.
    pub collapsed: bool,
    /// Colour.
    pub color: Rgb,
}

/// Node positions, groups and viewport of the node editor.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EditorLayout {
    /// Position of each placed node. Nodes without one are laid out
    /// automatically.
    pub positions: Vec<(NodeRef, Point)>,
    /// Groups.
    pub groups: Vec<NodeGroup>,
    /// Visible area.
    pub viewport: Viewport,
}

impl EditorLayout {
    /// Lowest zoom factor.
    pub const MIN_ZOOM: f32 = 0.1;
    /// Highest zoom factor.
    pub const MAX_ZOOM: f32 = 8.0;
}

/// The whole routing of a profile.
///
/// Vectors keep the user's order (tracks in particular: their order is
/// the order of the mixer and, through [`Routes::recording`], of the
/// recorded file). Identifiers come from [`Self::allocate_id`].
#[derive(Debug, Clone, PartialEq)]
pub struct RoutingDocument {
    /// Inputs.
    pub inputs: Vec<Input>,
    /// Tracks.
    pub tracks: Vec<Track>,
    /// Buses.
    pub buses: Vec<Bus>,
    /// Processing nodes.
    pub processors: Vec<Processor>,
    /// Connections.
    pub connections: Vec<Connection>,
    /// Recording, streaming, VOD, monitoring and destination routes.
    pub routes: Routes,
    /// Editor layout.
    pub editor: EditorLayout,
    /// Effect chains, by node (ADR-0071). A node without an entry has no
    /// effect; the edit commands never leave an empty chain here.
    pub effects: BTreeMap<NodeRef, EffectChain>,
    next_id: u64,
}

impl RoutingDocument {
    /// A document with nothing in it. It does not validate (a document
    /// records at least one track); see
    /// [`defaults::default_document`](super::defaults::default_document).
    #[must_use]
    pub fn empty() -> Self {
        Self {
            inputs: Vec::new(),
            tracks: Vec::new(),
            buses: Vec::new(),
            processors: Vec::new(),
            connections: Vec::new(),
            routes: Routes::default(),
            editor: EditorLayout::default(),
            effects: BTreeMap::new(),
            next_id: 1,
        }
    }

    /// The next identifier [`Self::allocate_id`] will hand out.
    #[must_use]
    pub fn next_id(&self) -> u64 {
        self.next_id
    }

    /// A new identifier, never handed out before by this document.
    pub fn allocate_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// Restore the identifier counter, when loading a saved document. The
    /// counter never goes back: the larger of `next_id` and the current
    /// value is kept. Validation rejects a counter at or below an
    /// identifier in use.
    #[must_use]
    pub fn with_next_id(mut self, next_id: u64) -> Self {
        self.next_id = self.next_id.max(next_id);
        self
    }

    /// Raise the counter to at least `next_id`.
    pub(crate) fn raise_next_id(&mut self, next_id: u64) {
        self.next_id = self.next_id.max(next_id);
    }

    /// The input `id`.
    #[must_use]
    pub fn input(&self, id: InputId) -> Option<&Input> {
        self.inputs.iter().find(|i| i.id == id)
    }

    /// The track `id`.
    #[must_use]
    pub fn track(&self, id: AudioTrackId) -> Option<&Track> {
        self.tracks.iter().find(|t| t.id == id)
    }

    /// The bus `id`.
    #[must_use]
    pub fn bus(&self, id: BusId) -> Option<&Bus> {
        self.buses.iter().find(|b| b.id == id)
    }

    /// The processor `id`.
    #[must_use]
    pub fn processor(&self, id: ProcessorId) -> Option<&Processor> {
        self.processors.iter().find(|p| p.id == id)
    }

    /// The connection `id`.
    #[must_use]
    pub fn connection(&self, id: ConnectionId) -> Option<&Connection> {
        self.connections.iter().find(|c| c.id == id)
    }

    /// The effect chain of `node`, if it has one.
    #[must_use]
    pub fn effect_chain(&self, node: NodeRef) -> Option<&EffectChain> {
        self.effects.get(&node)
    }

    /// The Master bus, if there is one.
    #[must_use]
    pub fn master(&self) -> Option<&Bus> {
        self.buses.iter().find(|b| b.kind == BusKind::Master)
    }

    /// Whether `node` exists.
    #[must_use]
    pub fn contains(&self, node: NodeRef) -> bool {
        match node {
            NodeRef::Input(id) => self.input(id).is_some(),
            NodeRef::Bus(id) => self.bus(id).is_some(),
            NodeRef::Track(id) => self.track(id).is_some(),
            NodeRef::Processor(id) => self.processor(id).is_some(),
        }
    }

    /// Layout of the signal `node` receives, if it exists. Inputs receive
    /// nothing; their own layout is returned.
    #[must_use]
    pub fn input_layout(&self, node: NodeRef) -> Option<ChannelLayout> {
        match node {
            NodeRef::Input(id) => self.input(id).map(|_| Input::LAYOUT),
            NodeRef::Bus(id) => self.bus(id).map(|b| b.layout),
            NodeRef::Track(id) => self.track(id).map(|t| t.layout),
            NodeRef::Processor(id) => self.processor(id).map(|p| p.layout),
        }
    }

    /// Layout of the signal `node` sends, if it exists.
    #[must_use]
    pub fn output_layout(&self, node: NodeRef) -> Option<ChannelLayout> {
        match node {
            NodeRef::Processor(id) => self.processor(id).map(Processor::output_layout),
            other => self.input_layout(other),
        }
    }

    /// Layout of what a connection reading `node` at `tap` receives, if
    /// the node exists: what it was sent up to its fader, what it sends
    /// after.
    #[must_use]
    pub fn tap_layout(&self, node: NodeRef, tap: TapPoint) -> Option<ChannelLayout> {
        match tap {
            TapPoint::PreEffects | TapPoint::PreFader => self.input_layout(node),
            TapPoint::PostFader => self.output_layout(node),
        }
    }

    /// Fader, mute and solo of `node`, for the nodes that have one.
    #[must_use]
    pub fn strip(&self, node: NodeRef) -> Option<Strip> {
        match node {
            NodeRef::Input(id) => self.input(id).map(|i| i.strip),
            NodeRef::Bus(id) => self.bus(id).map(|b| b.strip),
            NodeRef::Track(id) => self.track(id).map(|t| t.strip),
            NodeRef::Processor(_) => None,
        }
    }

    /// The name of `node`, if the document has it.
    #[must_use]
    pub fn name_of(&self, node: NodeRef) -> Option<&str> {
        match node {
            NodeRef::Input(id) => self.input(id).map(|n| n.name.as_str()),
            NodeRef::Bus(id) => self.bus(id).map(|n| n.name.as_str()),
            NodeRef::Track(id) => self.track(id).map(|n| n.name.as_str()),
            NodeRef::Processor(id) => self.processor(id).map(|n| n.name.as_str()),
        }
    }

    /// The colour of `node`, if it exists and has one: always for a bus
    /// or a track, when the user chose one for an input or a processor
    /// (ADR-0182).
    #[must_use]
    pub fn color(&self, node: NodeRef) -> Option<Rgb> {
        match node {
            NodeRef::Input(id) => self.input(id).and_then(|i| i.color),
            NodeRef::Bus(id) => self.bus(id).map(|b| b.color),
            NodeRef::Track(id) => self.track(id).map(|t| t.color),
            NodeRef::Processor(id) => self.processor(id).and_then(|p| p.color),
        }
    }

    /// Every node, inputs first, then buses, tracks and processors.
    pub fn nodes(&self) -> impl Iterator<Item = NodeRef> + '_ {
        self.inputs
            .iter()
            .map(|i| NodeRef::Input(i.id))
            .chain(self.buses.iter().map(|b| NodeRef::Bus(b.id)))
            .chain(self.tracks.iter().map(|t| NodeRef::Track(t.id)))
            .chain(self.processors.iter().map(|p| NodeRef::Processor(p.id)))
    }

    /// Every identifier in use, as raw values (nodes, connections,
    /// groups).
    pub fn used_ids(&self) -> impl Iterator<Item = u64> + '_ {
        self.inputs
            .iter()
            .map(|i| i.id.get())
            .chain(self.buses.iter().map(|b| b.id.get()))
            .chain(self.tracks.iter().map(|t| t.id.get()))
            .chain(self.processors.iter().map(|p| p.id.get()))
            .chain(self.connections.iter().map(|c| c.id.get()))
            .chain(self.editor.groups.iter().map(|g| g.id.get()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_are_three_lower_case_letters() {
        assert_eq!(Language::parse("eng").unwrap().as_str(), "eng");
        assert_eq!(Language::UNDETERMINED.to_string(), "und");
        for bad in ["en", "engl", "ENG", "e1g", "", "éng"] {
            assert_eq!(Language::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn every_kind_is_played_but_a_scene_source_and_an_unknown_plugin_sound() {
        let file = InputKind::MediaFile {
            path: "intro.wav".into(),
            looping: false,
        };
        assert!(file.is_played() && !file.is_device() && !file.is_capture());
        assert!(InputKind::DefaultCapture.is_played());
        assert!(InputKind::DefaultLoopback.is_played());
        let game = InputKind::Application {
            executable: "game.exe".into(),
        };
        assert!(game.is_played() && !game.is_device() && !game.is_capture());
        let synth = |source: &str| InputKind::Plugin {
            plugin: "org.example.synth".into(),
            source: source.into(),
        };
        assert!(synth("main").is_played() && !synth("main").is_device());
        assert!(!synth("second").is_played());
        assert!(!InputKind::SceneSource(SourceId::from_raw(1)).is_played());
    }

    #[test]
    fn the_counter_never_goes_back() {
        let mut document = RoutingDocument::empty();
        assert_eq!(document.allocate_id(), 1);
        assert_eq!(document.allocate_id(), 2);
        let document = document.with_next_id(1);
        assert_eq!(document.next_id(), 3);
        let document = document.with_next_id(10);
        assert_eq!(document.next_id(), 10);
    }

    #[test]
    fn processors_report_their_output_layout() {
        let map = Processor {
            id: ProcessorId::from_raw(1),
            name: "Left only".into(),
            layout: ChannelLayout::Stereo,
            kind: ProcessorKind::ChannelMap(ChannelMap {
                output: ChannelLayout::Mono,
                routes: vec![ChannelRoute {
                    from: 0,
                    to: 0,
                    gain: 1.0,
                }],
            }),
            color: None,
        };
        assert_eq!(map.output_layout(), ChannelLayout::Mono);
        let gain = Processor {
            kind: ProcessorKind::Gain { gain: 0.5 },
            ..map
        };
        assert_eq!(gain.output_layout(), ChannelLayout::Stereo);
    }
}

//! On-disk format of the audio routing, version 15 (ADR-0021, ADR-0071,
//! ADR-0074, ADR-0110, ADR-0154, ADR-0155, ADR-0173, ADR-0182,
//! ADR-0226, ADR-0310, ADR-0323, ADR-0352, ADR-0449).
//!
//! The routing file holds the current document, the user's presets and
//! their effect presets:
//!
//! ```json
//! {
//!   "format": "openrecord.audio-routing",
//!   "version": 15,
//!   "document": {
//!     "next_id": 10,
//!     "inputs": [
//!       { "id": 7, "name": "Desktop Audio", "kind": { "type": "default_loopback" },
//!         "trim": 1.0, "monitor": "off", "sync_offset_ms": 0, "color": null,
//!         "strip": { "gain": 1.0, "muted": false, "solo": false, "pan": 0.0 } }
//!     ],
//!     "tracks": [
//!       { "id": 1, "name": "Track 1", "color": "#4f8cff", "layout": "stereo",
//!         "language": "und", "metadata": [],
//!         "strip": { "gain": 1.0, "muted": false, "solo": false, "pan": 0.0 } }
//!     ],
//!     "buses": [
//!       { "id": 8, "name": "Master", "kind": "master", "layout": "stereo",
//!         "color": "#8a8f98",
//!         "strip": { "gain": 1.0, "muted": false, "solo": false, "pan": 0.0 } }
//!     ],
//!     "processors": [],
//!     "connections": [
//!       { "id": 9, "from": { "input": 7 }, "to": { "bus": 8 }, "gain": 1.0,
//!         "muted": false, "tap": "post_fader", "map": null }
//!     ],
//!     "routes": {
//!       "recording": [ { "track": 1, "codec": "aac_lc", "bitrate_kbps": 160 } ],
//!       "default_playback": 1, "streaming": { "track": 1 }, "vod": null,
//!       "monitoring": { "bus": null, "device": null },
//!       "device_outputs": [],
//!       "destination_mixes": [ { "destination": 3, "follow": { "track": 1 } } ]
//!     },
//!     "editor": { "positions": [ { "node": { "input": 7 }, "x": 0.0, "y": 0.0 } ],
//!                 "groups": [], "viewport": { "x": 0.0, "y": 0.0, "zoom": 1.0 } },
//!     "effects": [ { "node": { "bus": 8 }, "chain": [ ... ] } ]
//!   },
//!   "presets": [ { "id": 1, "name": "Podcast", "document": { ... } } ],
//!   "effect_presets": [ { "id": 1, "name": "Voice", "chain": [ ... ] } ]
//! }
//! ```
//!
//! An exported preset is one file of its own:
//! `{"format": "openrecord.audio-routing-preset", "version": 15, "preset":
//! {"id": 1, "name": "Podcast", "document": {...}}}`.
//!
//! # Versions
//!
//! - **1**: the routing without effects.
//! - **2** adds `effects` to every document, the effect chains of its
//!   nodes ([`effects`] shows their form). Both formats moved to 2
//!   together, since a preset holds a document. A version 1 file or
//!   preset is still read, as a routing without effects.
//! - **3** adds `pan` to every strip, in `-1.0..=1.0`, and
//!   `effect_presets` to the routing file, named effect chains next to
//!   the document. A version 1 or 2 file or preset is still read, with
//!   every strip centred and no effect preset; writing always produces
//!   version 3. Both additions were made before version 3 reached `main`.
//! - **4** adds `trim` to every input, its linear gain trim in
//!   `0..=MAX_GAIN` (ADR-0110). A file or preset of an earlier version is
//!   still read, with every input at unity trim.
//! - **5** adds `monitor` to every input, how it is monitored: `"off"`,
//!   `"monitor_only"` or `"monitor_and_output"` (ADR-0154). A file or
//!   preset of an earlier version is still read, with every input off.
//! - **6** adds `sync_offset_ms` to every input, how much later than it
//!   was captured it is mixed, in `0..=1000` milliseconds (ADR-0155). A
//!   file or preset of an earlier version is still read, with every
//!   input at 0.
//! - **7** adds `looping` to every media file input: whether the file
//!   starts over at its end (ADR-0173). A file or preset of an earlier
//!   version is still read, with every media file looping, as the engine
//!   played them then.
//! - **8** adds `color` to every input and every processor: `"#rrggbb"`,
//!   or `null` for none chosen, drawn in the neutral colour of its kind
//!   (ADR-0182). A file or preset of an earlier version is still read,
//!   with no input or processor coloured.
//! - **9** adds the lossless codecs of a recorded track (ADR-0226):
//!   `"flac_s16"`, `"flac_s24"`, `"pcm_s16"`, `"pcm_s24"` and
//!   `"pcm_f32"` next to `"aac_lc"`. Earlier files only hold `"aac_lc"`
//!   and read as they are.
//! - **10** adds the processors `"sidechain"`, with the node it keys or
//!   `null` in `target`, and `"conditional"`, open while `condition`
//!   (`"recording"` or `"live"`) is `pass_when` (ADR-0200, ADR-0323).
//!   Earlier files have none and read as they are.
//! - **11** adds `"opus"` to the codecs of a recorded track (ADR-0310).
//!   Earlier files hold none and read as they are.
//! - **12** adds the input kind `"network"`, with its `address`
//!   (`"http://..."`); the bus kind `"output"`; and
//!   `device_outputs` to the routes, the device each such bus plays on:
//!   `{ "bus": 12, "device": { "endpoint_id": "...", ... } }`
//!   (ADR-0323). Earlier files have none and read as they are.
//! - **13** adds `also` to `monitoring`: the devices the monitoring bus
//!   plays on besides `device`, at the same time (ADR-0361). Earlier files
//!   have none and read as they are.
//! - **14** adds the tap `"pre_effects"`, before the effects of the node a
//!   connection or an entry of a destination mix reads, and lets two nodes
//!   be joined by one connection per tap (ADR-0352). Earlier files have
//!   neither and read as they are.
//! - **15** adds the effect `"plugin"`, made by the plugin it names
//!   (ADR-0449). Earlier files hold none and read as they are; writing
//!   always produces version 15.
//!
//! The types named `...V1` are unchanged since version 1, but for the
//! fields their comments date.
//!
//! Channel layouts are `"mono"`, `"stereo"`, `"5.1"` and `"7.1"`; colours
//! are `"#rrggbb"`; gains are linear. Inputs keep the endpoint identifier
//! and friendly name of their device even when that device is absent, so
//! a routing made on another machine, or with a device unplugged, loads
//! with that input offline instead of losing it.
//!
//! Unknown fields are ignored when reading and lost when writing: any
//! change that adds a field or a variant must raise `version`, so that an
//! older build refuses the file instead of silently dropping data. These
//! types are private so that the domain stays free of serde.

use openrecord_domain::audio_routing::limits::{is_valid_name, MAX_PRESETS};
use openrecord_domain::audio_routing::{
    validate, AudioCodecChoice, AudioRoutingState, Bus, BusId, BusKind, ChannelLayout, ChannelMap,
    ChannelRoute, Connection, ConnectionId, CustomMixEntry, DestinationMix, DeviceOutput,
    DeviceRef, EditorLayout, EffectPreset, GroupId, Input, InputId, InputKind, Language, MixRef,
    MonitorMode, Monitoring, NetworkSource, NodeGroup, NodeRef, Point, PresetId, Processor,
    ProcessorId, ProcessorKind, RecordingTrack, Rgb, Routes, RoutingCondition, RoutingDocument,
    RoutingPreset, Strip, TapPoint, Track, TrackEncoding, Viewport,
};
use openrecord_domain::ids::{AudioTrackId, DestinationId, SourceId};
use serde::{Deserialize, Serialize};

mod effects;

/// Value of the `format` field of the routing file.
pub(super) const FORMAT: &str = "openrecord.audio-routing";

/// Value of the `format` field of an exported preset.
pub(super) const PRESET_FORMAT: &str = "openrecord.audio-routing-preset";

/// Value of the `format` field of an exported effect preset.
pub(super) const EFFECT_PRESET_FORMAT: &str = "openrecord.effect-preset";

/// The version this build writes, for every format.
pub(super) const VERSION: u64 = 15;

/// The oldest version this build reads.
const FIRST_VERSION: u64 = 1;

/// The first version with effect chains.
const EFFECTS_VERSION: u64 = 2;

/// The first version with a pan on every strip.
const PAN_VERSION: u64 = 3;

/// The first version with effect presets.
const EFFECT_PRESETS_VERSION: u64 = 3;

/// The first version with a trim on every input.
const TRIM_VERSION: u64 = 4;

/// The first version with a monitoring mode on every input.
const MONITOR_VERSION: u64 = 5;

/// The first version with a sync offset on every input.
const SYNC_OFFSET_VERSION: u64 = 6;

/// The first version with a loop setting on every media file input.
const LOOP_VERSION: u64 = 7;

/// The first version with a colour on every input and processor.
const NODE_COLOR_VERSION: u64 = 8;

/// The first version with buses played on a device of their own.
const DEVICE_OUTPUTS_VERSION: u64 = 12;

/// The first version with several monitoring devices.
const MONITOR_DEVICES_VERSION: u64 = 13;

/// Why a file could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DecodeError {
    /// Not a routing file this build understands, or one whose routing
    /// is not valid.
    Corrupt,
    /// Written by a newer build, in this format version.
    Newer(u64),
}

/// Why a state could not be written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum EncodeError {
    /// The state holds something the format cannot represent (a variant
    /// added to the domain after it), or something that would not read
    /// back the same (a non-finite number, an invalid routing).
    Unrepresentable(String),
}

impl std::fmt::Display for EncodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unrepresentable(what) => write!(f, "cannot be stored: {what}"),
        }
    }
}

#[derive(Deserialize)]
struct Envelope {
    format: String,
    version: u64,
}

#[derive(Serialize, Deserialize)]
struct FileV1 {
    format: String,
    version: u64,
    document: DocumentV1,
    presets: Vec<PresetV1>,
    /// Since version 3; absent before.
    #[serde(default)]
    effect_presets: Vec<effects::EffectPresetV3>,
}

#[derive(Serialize, Deserialize)]
struct PresetFileV1 {
    format: String,
    version: u64,
    preset: PresetV1,
}

#[derive(Serialize, Deserialize)]
struct EffectPresetFileV3 {
    format: String,
    version: u64,
    preset: effects::EffectPresetV3,
}

#[derive(Serialize, Deserialize)]
struct PresetV1 {
    id: u64,
    name: String,
    document: DocumentV1,
}

#[derive(Serialize, Deserialize)]
struct DocumentV1 {
    next_id: u64,
    inputs: Vec<InputV1>,
    tracks: Vec<TrackV1>,
    buses: Vec<BusV1>,
    processors: Vec<ProcessorV1>,
    connections: Vec<ConnectionV1>,
    routes: RoutesV1,
    editor: EditorV1,
    /// Since version 2; absent from version 1.
    #[serde(default)]
    effects: Vec<effects::ChainEntryV2>,
}

#[derive(Serialize, Deserialize, Clone, Copy)]
struct StripV1 {
    gain: f32,
    muted: bool,
    solo: bool,
    /// Since version 3; absent before, which is centre.
    #[serde(default)]
    pan: f32,
}

#[derive(Serialize, Deserialize)]
struct DeviceV1 {
    endpoint_id: String,
    name_hint: Option<String>,
    stable_id: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum InputKindV1 {
    DefaultLoopback,
    Loopback {
        device: DeviceV1,
    },
    DefaultCapture,
    Capture {
        device: DeviceV1,
    },
    Application {
        executable: String,
    },
    SceneSource {
        source: u64,
    },
    MediaFile {
        path: String,
        /// Since version 7; absent before, which loops.
        #[serde(default = "loops")]
        looping: bool,
    },
    Plugin {
        plugin: String,
        source: String,
    },
    /// Since version 12.
    Network {
        address: String,
    },
}

#[derive(Serialize, Deserialize)]
struct InputV1 {
    id: u64,
    name: String,
    kind: InputKindV1,
    /// Since version 4; absent before, which is unity.
    #[serde(default = "unity_trim")]
    trim: f32,
    /// Since version 5; absent before, which is off.
    #[serde(default)]
    monitor: MonitorV5,
    /// Since version 6; absent before, which is 0.
    #[serde(default)]
    sync_offset_ms: u32,
    /// Since version 8: `"#rrggbb"`, or `null` for none chosen; absent
    /// before, which is none.
    #[serde(default)]
    color: Option<String>,
    strip: StripV1,
}

#[derive(Serialize, Deserialize, Clone, Copy, Default)]
#[serde(rename_all = "snake_case")]
enum MonitorV5 {
    #[default]
    Off,
    MonitorOnly,
    MonitorAndOutput,
}

impl From<MonitorMode> for MonitorV5 {
    fn from(mode: MonitorMode) -> Self {
        match mode {
            MonitorMode::Off => Self::Off,
            MonitorMode::MonitorOnly => Self::MonitorOnly,
            MonitorMode::MonitorAndOutput => Self::MonitorAndOutput,
        }
    }
}

impl From<MonitorV5> for MonitorMode {
    fn from(mode: MonitorV5) -> Self {
        match mode {
            MonitorV5::Off => Self::Off,
            MonitorV5::MonitorOnly => Self::MonitorOnly,
            MonitorV5::MonitorAndOutput => Self::MonitorAndOutput,
        }
    }
}

/// The trim of an input written before version 4.
fn unity_trim() -> f32 {
    Input::UNITY_TRIM
}

fn loops() -> bool {
    true
}

#[derive(Serialize, Deserialize, Clone, Copy)]
enum LayoutV1 {
    #[serde(rename = "mono")]
    Mono,
    #[serde(rename = "stereo")]
    Stereo,
    #[serde(rename = "5.1")]
    FivePointOne,
    #[serde(rename = "7.1")]
    SevenPointOne,
}

#[derive(Serialize, Deserialize)]
struct TrackV1 {
    id: u64,
    name: String,
    color: String,
    layout: LayoutV1,
    language: String,
    metadata: Vec<(String, String)>,
    strip: StripV1,
}

#[derive(Serialize, Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum BusKindV1 {
    Master,
    Submix,
    Group,
    Aux,
    Monitor,
    /// Since version 12.
    Output,
}

#[derive(Serialize, Deserialize)]
struct BusV1 {
    id: u64,
    name: String,
    kind: BusKindV1,
    layout: LayoutV1,
    color: String,
    strip: StripV1,
}

#[derive(Serialize, Deserialize, Clone, Copy)]
struct RouteV1 {
    from: u8,
    to: u8,
    gain: f32,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ProcessorKindV1 {
    Gain {
        gain: f32,
    },
    Balance {
        balance: f32,
    },
    ChannelMap {
        output: LayoutV1,
        routes: Vec<RouteV1>,
    },
    /// Since version 10.
    Sidechain {
        target: Option<NodeV1>,
    },
    /// Since version 10.
    Conditional {
        condition: ConditionV10,
        pass_when: bool,
    },
}

#[derive(Serialize, Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum ConditionV10 {
    Recording,
    Live,
}

#[derive(Serialize, Deserialize)]
struct ProcessorV1 {
    id: u64,
    name: String,
    layout: LayoutV1,
    kind: ProcessorKindV1,
    /// Since version 8, as on an input.
    #[serde(default)]
    color: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum NodeV1 {
    Input(u64),
    Bus(u64),
    Track(u64),
    Processor(u64),
}

#[derive(Serialize, Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum TapV1 {
    /// Since version 14.
    PreEffects,
    PreFader,
    PostFader,
}

#[derive(Serialize, Deserialize)]
struct ConnectionV1 {
    id: u64,
    from: NodeV1,
    to: NodeV1,
    gain: f32,
    muted: bool,
    tap: TapV1,
    map: Option<Vec<RouteV1>>,
}

#[derive(Serialize, Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum MixV1 {
    Bus(u64),
    Track(u64),
}

#[derive(Serialize, Deserialize)]
struct RecordingV1 {
    track: u64,
    codec: String,
    bitrate_kbps: u32,
}

#[derive(Serialize, Deserialize)]
struct MonitoringV1 {
    bus: Option<u64>,
    device: Option<DeviceV1>,
    /// Since version 13; absent before, which is none.
    #[serde(default)]
    also: Vec<DeviceV1>,
}

#[derive(Serialize, Deserialize)]
struct DeviceOutputV12 {
    bus: u64,
    device: DeviceV1,
}

#[derive(Serialize, Deserialize)]
struct CustomEntryV1 {
    input: u64,
    gain: f32,
    muted: bool,
    tap: TapV1,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum DestinationMixV1 {
    Follow(MixV1),
    Custom(Vec<CustomEntryV1>),
}

#[derive(Serialize, Deserialize)]
struct DestinationEntryV1 {
    destination: u64,
    #[serde(flatten)]
    mix: DestinationMixV1,
}

#[derive(Serialize, Deserialize)]
struct RoutesV1 {
    recording: Vec<RecordingV1>,
    default_playback: Option<u64>,
    streaming: Option<MixV1>,
    vod: Option<u64>,
    monitoring: MonitoringV1,
    /// Since version 12; absent before, which is none.
    #[serde(default)]
    device_outputs: Vec<DeviceOutputV12>,
    destination_mixes: Vec<DestinationEntryV1>,
}

#[derive(Serialize, Deserialize)]
struct PositionV1 {
    node: NodeV1,
    x: f32,
    y: f32,
}

#[derive(Serialize, Deserialize)]
struct GroupV1 {
    id: u64,
    name: String,
    nodes: Vec<NodeV1>,
    collapsed: bool,
    color: String,
}

#[derive(Serialize, Deserialize)]
struct ViewportV1 {
    x: f32,
    y: f32,
    zoom: f32,
}

#[derive(Serialize, Deserialize)]
struct EditorV1 {
    positions: Vec<PositionV1>,
    groups: Vec<GroupV1>,
    viewport: ViewportV1,
}

/// Read the version envelope of `bytes` in `format`: its version.
fn check_envelope(bytes: &[u8], format: &str) -> Result<u64, DecodeError> {
    let envelope: Envelope = serde_json::from_slice(bytes).map_err(|_| DecodeError::Corrupt)?;
    if envelope.format != format {
        return Err(DecodeError::Corrupt);
    }
    match envelope.version {
        version @ FIRST_VERSION..=VERSION => Ok(version),
        newer if newer > VERSION => Err(DecodeError::Newer(newer)),
        _ => Err(DecodeError::Corrupt),
    }
}

/// A document of a file in `version`: before version 2 there are no
/// effects, before version 3 every strip is centred, before version 4
/// every input is at unity trim, before version 5 every input's
/// monitoring is off, before version 6 every input's sync offset is 0,
/// before version 7 every media file loops, before version 8 no input or
/// processor has a colour, before version 12 no bus plays on a device of
/// its own and before version 13 the monitoring bus plays on one device,
/// whatever the file holds.
fn document_of(mut document: DocumentV1, version: u64) -> Option<RoutingDocument> {
    if version < EFFECTS_VERSION {
        document.effects.clear();
    }
    if version < DEVICE_OUTPUTS_VERSION {
        document.routes.device_outputs.clear();
    }
    if version < MONITOR_DEVICES_VERSION {
        document.routes.monitoring.also.clear();
    }
    if version < NODE_COLOR_VERSION {
        for input in &mut document.inputs {
            input.color = None;
        }
        for processor in &mut document.processors {
            processor.color = None;
        }
    }
    if version < LOOP_VERSION {
        for input in &mut document.inputs {
            if let InputKindV1::MediaFile { looping, .. } = &mut input.kind {
                *looping = true;
            }
        }
    }
    if version < SYNC_OFFSET_VERSION {
        for input in &mut document.inputs {
            input.sync_offset_ms = 0;
        }
    }
    if version < MONITOR_VERSION {
        for input in &mut document.inputs {
            input.monitor = MonitorV5::Off;
        }
    }
    if version < TRIM_VERSION {
        for input in &mut document.inputs {
            input.trim = Input::UNITY_TRIM;
        }
    }
    if version < PAN_VERSION {
        let strips = document
            .inputs
            .iter_mut()
            .map(|input| &mut input.strip)
            .chain(document.tracks.iter_mut().map(|track| &mut track.strip))
            .chain(document.buses.iter_mut().map(|bus| &mut bus.strip));
        for strip in strips {
            strip.pan = 0.0;
        }
    }
    document_from(document)
}

/// Parse a routing file. The document must validate and every preset and
/// effect preset must be well formed, or the file is corrupt.
pub(super) fn decode(bytes: &[u8]) -> Result<AudioRoutingState, DecodeError> {
    let version = check_envelope(bytes, FORMAT)?;
    let file: FileV1 = serde_json::from_slice(bytes).map_err(|_| DecodeError::Corrupt)?;
    let effect_presets = if version < EFFECT_PRESETS_VERSION {
        Vec::new()
    } else {
        effects::effect_presets_from(file.effect_presets).ok_or(DecodeError::Corrupt)?
    };
    let document = document_of(file.document, version).ok_or(DecodeError::Corrupt)?;
    if validate(&document).is_err() || file.presets.len() > MAX_PRESETS {
        return Err(DecodeError::Corrupt);
    }
    let mut presets: Vec<RoutingPreset> = Vec::with_capacity(file.presets.len());
    for preset in file.presets {
        let preset = preset_from(preset, version).ok_or(DecodeError::Corrupt)?;
        if preset.id.get() == 0
            || presets.iter().any(|p| p.id == preset.id)
            || !is_valid_name(&preset.name)
            || !preset.document.routes.destination_mixes.is_empty()
            || validate(&preset.document).is_err()
        {
            return Err(DecodeError::Corrupt);
        }
        presets.push(preset);
    }
    Ok(AudioRoutingState {
        document,
        presets,
        effect_presets,
    })
}

/// Serialise a routing state: pretty-printed, with a final newline. The
/// bytes are read back before they are returned, so a state that would
/// not load the same is refused instead of written.
pub(super) fn encode(state: &AudioRoutingState) -> Result<Vec<u8>, EncodeError> {
    let file = FileV1 {
        format: FORMAT.to_owned(),
        version: VERSION,
        document: document_to(&state.document)?,
        presets: state
            .presets
            .iter()
            .map(preset_to)
            .collect::<Result<_, _>>()?,
        effect_presets: effects::effect_presets_to(&state.effect_presets),
    };
    let mut bytes = serde_json::to_vec_pretty(&file)
        .map_err(|error| EncodeError::Unrepresentable(error.to_string()))?;
    bytes.push(b'\n');
    match decode(&bytes) {
        Ok(back) if back == *state => Ok(bytes),
        _ => Err(EncodeError::Unrepresentable(
            "the routing would not read back the same (invalid routing or a number that is not finite)"
                .into(),
        )),
    }
}

/// Parse an exported preset. Its document is not validated here: the
/// caller decides what to do with an invalid one.
pub(super) fn decode_preset(bytes: &[u8]) -> Result<RoutingPreset, DecodeError> {
    let version = check_envelope(bytes, PRESET_FORMAT)?;
    let file: PresetFileV1 = serde_json::from_slice(bytes).map_err(|_| DecodeError::Corrupt)?;
    preset_from(file.preset, version).ok_or(DecodeError::Corrupt)
}

/// Serialise one preset for export.
pub(super) fn encode_preset(preset: &RoutingPreset) -> Result<Vec<u8>, EncodeError> {
    let file = PresetFileV1 {
        format: PRESET_FORMAT.to_owned(),
        version: VERSION,
        preset: preset_to(preset)?,
    };
    let mut bytes = serde_json::to_vec_pretty(&file)
        .map_err(|error| EncodeError::Unrepresentable(error.to_string()))?;
    bytes.push(b'\n');
    match decode_preset(&bytes) {
        Ok(back) if back == *preset => Ok(bytes),
        _ => Err(EncodeError::Unrepresentable(
            "the preset would not read back the same (a number that is not finite)".into(),
        )),
    }
}

/// Parse an exported effect preset, checked as a stored one is: a
/// well-formed chain under a valid name. The format starts at version 3,
/// the first with effect presets.
pub(super) fn decode_effect_preset(bytes: &[u8]) -> Result<EffectPreset, DecodeError> {
    let version = check_envelope(bytes, EFFECT_PRESET_FORMAT)?;
    if version < EFFECT_PRESETS_VERSION {
        return Err(DecodeError::Corrupt);
    }
    let file: EffectPresetFileV3 =
        serde_json::from_slice(bytes).map_err(|_| DecodeError::Corrupt)?;
    effects::effect_presets_from(vec![file.preset])
        .and_then(|mut presets| presets.pop())
        .ok_or(DecodeError::Corrupt)
}

/// Serialise one effect preset for export.
pub(super) fn encode_effect_preset(preset: &EffectPreset) -> Result<Vec<u8>, EncodeError> {
    let file = EffectPresetFileV3 {
        format: EFFECT_PRESET_FORMAT.to_owned(),
        version: VERSION,
        preset: effects::effect_presets_to(std::slice::from_ref(preset))
            .pop()
            .ok_or_else(|| EncodeError::Unrepresentable("no preset".into()))?,
    };
    let mut bytes = serde_json::to_vec_pretty(&file)
        .map_err(|error| EncodeError::Unrepresentable(error.to_string()))?;
    bytes.push(b'\n');
    match decode_effect_preset(&bytes) {
        Ok(back) if back == *preset => Ok(bytes),
        _ => Err(EncodeError::Unrepresentable(
            "the effect preset would not read back the same".into(),
        )),
    }
}

fn preset_to(preset: &RoutingPreset) -> Result<PresetV1, EncodeError> {
    Ok(PresetV1 {
        id: preset.id.get(),
        name: preset.name.clone(),
        document: document_to(&preset.document)?,
    })
}

fn preset_from(preset: PresetV1, version: u64) -> Option<RoutingPreset> {
    Some(RoutingPreset {
        id: PresetId::from_raw(preset.id),
        name: preset.name,
        document: document_of(preset.document, version)?,
    })
}

// ---- domain to file ------------------------------------------------------

fn unrepresentable(what: &str) -> EncodeError {
    EncodeError::Unrepresentable(what.to_owned())
}

// One field per line of the file: long, but flat.
#[allow(clippy::too_many_lines)]
fn document_to(document: &RoutingDocument) -> Result<DocumentV1, EncodeError> {
    Ok(DocumentV1 {
        next_id: document.next_id(),
        inputs: document
            .inputs
            .iter()
            .map(|input| {
                Ok(InputV1 {
                    id: input.id.get(),
                    name: input.name.clone(),
                    kind: input_kind_to(&input.kind)?,
                    trim: input.trim,
                    monitor: input.monitor.into(),
                    sync_offset_ms: input.sync_offset_ms,
                    color: input.color.map(color_to),
                    strip: strip_to(input.strip),
                })
            })
            .collect::<Result<_, EncodeError>>()?,
        tracks: document
            .tracks
            .iter()
            .map(|track| TrackV1 {
                id: track.id.get(),
                name: track.name.clone(),
                color: color_to(track.color),
                layout: layout_to(track.layout),
                language: track.language.as_str().to_owned(),
                metadata: track.metadata.clone(),
                strip: strip_to(track.strip),
            })
            .collect(),
        buses: document
            .buses
            .iter()
            .map(|bus| BusV1 {
                id: bus.id.get(),
                name: bus.name.clone(),
                kind: bus_kind_to(bus.kind),
                layout: layout_to(bus.layout),
                color: color_to(bus.color),
                strip: strip_to(bus.strip),
            })
            .collect(),
        processors: document
            .processors
            .iter()
            .map(|processor| ProcessorV1 {
                id: processor.id.get(),
                name: processor.name.clone(),
                layout: layout_to(processor.layout),
                kind: match &processor.kind {
                    ProcessorKind::Gain { gain } => ProcessorKindV1::Gain { gain: *gain },
                    ProcessorKind::Balance { balance } => {
                        ProcessorKindV1::Balance { balance: *balance }
                    }
                    ProcessorKind::ChannelMap(map) => ProcessorKindV1::ChannelMap {
                        output: layout_to(map.output),
                        routes: map.routes.iter().map(|r| route_to(*r)).collect(),
                    },
                    ProcessorKind::Sidechain { target } => ProcessorKindV1::Sidechain {
                        target: target.map(node_to),
                    },
                    ProcessorKind::Conditional {
                        condition,
                        pass_when,
                    } => ProcessorKindV1::Conditional {
                        condition: match condition {
                            RoutingCondition::Recording => ConditionV10::Recording,
                            RoutingCondition::Live => ConditionV10::Live,
                        },
                        pass_when: *pass_when,
                    },
                },
                color: processor.color.map(color_to),
            })
            .collect(),
        connections: document
            .connections
            .iter()
            .map(|c| ConnectionV1 {
                id: c.id.get(),
                from: node_to(c.from),
                to: node_to(c.to),
                gain: c.gain,
                muted: c.muted,
                tap: tap_to(c.tap),
                map: c
                    .map
                    .as_ref()
                    .map(|routes| routes.iter().map(|r| route_to(*r)).collect()),
            })
            .collect(),
        routes: routes_to(&document.routes)?,
        editor: EditorV1 {
            positions: document
                .editor
                .positions
                .iter()
                .map(|(node, point)| PositionV1 {
                    node: node_to(*node),
                    x: point.x,
                    y: point.y,
                })
                .collect(),
            groups: document
                .editor
                .groups
                .iter()
                .map(|group| GroupV1 {
                    id: group.id.get(),
                    name: group.name.clone(),
                    nodes: group.nodes.iter().map(|n| node_to(*n)).collect(),
                    collapsed: group.collapsed,
                    color: color_to(group.color),
                })
                .collect(),
            viewport: ViewportV1 {
                x: document.editor.viewport.center.x,
                y: document.editor.viewport.center.y,
                zoom: document.editor.viewport.zoom,
            },
        },
        effects: effects::effects_to(&document.effects),
    })
}

fn strip_to(strip: Strip) -> StripV1 {
    StripV1 {
        gain: strip.gain,
        muted: strip.muted,
        solo: strip.solo,
        pan: strip.pan,
    }
}

fn device_to(device: &DeviceRef) -> DeviceV1 {
    DeviceV1 {
        endpoint_id: device.endpoint_id.clone(),
        name_hint: device.name_hint.clone(),
        stable_id: device.stable_id.clone(),
    }
}

fn input_kind_to(kind: &InputKind) -> Result<InputKindV1, EncodeError> {
    Ok(match kind {
        InputKind::DefaultLoopback => InputKindV1::DefaultLoopback,
        InputKind::Loopback(device) => InputKindV1::Loopback {
            device: device_to(device),
        },
        InputKind::DefaultCapture => InputKindV1::DefaultCapture,
        InputKind::Capture(device) => InputKindV1::Capture {
            device: device_to(device),
        },
        InputKind::Application { executable } => InputKindV1::Application {
            executable: executable.clone(),
        },
        InputKind::SceneSource(source) => InputKindV1::SceneSource {
            source: source.get(),
        },
        InputKind::MediaFile { path, looping } => InputKindV1::MediaFile {
            path: path.clone(),
            looping: *looping,
        },
        InputKind::Plugin { plugin, source } => InputKindV1::Plugin {
            plugin: plugin.clone(),
            source: source.clone(),
        },
        InputKind::Network(source) => InputKindV1::Network {
            address: source.address().to_owned(),
        },
        _ => {
            return Err(unrepresentable(
                "an input kind added after format version 1",
            ))
        }
    })
}

fn layout_to(layout: ChannelLayout) -> LayoutV1 {
    match layout {
        ChannelLayout::Mono => LayoutV1::Mono,
        ChannelLayout::Stereo => LayoutV1::Stereo,
        ChannelLayout::FivePointOne => LayoutV1::FivePointOne,
        ChannelLayout::SevenPointOne => LayoutV1::SevenPointOne,
    }
}

fn color_to(color: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", color.r, color.g, color.b)
}

fn bus_kind_to(kind: BusKind) -> BusKindV1 {
    match kind {
        BusKind::Master => BusKindV1::Master,
        BusKind::Submix => BusKindV1::Submix,
        BusKind::Group => BusKindV1::Group,
        BusKind::Aux => BusKindV1::Aux,
        BusKind::Monitor => BusKindV1::Monitor,
        BusKind::Output => BusKindV1::Output,
    }
}

fn route_to(route: ChannelRoute) -> RouteV1 {
    RouteV1 {
        from: route.from,
        to: route.to,
        gain: route.gain,
    }
}

fn node_to(node: NodeRef) -> NodeV1 {
    match node {
        NodeRef::Input(id) => NodeV1::Input(id.get()),
        NodeRef::Bus(id) => NodeV1::Bus(id.get()),
        NodeRef::Track(id) => NodeV1::Track(id.get()),
        NodeRef::Processor(id) => NodeV1::Processor(id.get()),
    }
}

fn tap_to(tap: TapPoint) -> TapV1 {
    match tap {
        TapPoint::PreEffects => TapV1::PreEffects,
        TapPoint::PreFader => TapV1::PreFader,
        TapPoint::PostFader => TapV1::PostFader,
    }
}

fn mix_to(mix: MixRef) -> MixV1 {
    match mix {
        MixRef::Bus(id) => MixV1::Bus(id.get()),
        MixRef::Track(id) => MixV1::Track(id.get()),
    }
}

/// Every codec of a recorded track and its name in the file: AAC-LC
/// since version 1, the lossless codecs since version 9, Opus since
/// version 11.
const CODEC_NAMES: [(AudioCodecChoice, &str); 7] = [
    (AudioCodecChoice::AacLc, "aac_lc"),
    (AudioCodecChoice::Flac16, "flac_s16"),
    (AudioCodecChoice::Flac24, "flac_s24"),
    (AudioCodecChoice::Pcm16, "pcm_s16"),
    (AudioCodecChoice::Pcm24, "pcm_s24"),
    (AudioCodecChoice::PcmF32, "pcm_f32"),
    (AudioCodecChoice::Opus, "opus"),
];

fn codec_name(codec: AudioCodecChoice) -> Option<&'static str> {
    CODEC_NAMES
        .iter()
        .find(|(known, _)| *known == codec)
        .map(|(_, name)| *name)
}

fn codec_from_name(name: &str) -> Option<AudioCodecChoice> {
    CODEC_NAMES
        .iter()
        .find(|(_, known)| *known == name)
        .map(|(codec, _)| *codec)
}

fn routes_to(routes: &Routes) -> Result<RoutesV1, EncodeError> {
    Ok(RoutesV1 {
        recording: routes
            .recording
            .iter()
            .map(|r| {
                let codec = codec_name(r.encoding.codec)
                    .ok_or_else(|| unrepresentable("a codec added after format version 11"))?;
                Ok(RecordingV1 {
                    track: r.track.get(),
                    codec: codec.to_owned(),
                    bitrate_kbps: r.encoding.bitrate_kbps,
                })
            })
            .collect::<Result<_, _>>()?,
        default_playback: routes.default_playback.map(AudioTrackId::get),
        streaming: routes.streaming.map(mix_to),
        vod: routes.vod.map(AudioTrackId::get),
        monitoring: MonitoringV1 {
            bus: routes.monitoring.bus.map(BusId::get),
            device: routes.monitoring.device.as_ref().map(device_to),
            also: routes.monitoring.also.iter().map(device_to).collect(),
        },
        device_outputs: routes
            .device_outputs
            .iter()
            .map(|output| DeviceOutputV12 {
                bus: output.bus.get(),
                device: device_to(&output.device),
            })
            .collect(),
        destination_mixes: routes
            .destination_mixes
            .iter()
            .map(|(destination, mix)| DestinationEntryV1 {
                destination: destination.get(),
                mix: match mix {
                    DestinationMix::Follow(mix) => DestinationMixV1::Follow(mix_to(*mix)),
                    DestinationMix::Custom(entries) => DestinationMixV1::Custom(
                        entries
                            .iter()
                            .map(|e| CustomEntryV1 {
                                input: e.input.get(),
                                gain: e.gain,
                                muted: e.muted,
                                tap: tap_to(e.tap),
                            })
                            .collect(),
                    ),
                },
            })
            .collect(),
    })
}

// ---- file to domain ------------------------------------------------------

#[allow(clippy::too_many_lines)]
fn document_from(file: DocumentV1) -> Option<RoutingDocument> {
    let mut document = RoutingDocument::empty().with_next_id(file.next_id);
    document.inputs = file
        .inputs
        .into_iter()
        .map(|input| {
            Some(Input {
                id: InputId::from_raw(input.id),
                name: input.name,
                kind: input_kind_from(input.kind)?,
                trim: input.trim,
                strip: strip_from(input.strip),
                monitor: input.monitor.into(),
                sync_offset_ms: input.sync_offset_ms,
                color: optional_color_from(input.color.as_deref())?,
            })
        })
        .collect::<Option<_>>()?;
    document.tracks = file
        .tracks
        .into_iter()
        .map(|track| {
            Some(Track {
                id: AudioTrackId::from_raw(track.id),
                name: track.name,
                color: color_from(&track.color)?,
                layout: layout_from(track.layout),
                language: Language::parse(&track.language)?,
                metadata: track.metadata,
                strip: strip_from(track.strip),
            })
        })
        .collect::<Option<_>>()?;
    document.buses = file
        .buses
        .into_iter()
        .map(|bus| {
            Some(Bus {
                id: BusId::from_raw(bus.id),
                name: bus.name,
                kind: bus_kind_from(bus.kind),
                layout: layout_from(bus.layout),
                color: color_from(&bus.color)?,
                strip: strip_from(bus.strip),
            })
        })
        .collect::<Option<_>>()?;
    document.processors = file
        .processors
        .into_iter()
        .map(|processor| {
            Some(Processor {
                id: ProcessorId::from_raw(processor.id),
                name: processor.name,
                layout: layout_from(processor.layout),
                kind: match processor.kind {
                    ProcessorKindV1::Gain { gain } => ProcessorKind::Gain { gain },
                    ProcessorKindV1::Balance { balance } => ProcessorKind::Balance { balance },
                    ProcessorKindV1::ChannelMap { output, routes } => {
                        ProcessorKind::ChannelMap(ChannelMap {
                            output: layout_from(output),
                            routes: routes.into_iter().map(route_from).collect(),
                        })
                    }
                    ProcessorKindV1::Sidechain { target } => ProcessorKind::Sidechain {
                        target: target.map(node_from),
                    },
                    ProcessorKindV1::Conditional {
                        condition,
                        pass_when,
                    } => ProcessorKind::Conditional {
                        condition: match condition {
                            ConditionV10::Recording => RoutingCondition::Recording,
                            ConditionV10::Live => RoutingCondition::Live,
                        },
                        pass_when,
                    },
                },
                color: optional_color_from(processor.color.as_deref())?,
            })
        })
        .collect::<Option<_>>()?;
    document.connections = file
        .connections
        .into_iter()
        .map(|c| Connection {
            id: ConnectionId::from_raw(c.id),
            from: node_from(c.from),
            to: node_from(c.to),
            gain: c.gain,
            muted: c.muted,
            tap: tap_from(c.tap),
            map: c
                .map
                .map(|routes| routes.into_iter().map(route_from).collect()),
        })
        .collect();
    document.routes = routes_from(file.routes)?;
    document.editor = EditorLayout {
        positions: file
            .editor
            .positions
            .into_iter()
            .map(|p| (node_from(p.node), Point { x: p.x, y: p.y }))
            .collect(),
        groups: file
            .editor
            .groups
            .into_iter()
            .map(|group| {
                Some(NodeGroup {
                    id: GroupId::from_raw(group.id),
                    name: group.name,
                    nodes: group.nodes.into_iter().map(node_from).collect(),
                    collapsed: group.collapsed,
                    color: color_from(&group.color)?,
                })
            })
            .collect::<Option<_>>()?,
        viewport: Viewport {
            center: Point {
                x: file.editor.viewport.x,
                y: file.editor.viewport.y,
            },
            zoom: file.editor.viewport.zoom,
        },
    };
    document.effects = effects::effects_from(file.effects)?;
    Some(document)
}

fn strip_from(strip: StripV1) -> Strip {
    Strip {
        gain: strip.gain,
        muted: strip.muted,
        solo: strip.solo,
        pan: strip.pan,
    }
}

fn device_from(device: DeviceV1) -> DeviceRef {
    DeviceRef {
        endpoint_id: device.endpoint_id,
        name_hint: device.name_hint,
        stable_id: device.stable_id,
    }
}

fn input_kind_from(kind: InputKindV1) -> Option<InputKind> {
    Some(match kind {
        InputKindV1::DefaultLoopback => InputKind::DefaultLoopback,
        InputKindV1::Loopback { device } => InputKind::Loopback(device_from(device)),
        InputKindV1::DefaultCapture => InputKind::DefaultCapture,
        InputKindV1::Capture { device } => InputKind::Capture(device_from(device)),
        InputKindV1::Application { executable } => InputKind::Application { executable },
        InputKindV1::SceneSource { source } => InputKind::SceneSource(SourceId::from_raw(source)),
        InputKindV1::MediaFile { path, looping } => InputKind::MediaFile { path, looping },
        InputKindV1::Plugin { plugin, source } => InputKind::Plugin { plugin, source },
        InputKindV1::Network { address } => {
            InputKind::Network(NetworkSource::parse(&address).ok()?)
        }
    })
}

fn layout_from(layout: LayoutV1) -> ChannelLayout {
    match layout {
        LayoutV1::Mono => ChannelLayout::Mono,
        LayoutV1::Stereo => ChannelLayout::Stereo,
        LayoutV1::FivePointOne => ChannelLayout::FivePointOne,
        LayoutV1::SevenPointOne => ChannelLayout::SevenPointOne,
    }
}

/// A colour that may be absent: `Some(None)` for none, `None` for one
/// that is malformed.
#[allow(clippy::option_option)]
fn optional_color_from(color: Option<&str>) -> Option<Option<Rgb>> {
    match color {
        None => Some(None),
        Some(color) => color_from(color).map(Some),
    }
}

fn color_from(color: &str) -> Option<Rgb> {
    let hex = color.strip_prefix('#')?;
    if hex.len() != 6 || !hex.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')) {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some(Rgb::new(byte(0)?, byte(2)?, byte(4)?))
}

fn bus_kind_from(kind: BusKindV1) -> BusKind {
    match kind {
        BusKindV1::Master => BusKind::Master,
        BusKindV1::Submix => BusKind::Submix,
        BusKindV1::Group => BusKind::Group,
        BusKindV1::Aux => BusKind::Aux,
        BusKindV1::Monitor => BusKind::Monitor,
        BusKindV1::Output => BusKind::Output,
    }
}

fn route_from(route: RouteV1) -> ChannelRoute {
    ChannelRoute {
        from: route.from,
        to: route.to,
        gain: route.gain,
    }
}

fn node_from(node: NodeV1) -> NodeRef {
    match node {
        NodeV1::Input(id) => NodeRef::Input(InputId::from_raw(id)),
        NodeV1::Bus(id) => NodeRef::Bus(BusId::from_raw(id)),
        NodeV1::Track(id) => NodeRef::Track(AudioTrackId::from_raw(id)),
        NodeV1::Processor(id) => NodeRef::Processor(ProcessorId::from_raw(id)),
    }
}

fn tap_from(tap: TapV1) -> TapPoint {
    match tap {
        TapV1::PreEffects => TapPoint::PreEffects,
        TapV1::PreFader => TapPoint::PreFader,
        TapV1::PostFader => TapPoint::PostFader,
    }
}

fn mix_from(mix: MixV1) -> MixRef {
    match mix {
        MixV1::Bus(id) => MixRef::Bus(BusId::from_raw(id)),
        MixV1::Track(id) => MixRef::Track(AudioTrackId::from_raw(id)),
    }
}

fn routes_from(routes: RoutesV1) -> Option<Routes> {
    Some(Routes {
        recording: routes
            .recording
            .into_iter()
            .map(|r| {
                let codec = codec_from_name(&r.codec)?;
                Some(RecordingTrack {
                    track: AudioTrackId::from_raw(r.track),
                    encoding: TrackEncoding {
                        codec,
                        bitrate_kbps: r.bitrate_kbps,
                    },
                })
            })
            .collect::<Option<_>>()?,
        default_playback: routes.default_playback.map(AudioTrackId::from_raw),
        streaming: routes.streaming.map(mix_from),
        vod: routes.vod.map(AudioTrackId::from_raw),
        monitoring: Monitoring {
            bus: routes.monitoring.bus.map(BusId::from_raw),
            device: routes.monitoring.device.map(device_from),
            also: routes
                .monitoring
                .also
                .into_iter()
                .map(device_from)
                .collect(),
        },
        device_outputs: routes
            .device_outputs
            .into_iter()
            .map(|output| DeviceOutput {
                bus: BusId::from_raw(output.bus),
                device: device_from(output.device),
            })
            .collect(),
        destination_mixes: routes
            .destination_mixes
            .into_iter()
            .map(|entry| {
                let mix = match entry.mix {
                    DestinationMixV1::Follow(mix) => DestinationMix::Follow(mix_from(mix)),
                    DestinationMixV1::Custom(entries) => DestinationMix::Custom(
                        entries
                            .into_iter()
                            .map(|e| CustomMixEntry {
                                input: InputId::from_raw(e.input),
                                gain: e.gain,
                                muted: e.muted,
                                tap: tap_from(e.tap),
                            })
                            .collect(),
                    ),
                };
                (DestinationId::from_raw(entry.destination), mix)
            })
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use openrecord_domain::audio_routing::limits::MAX_EFFECT_PRESETS;
    use openrecord_domain::audio_routing::node_editor::duplicate_links_command;
    use openrecord_domain::audio_routing::{
        default_document, CompressorSettings, DelaySettings, DenoiseSettings, Detector, Effect,
        EffectChain, EffectPreset, EffectPresetId, EffectSlot, EqBand, EqSettings, FilterKind,
        GateMode, GateSettings, LimiterSettings, ReverbSettings,
    };

    use super::*;

    /// A document using every kind of item and route.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn rich_document() -> RoutingDocument {
        let mut document = default_document();
        let master = document.master().unwrap().id;
        let first = document.tracks[0].id;
        for command in [
            document.add_input_command(
                "Unplugged headset",
                InputKind::Capture(DeviceRef {
                    endpoint_id: "{0.0.1.00000000}.{absent}".into(),
                    name_hint: Some("Headset Microphone".into()),
                    stable_id: None,
                }),
            ),
            document.add_input_command(
                "Game",
                InputKind::Application {
                    executable: "game.exe".into(),
                },
            ),
            document.add_input_command("Scene", InputKind::SceneSource(SourceId::from_raw(4))),
            document.add_input_command(
                "Music",
                InputKind::MediaFile {
                    path: "C:/music/loop.flac".into(),
                    looping: true,
                },
            ),
            document.add_input_command(
                "Plugin",
                InputKind::Plugin {
                    plugin: "vendor.plugin".into(),
                    source: "out 1".into(),
                },
            ),
            document.add_bus_command("Monitor", BusKind::Monitor, ChannelLayout::Stereo),
            document.add_bus_command("Surround", BusKind::Submix, ChannelLayout::FivePointOne),
            document.add_processor_command(
                "Left only",
                ChannelLayout::Stereo,
                ProcessorKind::ChannelMap(ChannelMap {
                    output: ChannelLayout::Mono,
                    routes: vec![ChannelRoute {
                        from: 0,
                        to: 0,
                        gain: 0.8,
                    }],
                }),
            ),
            document.add_processor_command(
                "Pan",
                ChannelLayout::Stereo,
                ProcessorKind::Balance { balance: -0.25 },
            ),
        ] {
            command.apply(&mut document).unwrap();
        }
        let mic = document.inputs[1].id;
        let monitor = document.buses[1].id;
        let surround = document.buses[2].id;
        let mut send = document.connect_command(
            NodeRef::Input(mic),
            NodeRef::Bus(surround),
            TapPoint::PreFader,
        );
        if let openrecord_domain::audio_routing::RoutingCommand::Connect { connection, .. } =
            &mut send
        {
            connection.gain = 0.5;
            connection.muted = true;
            connection.map = Some(vec![ChannelRoute {
                from: 1,
                to: 2,
                gain: 0.25,
            }]);
        }
        send.apply(&mut document).unwrap();
        document
            .connect_command(
                NodeRef::Bus(master),
                NodeRef::Bus(monitor),
                TapPoint::PostFader,
            )
            .apply(&mut document)
            .unwrap();
        document.tracks[2].layout = ChannelLayout::SevenPointOne;
        document.tracks[1].language = Language::parse("fra").unwrap();
        document.tracks[1].metadata = vec![("title".into(), "Voix \"FR\" é".into())];
        document.tracks[0].strip = Strip {
            gain: 0.708,
            muted: true,
            solo: true,
            pan: -0.25,
        };
        document.inputs[0].strip.pan = 0.6;
        document.inputs[1].trim = 1.995_262;
        document.inputs[1].monitor = MonitorMode::MonitorOnly;
        document.inputs[0].monitor = MonitorMode::MonitorAndOutput;
        document.inputs[1].sync_offset_ms = 120;
        document.inputs[1].color = Some(Rgb::new(0xe0, 0x4f, 0x5f));
        document.routes.monitoring = Monitoring {
            bus: Some(monitor),
            device: Some(DeviceRef {
                endpoint_id: "{0.0.0.00000000}.{phones}".into(),
                name_hint: None,
                stable_id: Some("usb:1234".into()),
            }),
            also: Vec::new(),
        };
        document.routes.streaming = Some(MixRef::Bus(master));
        document.routes.vod = Some(document.tracks[1].id);
        document.routes.recording[0].encoding.bitrate_kbps = 192;
        document.routes.destination_mixes = vec![
            (
                DestinationId::from_raw(3),
                DestinationMix::Follow(MixRef::Track(first)),
            ),
            (
                DestinationId::from_raw(4),
                DestinationMix::Custom(vec![CustomMixEntry {
                    input: mic,
                    gain: 0.3,
                    muted: false,
                    tap: TapPoint::PreFader,
                }]),
            ),
        ];
        document.editor.viewport = Viewport {
            center: Point { x: -12.5, y: 40.0 },
            zoom: 1.5,
        };
        let group = GroupId::from_raw(document.allocate_id());
        document.editor.groups.push(NodeGroup {
            id: group,
            name: "Voices".into(),
            nodes: vec![NodeRef::Input(mic)],
            collapsed: true,
            color: Rgb::new(0x12, 0xab, 0xff),
        });
        document.processors[1].color = Some(Rgb::new(0x00, 0x7f, 0x01));
        let balance = document.processors[1].id;
        document.effects = every_effect(
            NodeRef::Bus(master),
            NodeRef::Input(mic),
            NodeRef::Track(document.tracks[1].id),
            NodeRef::Processor(balance),
        );
        validate(&document).unwrap();
        document
    }

    /// Every effect, every filter kind, detector and gate mode, with no
    /// value left at its default, on four nodes.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn every_effect(
        bus: NodeRef,
        input: NodeRef,
        track: NodeRef,
        processor: NodeRef,
    ) -> BTreeMap<NodeRef, EffectChain> {
        let band = |kind, frequency_hz, q, gain_db| {
            Some(EqBand {
                kind,
                frequency_hz,
                q,
                gain_db,
            })
        };
        let mut eq = EqSettings::default();
        eq.bands[0] = band(FilterKind::HighPass, 80.5, 0.707, 0.0);
        eq.bands[1] = band(FilterKind::LowShelf, 120.0, 0.9, -3.25);
        eq.bands[3] = band(FilterKind::Peaking, 3150.0, 1.4, 2.5);
        eq.bands[5] = band(FilterKind::HighShelf, 9000.0, 0.6, 4.0);
        eq.bands[6] = band(FilterKind::LowPass, 18_000.0, 0.5, 0.0);
        let slot = |effect, bypass, mix| EffectSlot {
            effect,
            bypass,
            mix,
        };
        let master = EffectChain {
            slots: vec![
                slot(Effect::Eq(eq), false, 1.0),
                slot(
                    Effect::Compressor(CompressorSettings {
                        detector: Detector::Rms,
                        threshold_db: -21.5,
                        ratio: 3.3,
                        knee_db: 4.5,
                        attack_ms: 7.25,
                        release_ms: 180.0,
                        makeup_db: 2.75,
                    }),
                    true,
                    0.8,
                ),
                slot(
                    Effect::Limiter(LimiterSettings {
                        lookahead_ms: 3.5,
                        ceiling_db: -0.3,
                        release_ms: 60.0,
                    }),
                    false,
                    1.0,
                ),
            ],
        };
        let voice = EffectChain {
            slots: vec![
                slot(
                    Effect::Gate(GateSettings {
                        mode: GateMode::Expander { ratio: 2.5 },
                        threshold_db: -52.0,
                        hysteresis_db: 4.0,
                        range_db: 35.0,
                        attack_ms: 0.5,
                        hold_ms: 75.0,
                        release_ms: 140.0,
                    }),
                    false,
                    0.9,
                ),
                slot(
                    Effect::Denoise(DenoiseSettings {
                        reduction_db: 14.5,
                        sensitivity_db: 8.25,
                    }),
                    true,
                    0.65,
                ),
            ],
        };
        let space = EffectChain {
            slots: vec![
                slot(
                    Effect::Delay(DelaySettings {
                        max_time_ms: 750.0,
                        time_ms: 333.3,
                        feedback: 0.45,
                        mix: 0.2,
                    }),
                    false,
                    0.5,
                ),
                slot(
                    Effect::Reverb(ReverbSettings {
                        room_size: 0.72,
                        damping: 0.31,
                        mix: 0.18,
                    }),
                    false,
                    0.75,
                ),
                slot(
                    Effect::Compressor(CompressorSettings {
                        detector: Detector::Peak,
                        threshold_db: -30.0,
                        ratio: 1.5,
                        knee_db: 0.0,
                        attack_ms: 0.0,
                        release_ms: 1.0,
                        makeup_db: -24.0,
                    }),
                    false,
                    1.0,
                ),
            ],
        };
        let gate = EffectChain {
            slots: vec![slot(
                Effect::Gate(GateSettings {
                    mode: GateMode::Gate,
                    threshold_db: -60.0,
                    hysteresis_db: 2.0,
                    range_db: 120.0,
                    attack_ms: 2.0,
                    hold_ms: 10.0,
                    release_ms: 50.0,
                }),
                true,
                0.0,
            )],
        };
        BTreeMap::from([
            (bus, master),
            (input, voice),
            (track, space),
            (processor, gate),
        ])
    }

    fn state() -> AudioRoutingState {
        let document = rich_document();
        let preset = RoutingPreset::capture(PresetId::from_raw(2), "Everything", &document);
        // Every chain of the document as an effect preset, numbered 2, 4,
        // 6 and 8: identifiers are kept as they are, gaps included.
        let effect_presets = document
            .effects
            .values()
            .zip(1_u64..)
            .map(|(chain, n)| EffectPreset {
                id: EffectPresetId::from_raw(n * 2),
                name: format!("Chain {n}"),
                chain: chain.clone(),
            })
            .collect();
        AudioRoutingState {
            document,
            presets: vec![
                preset,
                RoutingPreset::capture(PresetId::from_raw(5), "Default", &default_document()),
            ],
            effect_presets,
        }
    }

    /// How a file names the version this build writes.
    fn written_version() -> String {
        format!("\"version\": {VERSION}")
    }

    #[test]
    fn every_item_kind_round_trips_exactly() {
        let state = state();
        let bytes = encode(&state).unwrap();
        assert_eq!(bytes.last(), Some(&b'\n'));
        assert_eq!(decode(&bytes).unwrap(), state);
        let text = String::from_utf8(bytes).unwrap();
        assert!(text.contains(&written_version()), "{text}");
        for expected in [
            "\"format\": \"openrecord.audio-routing\"",
            "\"type\": \"application\"",
            "\"endpoint_id\": \"{0.0.1.00000000}.{absent}\"",
            "\"layout\": \"7.1\"",
            "\"tap\": \"pre_fader\"",
            "\"follow\": {",
            "\"color\": \"#12abff\"",
            "\"looping\": true",
            "\"trim\": 1.995262",
            "\"sync_offset_ms\": 120",
            "\"monitor\": \"monitor_only\"",
            "\"monitor\": \"monitor_and_output\"",
            "\"pan\": -0.25",
            "\"type\": \"denoise\"",
            "\"expander\": {",
            "\"kind\": \"high_shelf\"",
            "\"detector\": \"rms\"",
            "\"detector\": \"peak\"",
            "\"effect_presets\": [",
            "\"name\": \"Chain 4\"",
        ] {
            assert!(text.contains(expected), "{expected} missing from\n{text}");
        }
    }

    #[test]
    fn presets_export_and_import_alone() {
        let preset = state().presets[0].clone();
        let bytes = encode_preset(&preset).unwrap();
        assert!(String::from_utf8_lossy(&bytes).contains(PRESET_FORMAT));
        assert_eq!(decode_preset(&bytes).unwrap(), preset);
        // A preset file is not a routing file, and the other way round.
        assert_eq!(decode(&bytes), Err(DecodeError::Corrupt));
        let routing = encode(&state()).unwrap();
        assert_eq!(decode_preset(&routing), Err(DecodeError::Corrupt));
    }

    fn edit(state: &AudioRoutingState, change: impl FnOnce(&mut serde_json::Value)) -> Vec<u8> {
        let mut value: serde_json::Value = serde_json::from_slice(&encode(state).unwrap()).unwrap();
        change(&mut value);
        serde_json::to_vec(&value).unwrap()
    }

    #[test]
    fn invalid_files_are_corrupt() {
        let state = state();
        let cases: Vec<(&str, Vec<u8>)> = vec![
            ("empty", Vec::new()),
            ("not json", b"routing".to_vec()),
            (
                "other format",
                edit(&state, |v| v["format"] = "openrecord.destinations".into()),
            ),
            ("version 0", edit(&state, |v| v["version"] = 0.into())),
            (
                "unknown layout",
                edit(&state, |v| {
                    v["document"]["tracks"][0]["layout"] = "quad".into();
                }),
            ),
            (
                "bad colour",
                edit(&state, |v| {
                    v["document"]["tracks"][0]["color"] = "#ABCDEF".into();
                }),
            ),
            (
                "bad language",
                edit(&state, |v| {
                    v["document"]["tracks"][0]["language"] = "french".into();
                }),
            ),
            (
                "unknown input kind",
                edit(&state, |v| {
                    v["document"]["inputs"][0]["kind"] = serde_json::json!({"type": "telepathy"});
                }),
            ),
            (
                "gain out of range",
                edit(&state, |v| {
                    v["document"]["connections"][0]["gain"] = 100.into();
                }),
            ),
            (
                "gain not a number",
                edit(&state, |v| {
                    v["document"]["connections"][0]["gain"] = serde_json::Value::Null;
                }),
            ),
            (
                "feedback loop",
                edit(&state, |v| {
                    let first = v["document"]["connections"][0].clone();
                    let mut back = first.clone();
                    back["id"] = 999.into();
                    back["from"] = first["to"].clone();
                    back["to"] = first["from"].clone();
                    v["document"]["connections"]
                        .as_array_mut()
                        .unwrap()
                        .push(back);
                    v["document"]["next_id"] = 1000.into();
                }),
            ),
            (
                "duplicate preset id",
                edit(&state, |v| v["presets"][1]["id"] = 2.into()),
            ),
            (
                "preset id 0",
                edit(&state, |v| v["presets"][0]["id"] = 0.into()),
            ),
            (
                "preset name empty",
                edit(&state, |v| v["presets"][0]["name"] = " ".into()),
            ),
            (
                "unknown codec",
                edit(&state, |v| {
                    v["document"]["routes"]["recording"][0]["codec"] = "vorbis".into();
                }),
            ),
        ];
        for (label, bytes) in cases {
            assert_eq!(decode(&bytes), Err(DecodeError::Corrupt), "{label}");
        }
    }

    #[test]
    fn newer_versions_are_reported_with_their_number() {
        let next = VERSION + 1;
        let newer = edit(&state(), |v| v["version"] = next.into());
        assert_eq!(decode(&newer), Err(DecodeError::Newer(next)));
        let later = VERSION + 2;
        let preset = format!("{{\"format\":\"{PRESET_FORMAT}\",\"version\":{later}}}");
        assert_eq!(
            decode_preset(preset.as_bytes()),
            Err(DecodeError::Newer(later))
        );
    }

    #[test]
    fn codecs_round_trip_by_name() {
        for (codec, name) in CODEC_NAMES {
            let mut state = state();
            let layout = state
                .document
                .track(state.document.routes.recording[0].track)
                .unwrap()
                .layout;
            state.document.routes.recording[0].encoding = TrackEncoding {
                codec,
                bitrate_kbps: codec.default_bitrate_kbps(layout).unwrap_or(160),
            };
            let bytes = encode(&state).unwrap();
            let text = String::from_utf8(bytes.clone()).unwrap();
            assert!(
                text.contains(&format!("\"codec\": \"{name}\"")),
                "{name} missing from\n{text}"
            );
            assert_eq!(decode(&bytes).unwrap(), state, "{name}");
        }
        // A version 8 file holds AAC-LC only and reads as it is; so does a
        // version 9 one, which has no sidechain or conditional node, and a
        // version 10 one, which has no Opus track, a version 11 one, which
        // has no network input or device output, and a version 12 one,
        // where no link reads a node before its effects.
        for version in [8, 9, 10, 11, 12] {
            let older = edit(&state(), |v| v["version"] = version.into());
            assert_eq!(decode(&older).unwrap(), state());
        }
    }

    #[test]
    fn links_before_the_effects_and_several_between_two_nodes_are_kept() {
        let mut state = state();
        let document = &mut state.document;
        let link = document.connections[0].id;
        for _ in 0..2 {
            let copy = duplicate_links_command(document, &[link]).unwrap();
            copy.unwrap().apply(document).unwrap();
        }
        let destination = DestinationId::from_raw(77);
        let input = document.inputs[0].id;
        let entry = CustomMixEntry {
            input,
            gain: 0.5,
            muted: false,
            tap: TapPoint::PreEffects,
        };
        document
            .routes
            .destination_mixes
            .push((destination, DestinationMix::Custom(vec![entry])));
        state.presets[0] =
            RoutingPreset::capture(PresetId::from_raw(2), "Everything", &state.document);
        let bytes = encode(&state).unwrap();
        let read = decode(&bytes).unwrap();
        assert_eq!(read, state);
        for document in [&read.document, &read.presets[0].document] {
            let first = &document.connections[0];
            let mut taps: Vec<TapPoint> = document
                .connections
                .iter()
                .filter(|c| (c.from, c.to) == (first.from, first.to))
                .map(|c| c.tap)
                .collect();
            taps.sort();
            assert_eq!(taps, TapPoint::ALL);
        }
        let text = String::from_utf8(bytes).unwrap();
        assert!(text.contains("\"tap\": \"pre_effects\""), "{text}");

        // A tap of a later build is no routing of this one: refused as a
        // whole, never read as another tap.
        let later = edit(&state, |v| {
            v["document"]["connections"][0]["tap"] = "pre_trim".into();
        });
        assert!(matches!(decode(&later), Err(DecodeError::Corrupt)));
        let newer = edit(&state, |v| v["version"] = (VERSION + 1).into());
        assert!(matches!(decode(&newer), Err(DecodeError::Newer(v)) if v == VERSION + 1));
    }

    #[test]
    fn a_network_input_and_a_device_output_are_kept() {
        let mut state = state();
        let document = &mut state.document;
        let source = NetworkSource::parse("http://[fd00::7]:8000/live.wav").unwrap();
        for add in [
            document.add_input_command("Console", InputKind::Network(source)),
            document.add_bus_command("Cable", BusKind::Output, ChannelLayout::Stereo),
        ] {
            add.apply(document).unwrap();
        }
        document.routes.device_outputs = vec![DeviceOutput {
            bus: document.buses.last().unwrap().id,
            device: DeviceRef {
                endpoint_id: "{0.0.0.00000000}.{cable}".into(),
                name_hint: Some("Virtual cable".into()),
                stable_id: None,
            },
        }];
        let bytes = encode(&state).unwrap();
        assert_eq!(decode(&bytes).unwrap(), state);

        // An address that is none is no routing of this build.
        let broken = edit(&state, |v| {
            let inputs = v["document"]["inputs"].as_array_mut().unwrap();
            inputs.last_mut().unwrap()["kind"]["address"] = "https://desk".into();
        });
        assert!(matches!(decode(&broken), Err(DecodeError::Corrupt)));
        // No earlier build wrote what a bus plays on.
        let older = edit(&state, |v| v["version"] = 11.into());
        let read = decode(&older).unwrap();
        assert_eq!(read.document.routes.device_outputs, []);
    }

    #[test]
    fn the_other_monitoring_devices_are_kept_and_no_earlier_build_wrote_them() {
        let mut state = state();
        state.document.routes.monitoring.also = vec![DeviceRef {
            endpoint_id: "{0.0.0.00000000}.{guest}".into(),
            name_hint: Some("Guest headset".into()),
            stable_id: None,
        }];
        let bytes = encode(&state).unwrap();
        assert_eq!(decode(&bytes).unwrap(), state);
        let older = edit(&state, |v| v["version"] = 12.into());
        let read = decode(&older).unwrap();
        assert_eq!(read.document.routes.monitoring.also, []);
        assert_eq!(
            read.document.routes.monitoring.device,
            state.document.routes.monitoring.device
        );
    }

    /// A routing file in version 1, written by hand from the version 1
    /// schema: one input into the Master bus into a recorded track, and
    /// one preset.
    const VERSION_1_FILE: &str = r##"{
  "format": "openrecord.audio-routing",
  "version": 1,
  "document": {
    "next_id": 4,
    "inputs": [
      { "id": 1, "name": "Desktop Audio", "kind": { "type": "default_loopback" },
        "strip": { "gain": 0.5, "muted": false, "solo": false } }
    ],
    "tracks": [
      { "id": 3, "name": "Track 1", "color": "#4f8cff", "layout": "stereo", "language": "und",
        "metadata": [], "strip": { "gain": 1.0, "muted": false, "solo": false } }
    ],
    "buses": [
      { "id": 2, "name": "Master", "kind": "master", "layout": "stereo", "color": "#8a8f98",
        "strip": { "gain": 1.0, "muted": false, "solo": false } }
    ],
    "processors": [],
    "connections": [],
    "routes": {
      "recording": [ { "track": 3, "codec": "aac_lc", "bitrate_kbps": 160 } ],
      "default_playback": 3, "streaming": { "track": 3 }, "vod": null,
      "monitoring": { "bus": null, "device": null },
      "destination_mixes": []
    },
    "editor": { "positions": [], "groups": [], "viewport": { "x": 0.0, "y": 0.0, "zoom": 1.0 } }
  },
  "presets": [ { "id": 1, "name": "Saved", "document": {
    "next_id": 4, "inputs": [], "processors": [], "connections": [],
    "tracks": [
      { "id": 3, "name": "Track 1", "color": "#4f8cff", "layout": "stereo", "language": "und",
        "metadata": [], "strip": { "gain": 1.0, "muted": false, "solo": false } }
    ],
    "buses": [],
    "routes": {
      "recording": [ { "track": 3, "codec": "aac_lc", "bitrate_kbps": 160 } ],
      "default_playback": 3, "streaming": null, "vod": null,
      "monitoring": { "bus": null, "device": null }, "destination_mixes": []
    },
    "editor": { "positions": [], "groups": [], "viewport": { "x": 0.0, "y": 0.0, "zoom": 1.0 } }
  } } ]
}"##;

    #[test]
    fn version_1_files_read_as_routings_without_effects() {
        let old = decode(VERSION_1_FILE.as_bytes()).unwrap();
        assert!(old.document.effects.is_empty());
        assert_eq!(old.document.inputs[0].name, "Desktop Audio");
        assert!((old.document.inputs[0].strip.gain - 0.5).abs() < f32::EPSILON);
        assert_eq!(old.presets.len(), 1);
        assert!(old.presets[0].document.effects.is_empty());

        // Written back, the file is this build's version and reads the same.
        let bytes = encode(&old).unwrap();
        let text = String::from_utf8(bytes.clone()).unwrap();
        assert!(text.contains(&written_version()), "{text}");
        assert!(text.contains("\"sync_offset_ms\": 0"), "{text}");
        assert!(text.contains("\"color\": null"), "{text}");
        assert!(text.contains("\"monitor\": \"off\""), "{text}");
        assert!(text.contains("\"trim\": 1.0"), "{text}");
        assert!(text.contains("\"pan\": 0.0"), "{text}");
        assert!(text.contains("\"effects\": []"), "{text}");
        assert_eq!(decode(&bytes).unwrap(), old);

        // An `effects` field in a version 1 file cannot come from a
        // version 1 build: it is ignored, as any unknown field.
        let mut value: serde_json::Value = serde_json::from_str(VERSION_1_FILE).unwrap();
        let rich = encode(&state()).unwrap();
        let rich: serde_json::Value = serde_json::from_slice(&rich).unwrap();
        value["document"]["effects"] = rich["document"]["effects"].clone();
        let bytes = serde_json::to_vec(&value).unwrap();
        assert!(decode(&bytes).unwrap().document.effects.is_empty());
    }

    #[test]
    fn a_rich_state_written_as_version_1_reads_the_same_without_effects() {
        let mut expected = centred(state());
        expected.document.effects.clear();
        for preset in &mut expected.presets {
            preset.document.effects.clear();
        }
        expected.effect_presets.clear();
        let bytes = edit(&state(), |v| {
            v["version"] = 1.into();
            v.as_object_mut().unwrap().remove("effect_presets");
            v["document"].as_object_mut().unwrap().remove("effects");
            for preset in v["presets"].as_array_mut().unwrap() {
                preset["document"]
                    .as_object_mut()
                    .unwrap()
                    .remove("effects");
            }
        });
        assert!(!String::from_utf8_lossy(&bytes).contains("effects"));
        assert_eq!(decode(&bytes).unwrap(), expected);
    }

    #[test]
    fn version_1_presets_read_without_effects() {
        let file: serde_json::Value = serde_json::from_str(VERSION_1_FILE).unwrap();
        let preset = serde_json::json!({
            "format": PRESET_FORMAT,
            "version": 1,
            "preset": file["presets"][0].clone(),
        });
        let preset = decode_preset(&serde_json::to_vec(&preset).unwrap()).unwrap();
        assert_eq!(preset.name, "Saved");
        assert!(preset.document.effects.is_empty());
        let bytes = encode_preset(&preset).unwrap();
        assert!(String::from_utf8_lossy(&bytes).contains(&written_version()));
        assert_eq!(decode_preset(&bytes).unwrap(), preset);
    }

    /// `state` with every strip of every document centred and every
    /// input at unity trim, as a version 1 or 2 file reads.
    fn centred(state: AudioRoutingState) -> AudioRoutingState {
        let mut state = untrimmed(state);
        let documents = std::iter::once(&mut state.document)
            .chain(state.presets.iter_mut().map(|preset| &mut preset.document));
        for document in documents {
            for input in &mut document.inputs {
                input.strip.pan = 0.0;
            }
            for track in &mut document.tracks {
                track.strip.pan = 0.0;
            }
            for bus in &mut document.buses {
                bus.strip.pan = 0.0;
            }
        }
        state
    }

    #[test]
    fn pans_round_trip_bit_for_bit() {
        let state = state();
        let back = decode(&encode(&state).unwrap()).unwrap();
        assert_eq!(back, state);
        assert_eq!(
            back.document.inputs[0].strip.pan.to_bits(),
            0.6_f32.to_bits()
        );
        assert_eq!(
            back.document.tracks[0].strip.pan.to_bits(),
            (-0.25_f32).to_bits()
        );
        // A preset keeps its pans too.
        let preset = decode_preset(&encode_preset(&state.presets[0]).unwrap()).unwrap();
        assert_eq!(
            preset.document.tracks[0].strip.pan.to_bits(),
            (-0.25_f32).to_bits()
        );
    }

    #[test]
    fn version_2_files_and_presets_read_with_every_strip_centred() {
        // Written as version 2, with the pans and effect presets a version
        // 2 build could not have written: they are ignored, as any unknown
        // field, and the effects are kept.
        let bytes = edit(&state(), |v| v["version"] = 2.into());
        let read = decode(&bytes).unwrap();
        let mut expected = centred(state());
        expected.effect_presets.clear();
        assert_eq!(read, expected);
        assert!(!read.document.effects.is_empty());
        // Without the field at all, as version 2 wrote it.
        let bytes = edit(&state(), |v| {
            v["version"] = 2.into();
            remove_pans(v);
        });
        assert!(!String::from_utf8_lossy(&bytes).contains("\"pan\""));
        assert_eq!(decode(&bytes).unwrap().document, centred(state()).document);

        let preset = &state().presets[0];
        let mut value: serde_json::Value =
            serde_json::from_slice(&encode_preset(preset).unwrap()).unwrap();
        value["version"] = 2.into();
        let read = decode_preset(&serde_json::to_vec(&value).unwrap()).unwrap();
        let expected = centred(AudioRoutingState {
            document: preset.document.clone(),
            presets: Vec::new(),
            effect_presets: Vec::new(),
        });
        assert_eq!(read.document, expected.document);
    }

    /// Remove every `pan` field of `value`, as version 2 wrote it.
    fn remove_pans(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Object(map) => {
                map.remove("pan");
                map.values_mut().for_each(remove_pans);
            }
            serde_json::Value::Array(items) => items.iter_mut().for_each(remove_pans),
            _ => {}
        }
    }

    /// `state` with every input of every document at unity trim and not
    /// monitored, as a file before version 4 reads.
    fn untrimmed(state: AudioRoutingState) -> AudioRoutingState {
        let mut state = unmonitored(state);
        let documents = std::iter::once(&mut state.document)
            .chain(state.presets.iter_mut().map(|preset| &mut preset.document));
        for document in documents {
            for input in &mut document.inputs {
                input.trim = Input::UNITY_TRIM;
            }
        }
        state
    }

    /// `state` with every input of every document not monitored and not
    /// offset, as a file before version 5 reads.
    fn unmonitored(state: AudioRoutingState) -> AudioRoutingState {
        let mut state = unoffset(state);
        let documents = std::iter::once(&mut state.document)
            .chain(state.presets.iter_mut().map(|preset| &mut preset.document));
        for document in documents {
            for input in &mut document.inputs {
                input.monitor = MonitorMode::Off;
            }
        }
        state
    }

    /// `state` with every input of every document at no sync offset, as
    /// a file before version 6 reads.
    fn unoffset(state: AudioRoutingState) -> AudioRoutingState {
        let mut state = uncolored(state);
        let documents = std::iter::once(&mut state.document)
            .chain(state.presets.iter_mut().map(|preset| &mut preset.document));
        for document in documents {
            for input in &mut document.inputs {
                input.sync_offset_ms = 0;
            }
        }
        state
    }

    /// `state` with no input or processor of any document coloured, as a
    /// file before version 8 reads.
    fn uncolored(mut state: AudioRoutingState) -> AudioRoutingState {
        let documents = std::iter::once(&mut state.document)
            .chain(state.presets.iter_mut().map(|preset| &mut preset.document));
        for document in documents {
            for input in &mut document.inputs {
                input.color = None;
            }
            for processor in &mut document.processors {
                processor.color = None;
            }
        }
        state
    }

    /// Every media file input of `state` set to loop, and no input or
    /// processor coloured, as a version 6 file reads.
    fn looping(state: AudioRoutingState) -> AudioRoutingState {
        let mut state = uncolored(state);
        let documents = std::iter::once(&mut state.document)
            .chain(state.presets.iter_mut().map(|preset| &mut preset.document));
        for document in documents {
            for input in &mut document.inputs {
                if let InputKind::MediaFile { looping, .. } = &mut input.kind {
                    *looping = true;
                }
            }
        }
        state
    }

    #[test]
    fn sidechain_and_conditional_nodes_round_trip() {
        let mut state = state();
        let document = &mut state.document;
        let track = NodeRef::Track(document.tracks[0].id);
        for kind in [
            ProcessorKind::Sidechain {
                target: Some(track),
            },
            ProcessorKind::Sidechain { target: None },
            ProcessorKind::Conditional {
                condition: RoutingCondition::Recording,
                pass_when: true,
            },
            ProcessorKind::Conditional {
                condition: RoutingCondition::Live,
                pass_when: false,
            },
        ] {
            let add = document.add_processor_command("Node", ChannelLayout::Stereo, kind);
            add.apply(document).unwrap();
        }
        let bytes = encode(&state).unwrap();
        assert_eq!(decode(&bytes).unwrap(), state);
        // A condition this build does not know makes the file corrupt, as
        // any unknown variant does.
        let text = String::from_utf8(bytes).unwrap();
        assert!(text.contains("\"condition\": \"live\""), "{text}");
        let unknown = text.replace("\"condition\": \"live\"", "\"condition\": \"away\"");
        assert!(decode(unknown.as_bytes()).is_err());
    }

    #[test]
    fn node_colors_round_trip_and_version_7_reads_none() {
        let state = state();
        let colored = |state: &AudioRoutingState| {
            let document = &state.document;
            (
                document.inputs.iter().map(|i| i.color).collect::<Vec<_>>(),
                document
                    .processors
                    .iter()
                    .map(|p| p.color)
                    .collect::<Vec<_>>(),
            )
        };
        let (inputs, processors) = colored(&state);
        // Both a colour and none are in the rich state.
        assert!(inputs.contains(&None) && inputs.contains(&Some(Rgb::new(0xe0, 0x4f, 0x5f))));
        assert!(processors.contains(&None) && processors.contains(&Some(Rgb::new(0, 0x7f, 1))));
        let bytes = encode(&state).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("\"color\": \"#e04f5f\""), "{text}");
        assert!(text.contains("\"color\": \"#007f01\""), "{text}");
        assert!(text.contains("\"color\": null"), "{text}");
        assert_eq!(decode(&bytes).unwrap(), state);
        let preset = decode_preset(&encode_preset(&state.presets[0]).unwrap()).unwrap();
        assert_eq!(preset, state.presets[0]);
        assert_eq!(
            preset.document.inputs[1].color,
            Some(Rgb::new(0xe0, 0x4f, 0x5f))
        );

        // Written as version 7, as a version 7 build wrote it: no colour
        // on inputs and processors, which read with none; the rest kept.
        let strip_colors = |v: &mut serde_json::Value| {
            for nodes in ["inputs", "processors"] {
                for node in v[nodes].as_array_mut().unwrap() {
                    node.as_object_mut().unwrap().remove("color");
                }
            }
        };
        let bytes = edit(&state, |v| {
            v["version"] = 7.into();
            strip_colors(&mut v["document"]);
            for preset in v["presets"].as_array_mut().unwrap() {
                strip_colors(&mut preset["document"]);
            }
        });
        let read = decode(&bytes).unwrap();
        assert_eq!(read, uncolored(state.clone()));
        assert_eq!(read.document.inputs[1].sync_offset_ms, 120);
        // A version 7 file never holds a colour there: one that does is
        // ignored, as any unknown field.
        let bytes = edit(&state, |v| v["version"] = 7.into());
        assert_eq!(decode(&bytes).unwrap(), uncolored(state.clone()));
        // So is a version 7 preset file.
        let mut value: serde_json::Value =
            serde_json::from_slice(&encode_preset(&state.presets[0]).unwrap()).unwrap();
        value["version"] = 7.into();
        let preset = decode_preset(&serde_json::to_vec(&value).unwrap()).unwrap();
        assert_eq!(preset.document.inputs[1].color, None);

        // A colour that is not "#rrggbb" in lower case makes the file
        // corrupt, on an input as on a processor.
        for bad in [
            serde_json::Value::from("#E04F5F"),
            serde_json::Value::from("e04f5f"),
            serde_json::Value::from("#e04f5"),
            serde_json::Value::from(12),
        ] {
            let bytes = edit(&state, |v| {
                v["document"]["inputs"][1]["color"] = bad.clone();
            });
            assert!(decode(&bytes).is_err(), "input {bad}");
            let bytes = edit(&state, |v| {
                v["document"]["processors"][1]["color"] = bad.clone();
            });
            assert!(decode(&bytes).is_err(), "processor {bad}");
        }
    }

    /// The kind is in the format since version 1, before any build played
    /// it (ADR-0342).
    #[test]
    fn a_plugin_input_of_every_version_is_read_and_played() {
        let plugin = openrecord_domain::plugin::PluginId::parse("org.example.tone").unwrap();
        let mut document = default_document();
        for kind in [
            InputKind::of_plugin(&plugin),
            // Kept as written, and silent.
            InputKind::Plugin {
                plugin: "synth".into(),
                source: "out 1".into(),
            },
        ] {
            let add = document.add_input_command("Plugin", kind);
            add.apply(&mut document).unwrap();
        }
        let state = AudioRoutingState {
            document,
            presets: Vec::new(),
            effect_presets: Vec::new(),
        };
        for version in 1..=VERSION {
            let read = decode(&edit(&state, |v| v["version"] = version.into())).unwrap();
            let kinds: Vec<_> = read.document.inputs.iter().map(|i| &i.kind).collect();
            assert_eq!(kinds[1].played_plugin(), Some(plugin.clone()), "{version}");
            assert_eq!(*kinds[2], state.document.inputs[2].kind);
            assert!(!kinds[2].is_played());
        }
    }

    #[test]
    fn media_file_loops_round_trip_and_version_6_reads_every_file_looping() {
        // The rich state's file plays once, in the document and presets.
        let mut state = state();
        let documents = std::iter::once(&mut state.document)
            .chain(state.presets.iter_mut().map(|preset| &mut preset.document));
        for document in documents {
            for input in &mut document.inputs {
                if let InputKind::MediaFile { looping, .. } = &mut input.kind {
                    *looping = false;
                }
            }
        }
        let file = |state: &AudioRoutingState| {
            state
                .document
                .inputs
                .iter()
                .find_map(|input| match &input.kind {
                    InputKind::MediaFile { looping, .. } => Some(*looping),
                    _ => None,
                })
                .unwrap()
        };
        assert!(!file(&state));
        let back = decode(&encode(&state).unwrap()).unwrap();
        assert_eq!(back, state);

        // Written as version 6, as a version 6 build wrote it: no loop
        // setting, and the file is read looping, as it played then.
        let bytes = edit(&state, |v| {
            v["version"] = 6.into();
            for input in v["document"]["inputs"].as_array_mut().unwrap() {
                input["kind"].as_object_mut().unwrap().remove("looping");
            }
            for preset in v["presets"].as_array_mut().unwrap() {
                for input in preset["document"]["inputs"].as_array_mut().unwrap() {
                    input["kind"].as_object_mut().unwrap().remove("looping");
                }
            }
        });
        assert!(!String::from_utf8_lossy(&bytes).contains("\"looping\":"));
        let read = decode(&bytes).unwrap();
        assert!(file(&read));
        assert_eq!(read, looping(state.clone()));
        // A version 6 file never holds the setting: one that does is
        // ignored, as any unknown field.
        let bytes = edit(&state, |v| v["version"] = 6.into());
        assert_eq!(decode(&bytes).unwrap(), looping(state.clone()));
        // A setting that is not a boolean makes the file corrupt.
        let bytes = edit(&state, |v| {
            for input in v["document"]["inputs"].as_array_mut().unwrap() {
                if input["kind"]["type"] == "media_file" {
                    input["kind"]["looping"] = "yes".into();
                }
            }
        });
        assert!(decode(&bytes).is_err());
    }

    #[test]
    fn sync_offsets_round_trip_and_version_5_reads_them_at_zero() {
        let state = state();
        assert_eq!(state.document.inputs[1].sync_offset_ms, 120);
        let back = decode(&encode(&state).unwrap()).unwrap();
        assert_eq!(back, state);
        let preset = decode_preset(&encode_preset(&state.presets[0]).unwrap()).unwrap();
        assert_eq!(preset, state.presets[0]);

        // Written as version 5, with offsets a version 5 build could not
        // have written: they are ignored, as any unknown field.
        let bytes = edit(&state, |v| v["version"] = 5.into());
        assert_eq!(decode(&bytes).unwrap(), unoffset(state.clone()));
        // Without the field at all, as version 5 wrote it; monitoring
        // modes kept.
        let bytes = edit(&state, |v| {
            v["version"] = 5.into();
            for input in v["document"]["inputs"].as_array_mut().unwrap() {
                input.as_object_mut().unwrap().remove("sync_offset_ms");
            }
            for preset in v["presets"].as_array_mut().unwrap() {
                for input in preset["document"]["inputs"].as_array_mut().unwrap() {
                    input.as_object_mut().unwrap().remove("sync_offset_ms");
                }
            }
        });
        assert!(!String::from_utf8_lossy(&bytes).contains("\"sync_offset_ms\":"));
        let read = decode(&bytes).unwrap();
        assert_eq!(read, unoffset(state.clone()));
        assert_eq!(read.document.inputs[1].monitor, MonitorMode::MonitorOnly);

        // An offset beyond one second, or not a whole number of
        // milliseconds, makes the file corrupt.
        for bad in [
            serde_json::Value::from(1001),
            serde_json::Value::from(-5),
            serde_json::Value::from(2.5),
        ] {
            let bytes = edit(&state, |v| {
                v["document"]["inputs"][1]["sync_offset_ms"] = bad.clone();
            });
            assert!(decode(&bytes).is_err(), "{bad}");
        }
    }

    #[test]
    fn monitoring_modes_round_trip_and_version_4_reads_them_off() {
        let state = state();
        let back = decode(&encode(&state).unwrap()).unwrap();
        assert_eq!(back.document.inputs[1].monitor, MonitorMode::MonitorOnly);
        assert_eq!(
            back.document.inputs[0].monitor,
            MonitorMode::MonitorAndOutput
        );
        let preset = decode_preset(&encode_preset(&state.presets[0]).unwrap()).unwrap();
        assert_eq!(preset, state.presets[0]);

        // Written as version 4, with modes a version 4 build could not
        // have written: they are ignored, as any unknown field.
        let bytes = edit(&state, |v| v["version"] = 4.into());
        assert_eq!(decode(&bytes).unwrap(), unmonitored(state.clone()));
        // Without the field at all, as version 4 wrote it; trims kept.
        let bytes = edit(&state, |v| {
            v["version"] = 4.into();
            for input in v["document"]["inputs"].as_array_mut().unwrap() {
                input.as_object_mut().unwrap().remove("monitor");
            }
            for preset in v["presets"].as_array_mut().unwrap() {
                for input in preset["document"]["inputs"].as_array_mut().unwrap() {
                    input.as_object_mut().unwrap().remove("monitor");
                }
            }
        });
        assert!(!String::from_utf8_lossy(&bytes).contains("\"monitor\":"));
        let read = decode(&bytes).unwrap();
        assert_eq!(read, unmonitored(state.clone()));
        assert_eq!(
            read.document.inputs[1].trim.to_bits(),
            1.995_262_f32.to_bits()
        );

        // A mode this build does not know makes the file corrupt.
        let bytes = edit(&state, |v| {
            v["document"]["inputs"][0]["monitor"] = "loud".into();
        });
        assert!(decode(&bytes).is_err());
    }

    #[test]
    fn trims_round_trip_bit_for_bit_and_version_3_reads_at_unity() {
        let state = state();
        let back = decode(&encode(&state).unwrap()).unwrap();
        assert_eq!(
            back.document.inputs[1].trim.to_bits(),
            1.995_262_f32.to_bits()
        );
        let preset = decode_preset(&encode_preset(&state.presets[0]).unwrap()).unwrap();
        assert_eq!(
            preset.document.inputs[1].trim.to_bits(),
            1.995_262_f32.to_bits()
        );

        // Written as version 3, with the trims a version 3 build could not
        // have written: they are ignored, as any unknown field.
        let bytes = edit(&state, |v| v["version"] = 3.into());
        assert_eq!(decode(&bytes).unwrap(), untrimmed(state.clone()));
        // Without the field at all, as version 3 wrote it.
        let bytes = edit(&state, |v| {
            v["version"] = 3.into();
            for input in v["document"]["inputs"].as_array_mut().unwrap() {
                input.as_object_mut().unwrap().remove("trim");
            }
            for preset in v["presets"].as_array_mut().unwrap() {
                for input in preset["document"]["inputs"].as_array_mut().unwrap() {
                    input.as_object_mut().unwrap().remove("trim");
                }
            }
        });
        assert!(!String::from_utf8_lossy(&bytes).contains("\"trim\""));
        assert_eq!(decode(&bytes).unwrap(), untrimmed(state.clone()));
        let mut value: serde_json::Value =
            serde_json::from_slice(&encode_preset(&state.presets[0]).unwrap()).unwrap();
        value["version"] = 3.into();
        let read = decode_preset(&serde_json::to_vec(&value).unwrap()).unwrap();
        assert_eq!(read.document.inputs[1].trim, Input::UNITY_TRIM);
    }

    #[test]
    fn a_trim_out_of_range_is_corrupt() {
        for trim in [-0.5_f64, 16.0] {
            let bytes = edit(&state(), |v| {
                v["document"]["inputs"][1]["trim"] = trim.into();
            });
            assert_eq!(decode(&bytes), Err(DecodeError::Corrupt));
        }
    }

    #[test]
    fn a_pan_out_of_range_is_corrupt() {
        for pan in [1.5_f64, -2.0] {
            let bytes = edit(&state(), |v| {
                v["document"]["tracks"][0]["strip"]["pan"] = pan.into();
            });
            assert_eq!(decode(&bytes), Err(DecodeError::Corrupt));
        }
    }

    #[test]
    fn effect_parameters_round_trip_bit_for_bit() {
        let state = state();
        let back = decode(&encode(&state).unwrap()).unwrap();
        assert_eq!(back.document.effects.len(), 4);
        for (node, chain) in &state.document.effects {
            let read = back.document.effect_chain(*node).unwrap();
            assert_eq!(read.slots.len(), chain.slots.len());
            for (a, b) in chain.slots.iter().zip(&read.slots) {
                // PartialEq on f32 would also accept -0.0 for 0.0.
                assert_eq!(format!("{a:?}"), format!("{b:?}"));
                assert_eq!(a.mix.to_bits(), b.mix.to_bits());
            }
        }
        // Presets carry their effects too.
        let preset = &state.presets[0];
        let bytes = encode_preset(preset).unwrap();
        assert_eq!(decode_preset(&bytes).unwrap().document.effects.len(), 4);
    }

    #[test]
    fn an_empty_chain_in_a_file_is_dropped() {
        let bytes = edit(&state(), |v| {
            let effects = v["document"]["effects"].as_array_mut().unwrap();
            let master = effects
                .iter_mut()
                .find(|e| e["node"].get("bus").is_some())
                .unwrap();
            master["chain"] = serde_json::json!([]);
        });
        let read = decode(&bytes).unwrap();
        assert_eq!(read.document.effects.len(), 3);
        assert!(read.document.effects.values().all(|c| !c.is_empty()));
        // Read back, written again: the same document.
        assert_eq!(decode(&encode(&read).unwrap()).unwrap(), read);
    }

    #[test]
    fn effects_out_of_range_or_malformed_are_corrupt() {
        // The Master bus's chain: EQ, compressor, limiter.
        fn master(v: &mut serde_json::Value) -> &mut serde_json::Value {
            let effects = v["document"]["effects"].as_array_mut().unwrap();
            effects
                .iter_mut()
                .find(|e| e["node"].get("bus").is_some())
                .unwrap()
        }
        let state = state();
        let cases: Vec<(&str, Vec<u8>)> = vec![
            (
                "ratio out of range",
                edit(&state, |v| {
                    master(v)["chain"][1]["effect"]["ratio"] = 150.into();
                }),
            ),
            (
                "mix out of range",
                edit(&state, |v| {
                    master(v)["chain"][0]["mix"] = 2.into();
                }),
            ),
            (
                "EQ frequency out of range",
                edit(&state, |v| {
                    master(v)["chain"][0]["effect"]["bands"][0]["frequency_hz"] = 5.into();
                }),
            ),
            (
                "nine EQ bands",
                edit(&state, |v| {
                    master(v)["chain"][0]["effect"]["bands"] =
                        serde_json::Value::Array(vec![serde_json::Value::Null; 9]);
                }),
            ),
            (
                "unknown effect",
                edit(&state, |v| {
                    master(v)["chain"][0]["effect"] = serde_json::json!({"type": "chorus"});
                }),
            ),
            (
                "chain on a missing node",
                edit(&state, |v| {
                    master(v)["node"] = serde_json::json!({"bus": 9999});
                }),
            ),
            (
                "two chains on one node",
                edit(&state, |v| {
                    let first = v["document"]["effects"][0].clone();
                    v["document"]["effects"].as_array_mut().unwrap().push(first);
                }),
            ),
        ];
        for (label, bytes) in cases {
            assert_eq!(decode(&bytes), Err(DecodeError::Corrupt), "{label}");
        }
    }

    #[test]
    fn effect_presets_round_trip_bit_for_bit() {
        let state = state();
        let back = decode(&encode(&state).unwrap()).unwrap();
        assert_eq!(back.effect_presets.len(), 4);
        for (a, b) in state.effect_presets.iter().zip(&back.effect_presets) {
            assert_eq!(a.id, b.id);
            assert_eq!(a.name, b.name);
            assert_eq!(format!("{:?}", a.chain), format!("{:?}", b.chain));
            for (x, y) in a.chain.slots.iter().zip(&b.chain.slots) {
                assert_eq!(x.mix.to_bits(), y.mix.to_bits());
            }
        }
        // A file without the field, as version 3 wrote it before effect
        // presets existed, reads with none.
        let bytes = edit(&state, |v| {
            v.as_object_mut().unwrap().remove("effect_presets");
        });
        let read = decode(&bytes).unwrap();
        assert_eq!(read.effect_presets, Vec::new());
        assert_eq!(read.document, state.document);
    }

    #[test]
    fn malformed_effect_presets_are_corrupt() {
        let state = state();
        let cases: Vec<(&str, Vec<u8>)> = vec![
            (
                "empty chain",
                edit(&state, |v| {
                    v["effect_presets"][0]["chain"] = serde_json::json!([]);
                }),
            ),
            (
                "identifier 0",
                edit(&state, |v| v["effect_presets"][0]["id"] = 0.into()),
            ),
            (
                "two presets with one identifier",
                edit(&state, |v| {
                    let id = v["effect_presets"][0]["id"].clone();
                    v["effect_presets"][1]["id"] = id;
                }),
            ),
            (
                "empty name",
                edit(&state, |v| v["effect_presets"][0]["name"] = "".into()),
            ),
            (
                "mix out of range",
                edit(&state, |v| {
                    v["effect_presets"][0]["chain"][0]["mix"] = 2.into();
                }),
            ),
            (
                "unknown effect",
                edit(&state, |v| {
                    v["effect_presets"][0]["chain"][0]["effect"] =
                        serde_json::json!({"type": "chorus"});
                }),
            ),
            (
                "too many presets",
                edit(&state, |v| {
                    let list = v["effect_presets"].as_array_mut().unwrap();
                    let first = list[0].clone();
                    for n in 0..MAX_EFFECT_PRESETS {
                        let mut copy = first.clone();
                        copy["id"] = (100 + n).into();
                        list.push(copy);
                    }
                }),
            ),
        ];
        for (label, bytes) in cases {
            assert_eq!(decode(&bytes), Err(DecodeError::Corrupt), "{label}");
        }
    }

    #[test]
    fn unknown_fields_are_ignored() {
        let bytes = edit(&state(), |v| v["document"]["future"] = "ignored".into());
        assert_eq!(decode(&bytes).unwrap(), state());
    }

    #[test]
    fn a_state_that_would_not_read_back_is_refused() {
        let mut state = state();
        state.document.tracks[0].strip.gain = f32::NAN;
        assert!(encode(&state).is_err());
        let mut preset = state.presets[0].clone();
        preset.document.editor.viewport.center.x = f32::INFINITY;
        assert!(encode_preset(&preset).is_err());
    }
}

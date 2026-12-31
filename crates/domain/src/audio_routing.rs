//! Audio routing model (ADR-0021).
//!
//! A [`RoutingDocument`] describes how audio flows from inputs (desktop
//! audio, devices, later applications and media files) through buses and
//! processing nodes to output tracks, and which tracks are recorded,
//! streamed, kept for VOD or monitored. It is plain data: no I/O, no
//! serde, no engine types. The audio engine never sees it directly; the
//! application layer validates it ([`validate`]) and turns the validated
//! document into the engine's mix plan.
//!
//! - [`ids`]: identifiers, allocated from the document's counter and
//!   never reused;
//! - [`model`]: inputs, tracks, buses, processors, connections and the
//!   editor layout;
//! - [`routes`]: recording, streaming, VOD, monitoring and destination
//!   mixes;
//! - [`outputs`]: what each of those outputs hears, and monitoring kept
//!   apart from the others;
//! - [`monitoring`]: how each input is monitored, and the inputs that
//!   must not be (ADR-0154);
//! - [`network`]: sound served on the network (ADR-0323);
//! - [`device_outputs`]: buses played on a device of their own
//!   (ADR-0323);
//! - [`validate()`](validate::validate): the checks that make a document
//!   safe to run (unique ids, existing references, an acyclic graph,
//!   channel bounds, limits);
//! - [`encoding`]: the layouts and bitrates recorded tracks can be
//!   encoded in, checked apart from `validate` (TASK.md 6.1f);
//! - [`effects`]: the effect chains of nodes (ADR-0071);
//! - [`effect_params`]: an effect's parameters as one list, for editors;
//! - [`effect_preset`]: named effect chains, applied to any node;
//! - [`commands`]: edits that return their inverse, for undo and redo;
//! - [`matrix`]: the inputs × tracks view of Simple mode;
//! - [`node_editor`]: the node editor's geometry, selection, clipboard
//!   and layout, without a toolkit (ADR-0135);
//! - [`preset`]: named snapshots;
//! - [`sends`]: sends to Aux buses, before or after the fader
//!   (ADR-0184);
//! - [`defaults`]: the document a new profile starts with.
//!
//! # Signal semantics
//!
//! Every mixing node (input, bus, track) has a *pre-fader* signal, the
//! sum of what reaches it, and a *post-fader* signal: the pre-fader
//! signal times its gain, or silence when it is muted. A connection reads
//! either one, applies its own gain (or silence when it is muted) and an
//! optional channel map, and adds into its destination. Mute therefore
//! affects post-fader sends only. Solo never changes what is recorded or
//! streamed: while anything is soloed, monitoring buses hear the soloed
//! nodes only.

pub mod commands;
pub mod defaults;
pub mod device_outputs;
pub mod effect_params;
pub mod effect_preset;
pub mod effects;
pub mod encoding;
pub mod ids;
pub mod limits;
pub mod matrix;
pub mod model;
pub mod monitoring;
pub mod network;
pub mod node_editor;
pub mod outputs;
pub mod plugin_effect;
pub mod plugin_input;
pub mod preset;
pub mod routes;
pub mod sends;
pub mod validate;

pub use commands::{CommandError, RoutingCommand};
pub use defaults::{default_document, single_track_document};
pub use effect_params::{Parameter, ParameterId, Scale, Unit};
pub use effect_preset::{factory_effect_presets, EffectPreset, FactoryEffectPreset};
pub use effects::{
    CompressorSettings, DelaySettings, DenoiseSettings, Detector, Effect, EffectChain, EffectError,
    EffectKind, EffectSlot, EqBand, EqSettings, FilterKind, GateMode, GateSettings,
    LimiterSettings, OutOfRange, ReverbSettings, EQ_BANDS,
};
pub use encoding::encoding_issues;
pub use ids::{BusId, ConnectionId, EffectPresetId, GroupId, InputId, PresetId, ProcessorId};
pub use matrix::{MatrixCell, RoutingMatrix};
pub use model::{
    Bus, BusKind, ChannelMap, ChannelRoute, Connection, DeviceRef, EditorLayout, Input, InputKind,
    Language, NodeGroup, NodeRef, Point, Processor, ProcessorKind, Rgb, RoutingCondition,
    RoutingDocument, Strip, TapPoint, Track, Viewport,
};
pub use monitoring::{
    monitor_feedback, monitor_recorded_by, MonitorError, MonitorFeedback, MonitorMode,
};
pub use network::{NetworkSource, NetworkSourceError};
pub use openrecord_media_core::ChannelLayout;
pub use outputs::{separation_issues, Output, OutputMix};
pub use plugin_effect::PluginEffect;
pub use plugin_input::PLUGIN_SOUND;
pub use preset::{AudioRoutingState, RoutingPreset};
pub use routes::{
    AudioCodecChoice, CustomMixEntry, DestinationMix, DeviceOutput, MixRef, Monitoring,
    RecordingTrack, Routes, TrackEncoding,
};
pub use sends::{AuxSend, SendError, SendSettings};
pub use validate::{validate, RoutingIssue, ValidatedRouting};

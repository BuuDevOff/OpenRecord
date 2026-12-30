//! What the effects editor shows of a node's chain (TASK.md 6.7d,
//! ADR-0071): one row per effect, with its title, bypass, wet/dry mix and
//! one control per parameter ([`Effect::parameters`]), and the keys those
//! controls take.
//!
//! Settings that are not on a scale, such as the response of an EQ band
//! or a gate's mode, are choices whose options carry the effect they make
//! ([`choices`]). The editor ([`EffectsEditor`]) keeps the chain as shown,
//! its Tab stops and where its controls were laid out; the edits it makes
//! go to the routing in order ([`EffectQueue`]), with the effect presets
//! applied, saved and deleted ([`Job`]). The presets are listed by name
//! ([`PresetRow`]).
//!
//! As for the strips ([`super::rows`]), every text is built when the
//! chain is read or changes, never while drawing.

use std::cell::Cell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

use gpui::{App, Bounds, Entity, FocusHandle, Pixels, SharedString, Subscription, Task};
use openrecord_application::ports::plugin_sounds::PluginSoundSource;
use openrecord_application::services::audio_routing::EditGesture;
use openrecord_domain::audio_routing::limits::MAX_CHAIN_EFFECTS;
use openrecord_domain::audio_routing::{
    factory_effect_presets, CompressorSettings, Detector, Effect, EffectChain, EffectError,
    EffectKind, EffectPreset, EffectPresetId, EffectSlot, EqBand, FilterKind, GateMode,
    GateSettings, NodeRef, Parameter, ParameterId, Scale, Unit, EQ_BANDS,
};

use super::plugin_effects;
use crate::locale::{say, say_with, Key};

/// The title of `effect`: its kind, or Key::FxExpander for a gate in expander
/// mode.
pub(super) fn title(effect: &Effect) -> &'static str {
    say(match effect {
        Effect::Eq(_) => Key::FxEq,
        Effect::Compressor(_) => Key::FxCompressor,
        Effect::Limiter(_) => Key::FxLimiter,
        Effect::Gate(gate) => match gate.mode {
            GateMode::Gate => Key::FxGate,
            GateMode::Expander { .. } => Key::FxExpander,
        },
        Effect::Delay(_) => Key::FxDelay,
        Effect::Reverb(_) => Key::FxReverb,
        Effect::Denoise(_) => Key::FxDenoise,
        // Until the plugin's name is known.
        Effect::Plugin(plugin) => return plugin.as_str(),
    })
}

/// The name of the parameter `id`, for the control that has room for it.
fn parameter_key(id: ParameterId) -> Key {
    match id {
        ParameterId::EqFrequency(_) => Key::FxFrequency,
        ParameterId::EqQ(_) => Key::FxQ,
        ParameterId::EqGain(_) => Key::FxGain,
        ParameterId::Threshold => Key::FxThreshold,
        ParameterId::Ratio | ParameterId::ExpanderRatio => Key::FxRatio,
        ParameterId::Knee => Key::FxKnee,
        ParameterId::Attack => Key::FxAttack,
        ParameterId::Release => Key::FxRelease,
        ParameterId::Makeup => Key::FxMakeup,
        ParameterId::Lookahead => Key::FxLookahead,
        ParameterId::Ceiling => Key::FxCeiling,
        ParameterId::Hysteresis => Key::FxHysteresis,
        ParameterId::Range => Key::FxRange,
        ParameterId::Hold => Key::FxHold,
        ParameterId::MaxTime => Key::FxLongestTime,
        ParameterId::Time => Key::FxTime,
        ParameterId::Feedback => Key::FxFeedback,
        ParameterId::Mix => Key::FxMix,
        ParameterId::RoomSize => Key::FxRoomSize,
        ParameterId::Damping => Key::FxDamping,
        ParameterId::Reduction => Key::FxReduction,
        ParameterId::Sensitivity => Key::FxSensitivity,
    }
}

/// The readout of `value` in `unit`: "-18.0 dB", "+2.5 dB", "5.0 ms",
/// "250 ms", "1.20 s", "80 Hz", "3.15 kHz", "4.0:1", "0.71", "35 %".
pub(super) fn readout(unit: Unit, value: f32) -> SharedString {
    match unit {
        Unit::Decibels => {
            let tenths = (value * 10.0).round();
            if tenths == 0.0 {
                SharedString::new_static("0.0 dB")
            } else if tenths > 0.0 {
                format!("+{:.1} dB", tenths / 10.0).into()
            } else {
                format!("{:.1} dB", tenths / 10.0).into()
            }
        }
        Unit::Milliseconds if value < 10.0 => format!("{value:.1} ms").into(),
        Unit::Milliseconds if value < 1000.0 => format!("{value:.0} ms").into(),
        Unit::Milliseconds => format!("{:.2} s", value / 1000.0).into(),
        Unit::Hertz if value < 1000.0 => format!("{value:.0} Hz").into(),
        Unit::Hertz if value < 10_000.0 => format!("{:.2} kHz", value / 1000.0).into(),
        Unit::Hertz => format!("{:.1} kHz", value / 1000.0).into(),
        Unit::Ratio => format!("{value:.1}:1").into(),
        Unit::Q => format!("{value:.2}").into(),
        Unit::Share => format!("{:.0} %", value * 100.0).into(),
    }
}

/// The value a key moves `parameter` to, or `None` for keys its control
/// does not take. Up and Right move a hundredth of the control, Down and
/// Left back, the Page keys a tenth, Home to the start of the range and
/// End to its end.
pub(super) fn step_for_key(parameter: &Parameter, key: &str) -> Option<f32> {
    match key {
        "up" | "right" => Some(parameter.stepped(1)),
        "down" | "left" => Some(parameter.stepped(-1)),
        "pageup" => Some(parameter.stepped(10)),
        "pagedown" => Some(parameter.stepped(-10)),
        "home" => Some(*parameter.range.start()),
        "end" => Some(*parameter.range.end()),
        _ => None,
    }
}

/// One control of an effect.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct ParameterRow {
    /// The parameter, with its value.
    pub(super) parameter: Parameter,
    /// Its label, such as "Threshold" or "Band 2 frequency".
    pub(super) name: SharedString,
    /// Its value as read, such as "-18.0 dB".
    pub(super) readout: SharedString,
    /// What a screen reader says of the control, such as "Compressor
    /// threshold".
    pub(super) spoken: SharedString,
    /// Where the value sits on the control, `0..=1`.
    pub(super) position: f32,
}

impl ParameterRow {
    fn new(title: &str, parameter: Parameter) -> Self {
        let key = parameter_key(parameter.id);
        // "Q" stays a capital inside a phrase.
        let lowered = if key == Key::FxQ {
            say(key).to_owned()
        } else {
            say(key).to_lowercase()
        };
        let (name, spoken): (SharedString, SharedString) = match parameter.id {
            ParameterId::EqFrequency(band) | ParameterId::EqQ(band) | ParameterId::EqGain(band) => {
                let band = (band + 1).to_string();
                (
                    say_with(Key::FxBandName, &[("band", &band), ("name", &lowered)]).into(),
                    say_with(
                        Key::FxBandSpoken,
                        &[("effect", title), ("band", &band), ("name", &lowered)],
                    )
                    .into(),
                )
            }
            _ => (
                SharedString::new_static(say(key)),
                say_with(Key::FxSpoken, &[("effect", title), ("name", &lowered)]).into(),
            ),
        };
        Self {
            spoken,
            readout: readout(parameter.unit, parameter.value),
            position: parameter.position(),
            name,
            parameter,
        }
    }
}

/// One effect of the chain.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct EffectRow {
    /// The effect as the routing holds it.
    pub(super) effect: Effect,
    /// Its title, such as Key::FxCompressor.
    pub(super) title: SharedString,
    /// What its plugin does or why it does nothing, for one made by a
    /// plugin.
    pub(super) note: Option<SharedString>,
    /// What a screen reader calls it: its title, numbered when the
    /// chain has more than one ("Compressor 2").
    pub(super) name: SharedString,
    /// Whether it is bypassed.
    pub(super) bypass: bool,
    /// What a screen reader says of the bypass button.
    pub(super) bypass_spoken: SharedString,
    /// The slot's wet share, `0..=1`.
    pub(super) mix: f32,
    /// Its readout, such as "100 %".
    pub(super) mix_readout: SharedString,
    /// What a screen reader says of the mix control.
    pub(super) mix_spoken: SharedString,
    /// Of the button that moves it one place earlier.
    pub(super) earlier_spoken: SharedString,
    /// Of the button that moves it one place later.
    pub(super) later_spoken: SharedString,
    /// Of the button that takes it out.
    pub(super) remove_spoken: SharedString,
    /// One control per parameter.
    pub(super) parameters: Vec<ParameterRow>,
}

/// The rows of `chain`, in processing order. Effects of the same kind
/// are numbered in what a screen reader says ("Compressor 2"), so that
/// two of them can be told apart. `plugins` are the plugins that make an
/// effect, once read.
pub(super) fn rows(chain: &EffectChain, plugins: Option<&[PluginSoundSource]>) -> Vec<EffectRow> {
    let title = |effect: &Effect| {
        plugin_effects::name(effect, plugins)
            .unwrap_or_else(|| SharedString::new_static(title(effect)))
    };
    chain
        .slots
        .iter()
        .enumerate()
        .map(|(index, slot)| {
            let base = title(&slot.effect);
            let same_before = chain.slots[..index]
                .iter()
                .filter(|other| title(&other.effect) == base)
                .count();
            let same = chain
                .slots
                .iter()
                .filter(|other| title(&other.effect) == base)
                .count();
            let spoken = if same > 1 {
                format!("{base} {}", same_before + 1)
            } else {
                base.to_string()
            };
            let of = |key| SharedString::from(say_with(key, &[("effect", &spoken)]));
            EffectRow {
                effect: slot.effect,
                title: base,
                note: plugin_effects::words(&slot.effect, plugins),
                name: spoken.clone().into(),
                bypass: slot.bypass,
                bypass_spoken: of(Key::FxBypassName),
                mix: slot.mix,
                mix_readout: readout(Unit::Share, slot.mix),
                mix_spoken: of(Key::FxMixName),
                earlier_spoken: of(Key::FxEarlierName),
                later_spoken: of(Key::FxLaterName),
                remove_spoken: of(Key::FxRemoveName),
                parameters: slot
                    .effect
                    .parameters()
                    .into_iter()
                    .map(|parameter| ParameterRow::new(&spoken, parameter))
                    .collect(),
            }
        })
        .collect()
}

/// Every kind of effect, in the order the add menu lists them.
pub(super) const KINDS: [EffectKind; 7] = [
    EffectKind::Eq,
    EffectKind::Compressor,
    EffectKind::Limiter,
    EffectKind::Gate,
    EffectKind::Delay,
    EffectKind::Reverb,
    EffectKind::Denoise,
];

/// The title of an effect of `kind` as added: its default settings.
pub(super) fn kind_title(kind: EffectKind) -> &'static str {
    title(&Effect::default_of(kind))
}

/// The responses an EQ band can have, with their labels.
const FILTERS: [(FilterKind, Key); 5] = [
    (FilterKind::LowPass, Key::FxLowPass),
    (FilterKind::HighPass, Key::FxHighPass),
    (FilterKind::LowShelf, Key::FxLowShelf),
    (FilterKind::HighShelf, Key::FxHighShelf),
    (FilterKind::Peaking, Key::FxBell),
];

/// A band of `kind` turned on from off: its corner or centre where that
/// response is most often used, a Q of 0.71 and no gain.
fn new_band(kind: FilterKind) -> EqBand {
    let frequency_hz = match kind {
        FilterKind::LowPass => 12_000.0,
        FilterKind::HighPass => 80.0,
        FilterKind::LowShelf => 150.0,
        FilterKind::HighShelf => 8_000.0,
        FilterKind::Peaking => 1_000.0,
    };
    EqBand {
        kind,
        frequency_hz,
        q: 0.707,
        gain_db: 0.0,
    }
}

/// One option of a choice: its label, whether it is the current one, and
/// the effect once it is chosen.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct ChoiceOption {
    /// Its label, such as Key::FxBell.
    pub(super) label: &'static str,
    /// What a screen reader says of it, such as "EQ band 2 response:
    /// Bell".
    pub(super) spoken: SharedString,
    /// Whether the effect has it now.
    pub(super) selected: bool,
    /// The effect with this option chosen.
    pub(super) effect: Effect,
}

/// A setting of an effect that is not a value on a scale: the response
/// of an EQ band, a compressor's detector, a gate's mode.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct ChoiceRow {
    /// Its label, such as "Band 2".
    pub(super) name: SharedString,
    /// What a screen reader says of the group, such as "EQ band 2
    /// response".
    pub(super) spoken: SharedString,
    pub(super) options: Vec<ChoiceOption>,
}

/// The choices of `effect`, named after `spoken` (Key::FxEq, "Compressor
/// 2"). An EQ lists its bands in use and the first one that is not, so
/// that a band can be turned on.
pub(super) fn choices(effect: &Effect, spoken: &str) -> Vec<ChoiceRow> {
    let option_of = |group: &str, option: &str| {
        SharedString::from(say_with(
            Key::FxOption,
            &[("group", group), ("option", option)],
        ))
    };
    match effect {
        Effect::Eq(settings) => {
            let free = settings.bands.iter().position(Option::is_none);
            (0..EQ_BANDS)
                .filter(|&band| settings.bands[band].is_some() || Some(band) == free)
                .map(|band| {
                    let current = settings.bands[band];
                    let with = |next: Option<EqBand>| {
                        let mut settings = *settings;
                        settings.bands[band] = next;
                        Effect::Eq(settings)
                    };
                    let number = (band + 1).to_string();
                    let group = say_with(
                        Key::FxBandResponse,
                        &[("effect", spoken), ("band", &number)],
                    );
                    let mut options = vec![ChoiceOption {
                        label: say(Key::FxOff),
                        spoken: option_of(&group, say(Key::FxOff)),
                        selected: current.is_none(),
                        effect: with(None),
                    }];
                    options.extend(FILTERS.iter().map(|&(kind, label)| ChoiceOption {
                        label: say(label),
                        spoken: option_of(&group, say(label)),
                        selected: current.is_some_and(|b| b.kind == kind),
                        effect: with(Some(
                            current.map_or_else(|| new_band(kind), |b| EqBand { kind, ..b }),
                        )),
                    }));
                    ChoiceRow {
                        name: say_with(Key::FxBand, &[("band", &number)]).into(),
                        spoken: group.into(),
                        options,
                    }
                })
                .collect()
        }
        Effect::Compressor(settings) => {
            let group = say_with(Key::FxDetectorOf, &[("effect", spoken)]);
            let option = |label: &'static str, detector| ChoiceOption {
                label,
                spoken: option_of(&group, label),
                selected: settings.detector == detector,
                effect: Effect::Compressor(CompressorSettings {
                    detector,
                    ..*settings
                }),
            };
            vec![ChoiceRow {
                name: SharedString::new_static(say(Key::FxDetector)),
                spoken: group.clone().into(),
                options: vec![
                    option(say(Key::FxPeak), Detector::Peak),
                    option(say(Key::FxRms), Detector::Rms),
                ],
            }]
        }
        Effect::Gate(settings) => {
            let ratio = match settings.mode {
                GateMode::Expander { ratio } => ratio,
                GateMode::Gate => 2.0,
            };
            let group = say_with(Key::FxModeOf, &[("effect", spoken)]);
            let option = |label: &'static str, mode| ChoiceOption {
                label,
                spoken: option_of(&group, label),
                selected: settings.mode == mode,
                effect: Effect::Gate(GateSettings { mode, ..*settings }),
            };
            vec![ChoiceRow {
                name: SharedString::new_static(say(Key::FxMode)),
                spoken: group.clone().into(),
                options: vec![
                    option(say(Key::FxGate), GateMode::Gate),
                    option(say(Key::FxExpander), GateMode::Expander { ratio }),
                ],
            }]
        }
        Effect::Limiter(_)
        | Effect::Delay(_)
        | Effect::Reverb(_)
        | Effect::Denoise(_)
        | Effect::Plugin(_) => Vec::new(),
    }
}

/// A control on a scale in the editor: the wet/dry mix of a slot, or a
/// parameter of its effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Control {
    /// The wet/dry mix of slot `0`.
    Mix(usize),
    /// A parameter of the effect in slot `0`.
    Parameter(usize, ParameterId),
}

impl Control {
    /// The slot it belongs to.
    pub(super) fn slot(self) -> usize {
        match self {
            Self::Mix(slot) | Self::Parameter(slot, _) => slot,
        }
    }
}

/// One change of a chain, as the editor sends it to the routing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum EffectEdit {
    /// New settings for the effect in a slot, of the same kind.
    Set { index: usize, effect: Effect },
    /// A slot's wet share.
    Mix { index: usize, mix: f32 },
    /// A slot's bypass.
    Bypass { index: usize, bypass: bool },
    /// An effect of this kind at the end of the chain.
    Add(EffectKind),
    /// The slot taken out.
    Remove(usize),
    /// A slot moved to another place.
    Move { from: usize, to: usize },
}

impl EffectEdit {
    /// Apply the edit to `chain`, as the routing will.
    pub(super) fn apply(self, chain: &mut EffectChain) -> Result<(), EffectError> {
        match self {
            Self::Set { index, effect } => chain.set_effect(index, effect),
            Self::Mix { index, mix } => chain.set_mix(index, mix),
            Self::Bypass { index, bypass } => chain.set_bypass(index, bypass),
            Self::Add(kind) => chain.insert(None, EffectSlot::new(Effect::default_of(kind))),
            Self::Remove(index) => chain.remove(index).map(|_| ()),
            Self::Move { from, to } => chain.move_effect(from, to),
        }
    }

    /// Whether this edit makes `earlier` needless: both set the same
    /// slot's settings, or both its mix. Only those values are folded:
    /// an edit that changes which slot is where goes in order.
    fn replaces(&self, earlier: &Self) -> bool {
        match (self, earlier) {
            (Self::Set { index: a, .. }, Self::Set { index: b, .. })
            | (Self::Mix { index: a, .. }, Self::Mix { index: b, .. }) => a == b,
            _ => false,
        }
    }
}

/// What the editor sends to the routing, in order: a change of the
/// chain, or an effect preset to apply, save or delete. Saving reads the
/// chain the routing holds, so it waits for the changes before it.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Job {
    /// A change of the chain.
    Edit(EffectEdit),
    /// The preset's chain in place of the node's.
    Apply(EffectPresetId),
    /// The node's chain saved under this name.
    Save(String),
    /// The preset deleted.
    Delete(EffectPresetId),
    /// The preset renamed.
    Rename(EffectPresetId, String),
    /// The factory preset of this index in place of the node's chain.
    ApplyFactory(usize),
    /// A preset read from a file, added to the list.
    Import(Box<EffectPreset>),
}

/// The jobs of the editor on their way to the routing, in order, one with
/// the service at a time. A value edit of the gesture of the last one
/// waiting, on the same slot, replaces it: the latest value wins, as on
/// the strips.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct EffectQueue {
    /// A job is with the service.
    pub(super) in_flight: bool,
    pending: VecDeque<(NodeRef, Job, Option<EditGesture>)>,
}

impl EffectQueue {
    /// Whether a job is in flight or waiting.
    pub(super) fn busy(&self) -> bool {
        self.in_flight || !self.pending.is_empty()
    }

    /// Queue `job` for the chain of `node`, under `gesture`.
    pub(super) fn push(&mut self, node: NodeRef, job: Job, gesture: Option<EditGesture>) {
        if let (Some(_), Job::Edit(edit)) = (gesture, &job) {
            if let Some((last_node, Job::Edit(last), last_gesture)) = self.pending.back_mut() {
                if *last_node == node && *last_gesture == gesture && edit.replaces(last) {
                    *last = *edit;
                    return;
                }
            }
        }
        self.pending.push_back((node, job, gesture));
    }

    /// The next job to send.
    pub(super) fn next(&mut self) -> Option<(NodeRef, Job, Option<EditGesture>)> {
        self.pending.pop_front()
    }

    /// Drop every waiting job, after one failed.
    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }
}

/// A saved effect preset as the editor lists it.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct PresetRow {
    pub(super) id: EffectPresetId,
    /// Its name.
    pub(super) name: SharedString,
    /// Its chain, shown at once when it is applied.
    pub(super) chain: EffectChain,
    /// What a screen reader says of its Apply button.
    pub(super) apply_spoken: SharedString,
    /// Of its Rename button.
    pub(super) rename_spoken: SharedString,
    /// Of its Export button.
    pub(super) export_spoken: SharedString,
    /// Of its Delete button.
    pub(super) delete_spoken: SharedString,
    /// Of its Delete button once pressed, waiting for a second press.
    pub(super) confirm_spoken: SharedString,
}

/// The rows of `presets`, in the user's order.
pub(super) fn preset_rows(presets: &[EffectPreset]) -> Vec<PresetRow> {
    presets
        .iter()
        .map(|preset| PresetRow::new(preset.id, preset.name.clone().into(), preset.chain.clone()))
        .collect()
}

impl PresetRow {
    /// The row of the preset `id`, in the language of the moment.
    fn new(id: EffectPresetId, name: SharedString, chain: EffectChain) -> Self {
        let named = |key| SharedString::from(say_with(key, &[("name", &name)]));
        Self {
            apply_spoken: named(Key::FxApplyPreset),
            rename_spoken: named(Key::FxRenamePreset),
            export_spoken: named(Key::FxExportPreset),
            delete_spoken: named(Key::FxDeletePreset),
            confirm_spoken: named(Key::FxDeletePresetAgain),
            id,
            name,
            chain,
        }
    }
}

/// The name of the preset Open Record ships as `name`, in the language of
/// the moment.
fn factory_name(name: &'static str) -> &'static str {
    match name {
        "Voice" => say(Key::FxVoice),
        "Voice in a noisy room" => say(Key::FxVoiceNoisy),
        "Even levels" => say(Key::FxEvenLevels),
        "No clipping" => say(Key::FxNoClipping),
        other => other,
    }
}

/// A preset Open Record ships with, as listed.
#[derive(Debug, Clone)]
pub(super) struct FactoryRow {
    /// Its name.
    pub(super) name: SharedString,
    /// Its chain, shown at once when it is applied.
    pub(super) chain: EffectChain,
    /// What a screen reader says of its Apply button.
    pub(super) apply_spoken: SharedString,
}

/// The rows of the factory presets, in the order they ship.
pub(super) fn factory_rows() -> Vec<FactoryRow> {
    factory_effect_presets()
        .into_iter()
        .map(|preset| {
            let name = factory_name(preset.name);
            FactoryRow {
                name: name.into(),
                chain: preset.chain,
                apply_spoken: say_with(Key::FxApplyFactory, &[("name", name)]).into(),
            }
        })
        .collect()
}

/// The field a preset is named in, while it is shown: a new preset's,
/// or the new name of a saved one.
pub(super) struct PresetField {
    pub(super) input: Entity<crate::components::TextInput>,
    /// The preset being renamed; `None` for a new one.
    pub(super) renaming: Option<EffectPresetId>,
    /// Why the name typed was refused, until it changes.
    pub(super) error: Option<Key>,
    pub(super) _subscriptions: Vec<Subscription>,
}

impl std::fmt::Debug for PresetField {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PresetField")
            .field("error", &self.error)
            .finish_non_exhaustive()
    }
}

/// What the presets say when there are none.
pub(super) const NO_PRESETS: Key = Key::FxNoPresets;

/// Why a name is refused.
pub(super) const BAD_NAME: Key = Key::FxBadName;

/// The value control `control` stands for, as a parameter: a slot's mix
/// is a share from 0 to 1.
fn mix_parameter(mix: f32) -> Parameter {
    Parameter {
        id: ParameterId::Mix,
        name: say(Key::FxMix),
        unit: Unit::Share,
        range: 0.0..=1.0,
        scale: Scale::Linear,
        rebuilds: false,
        value: mix,
    }
}

/// A Tab stop of the editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Stop {
    /// The button that opens the list of effects to add.
    Add,
    /// The button that closes the editor.
    Close,
    /// An effect of the list of effects to add.
    Kind(EffectKind),
    /// The bypass button of a slot.
    Bypass(usize),
    /// The button that moves a slot one place earlier.
    Earlier(usize),
    /// The button that moves a slot one place later.
    Later(usize),
    /// The button that takes a slot out.
    Remove(usize),
    /// A control on a scale.
    Control(Control),
    /// Option `2` of choice `1` of slot `0`.
    Choice(usize, usize, usize),
    /// The button that shows the effect presets.
    Presets,
    /// The button that starts naming a new preset.
    SaveStart,
    /// The button that saves the preset named.
    Save,
    /// The button that stops naming it.
    SaveCancel,
    /// The button that applies preset `0` of the list.
    Apply(usize),
    /// The button that renames preset `0` of the list.
    Rename(usize),
    /// The button that writes preset `0` of the list to a file.
    Export(usize),
    /// The button that reads a preset from a file.
    Import,
    /// The button that deletes preset `0` of the list.
    Delete(usize),
    /// The button that applies factory preset `0`.
    ApplyFactory(usize),
}

/// Where a control was laid out in the last frame, for a press: a press
/// event carries the pointer, not the bounds.
pub(super) type Track = Rc<Cell<Option<Bounds<Pixels>>>>;

/// The effects editor of one node: what it shows, and what it keeps
/// between frames.
#[derive(Debug)]
pub(super) struct EffectsEditor {
    /// The node whose chain it edits.
    pub(super) node: NodeRef,
    /// Its name, such as "Mic".
    name: String,
    /// "Effects of Mic".
    pub(super) heading: SharedString,
    /// "Mic has no effects. Add one to process its sound."
    pub(super) empty: SharedString,
    /// The chain as shown: the routing's, with the user's changes that
    /// are on their way.
    pub(super) chain: EffectChain,
    pub(super) rows: Vec<EffectRow>,
    /// The choices of each slot.
    pub(super) choices: Vec<Vec<ChoiceRow>>,
    /// Whether the list of effects to add is open.
    pub(super) adding: bool,
    /// The plugins that make an effect; `None` until read.
    pub(super) plugins: Option<Vec<PluginSoundSource>>,
    /// Reads them while the editor is open.
    pub(super) watch: Option<Task<()>>,
    /// Whether the effect presets are shown.
    pub(super) presets_open: bool,
    /// The saved effect presets; `None` until read.
    pub(super) presets: Option<Vec<PresetRow>>,
    /// The presets Open Record ships with.
    pub(super) factory: Vec<FactoryRow>,
    /// The field a new preset is being named in.
    pub(super) naming: Option<PresetField>,
    /// The preset whose Delete button was pressed once.
    pub(super) deleting: Option<EffectPresetId>,
    /// The name a new preset is offered, such as "Mic effects".
    pub(super) preset_name: SharedString,
    /// The control the last value edits came from, and their gesture.
    pub(super) gesture: Option<(Control, EditGesture)>,
    /// A value of a parameter that rebuilds the effect, shown and sent
    /// when the pointer or the key is released.
    pub(super) deferred: Option<EffectEdit>,
    /// The Tab stops, kept across changes of the chain.
    pub(super) focus: HashMap<Stop, FocusHandle>,
    /// Where each control was laid out.
    pub(super) tracks: HashMap<Control, Track>,
}

impl EffectsEditor {
    /// The editor of the chain of `node`, named `name`.
    pub(super) fn new(node: NodeRef, name: &str, chain: EffectChain) -> Self {
        let mut editor = Self {
            node,
            name: String::new(),
            heading: SharedString::default(),
            empty: SharedString::default(),
            chain: EffectChain::default(),
            rows: Vec::new(),
            choices: Vec::new(),
            adding: false,
            plugins: None,
            watch: None,
            presets_open: false,
            presets: None,
            factory: factory_rows(),
            naming: None,
            deleting: None,
            preset_name: SharedString::default(),
            gesture: None,
            deferred: None,
            focus: HashMap::new(),
            tracks: HashMap::new(),
        };
        editor.rename(name);
        editor.show(chain);
        editor
    }

    /// Name the node `name` in the texts.
    pub(super) fn rename(&mut self, name: &str) {
        let named = |key| SharedString::from(say_with(key, &[("name", name)]));
        self.heading = named(Key::FxHeading);
        self.empty = named(Key::FxNone);
        self.preset_name = named(Key::FxPresetName);
        name.clone_into(&mut self.name);
    }

    /// Say every text again in the language of the moment.
    pub(super) fn reword(&mut self) {
        let name = std::mem::take(&mut self.name);
        self.rename(&name);
        self.rows.clear();
        self.show(self.chain.clone());
        self.factory = factory_rows();
        for row in self.presets.iter_mut().flatten() {
            *row = PresetRow::new(row.id, row.name.clone(), row.chain.clone());
        }
    }

    /// Show `chain`, and rebuild what depends on it.
    pub(super) fn show(&mut self, chain: EffectChain) {
        if chain == self.chain && !self.rows.is_empty() {
            return;
        }
        self.rows = rows(&chain, self.plugins.as_deref());
        self.choices = self
            .rows
            .iter()
            .map(|row| choices(&row.effect, &row.name))
            .collect();
        self.chain = chain;
    }

    /// Know `plugins` as the ones that make an effect. Whether that
    /// changed anything.
    pub(super) fn set_plugins(&mut self, plugins: Vec<PluginSoundSource>) -> bool {
        if self.plugins.as_ref() == Some(&plugins) {
            return false;
        }
        self.plugins = Some(plugins);
        self.rows.clear();
        self.show(self.chain.clone());
        true
    }

    /// List `presets`, and forget a Delete pressed on one that is gone.
    pub(super) fn set_presets(&mut self, presets: &[EffectPreset]) {
        if self
            .deleting
            .is_some_and(|id| !presets.iter().any(|p| p.id == id))
        {
            self.deleting = None;
        }
        self.presets = Some(preset_rows(presets));
    }

    /// Whether the chain holds as many effects as it may.
    pub(super) fn full(&self) -> bool {
        self.chain.slots.len() >= MAX_CHAIN_EFFECTS
    }

    /// Every Tab stop of what is shown, in Tab order.
    pub(super) fn stops(&self) -> Vec<Stop> {
        let mut stops = vec![Stop::Add, Stop::Presets, Stop::Close];
        if self.adding {
            stops.extend(KINDS.iter().map(|&kind| Stop::Kind(kind)));
            let made = plugin_effects::offered(self.plugins.as_deref()).into_iter();
            stops.extend(made.map(|(plugin, _)| Stop::Kind(EffectKind::Plugin(plugin))));
        }
        if self.presets_open {
            if self.naming.is_some() {
                stops.extend([Stop::Save, Stop::SaveCancel]);
            } else {
                stops.extend([Stop::SaveStart, Stop::Import]);
            }
            let count = self.presets.as_ref().map_or(0, Vec::len);
            for index in 0..count {
                stops.extend([
                    Stop::Apply(index),
                    Stop::Rename(index),
                    Stop::Export(index),
                    Stop::Delete(index),
                ]);
            }
            stops.extend((0..self.factory.len()).map(Stop::ApplyFactory));
        }
        for (slot, row) in self.rows.iter().enumerate() {
            stops.extend([
                Stop::Bypass(slot),
                Stop::Earlier(slot),
                Stop::Later(slot),
                Stop::Remove(slot),
            ]);
            for (choice, row) in self.choices[slot].iter().enumerate() {
                stops.extend(
                    (0..row.options.len()).map(|option| Stop::Choice(slot, choice, option)),
                );
            }
            stops.push(Stop::Control(Control::Mix(slot)));
            stops.extend(
                row.parameters
                    .iter()
                    .map(|p| Stop::Control(Control::Parameter(slot, p.parameter.id))),
            );
        }
        stops
    }

    /// Give every stop shown a focus handle and every control a track,
    /// keeping those it had, and drop the others.
    pub(super) fn keep_stops(&mut self, cx: &mut App) {
        let stops = self.stops();
        self.focus.retain(|stop, _| stops.contains(stop));
        self.tracks
            .retain(|control, _| stops.contains(&Stop::Control(*control)));
        for stop in stops {
            self.focus
                .entry(stop)
                .or_insert_with(|| cx.focus_handle().tab_stop(true));
            if let Stop::Control(control) = stop {
                self.tracks
                    .entry(control)
                    .or_insert_with(|| Rc::new(Cell::new(None)));
            }
        }
    }

    /// The value behind `control`, as a parameter.
    pub(super) fn parameter(&self, control: Control) -> Option<Parameter> {
        let row = self.rows.get(control.slot())?;
        match control {
            Control::Mix(_) => Some(mix_parameter(row.mix)),
            Control::Parameter(_, id) => row
                .parameters
                .iter()
                .find(|p| p.parameter.id == id)
                .map(|p| p.parameter.clone()),
        }
    }

    /// Whether changing `control` rebuilds the effect in the engine, so
    /// that it is sent only when released.
    pub(super) fn rebuilds(&self, control: Control) -> bool {
        self.parameter(control).is_some_and(|p| p.rebuilds)
    }

    /// The edit that sets `control` to `value`. A delay's time follows its
    /// longest time down, which the routing would otherwise refuse.
    pub(super) fn edit_to(&self, control: Control, value: f32) -> Option<EffectEdit> {
        let slot = control.slot();
        let row = self.rows.get(slot)?;
        match control {
            Control::Mix(_) => Some(EffectEdit::Mix {
                index: slot,
                mix: value.clamp(0.0, 1.0),
            }),
            Control::Parameter(_, id) => {
                let mut effect = row.effect.with_parameter(id, value)?;
                if let Effect::Delay(delay) = &mut effect {
                    delay.time_ms = delay.time_ms.min(delay.max_time_ms);
                }
                Some(EffectEdit::Set {
                    index: slot,
                    effect,
                })
            }
        }
    }

    /// The edit of `control` at `position` of its travel.
    pub(super) fn edit_at(&self, control: Control, position: f32) -> Option<EffectEdit> {
        let value = self.parameter(control)?.value_at(position);
        self.edit_to(control, value)
    }

    /// The edit a key makes on `control`, or `None` for keys it does not
    /// take.
    pub(super) fn edit_for_key(&self, control: Control, key: &str) -> Option<EffectEdit> {
        let value = step_for_key(&self.parameter(control)?, key)?;
        self.edit_to(control, value)
    }

    /// The edit that puts `control` back to where a new effect has it: a
    /// fully wet mix, or the parameter's default. EQ bands have no
    /// default to go back to.
    pub(super) fn reset(&self, control: Control) -> Option<EffectEdit> {
        let value = match control {
            Control::Mix(_) => 1.0,
            Control::Parameter(slot, id) => {
                Effect::default_of(self.rows.get(slot)?.effect.kind())
                    .parameters()
                    .into_iter()
                    .find(|p| p.id == id)?
                    .value
            }
        };
        self.edit_to(control, value)
    }

    /// The edit that picks option `option` of choice `choice` of `slot`.
    pub(super) fn choose(&self, slot: usize, choice: usize, option: usize) -> Option<EffectEdit> {
        let option = self.choices.get(slot)?.get(choice)?.options.get(option)?;
        (!option.selected).then_some(EffectEdit::Set {
            index: slot,
            effect: option.effect,
        })
    }
}

#[cfg(test)]
mod tests {
    use openrecord_domain::audio_routing::{
        EffectKind, EqBand, EqSettings, FilterKind, GateSettings,
    };

    use super::*;

    fn text(value: &SharedString) -> String {
        value.to_string()
    }

    #[test]
    fn readouts_name_the_unit_at_a_useful_precision() {
        let cases = [
            (Unit::Decibels, -18.0, "-18.0 dB"),
            (Unit::Decibels, 2.5, "+2.5 dB"),
            (Unit::Decibels, -0.01, "0.0 dB"),
            (Unit::Milliseconds, 5.0, "5.0 ms"),
            (Unit::Milliseconds, 250.0, "250 ms"),
            (Unit::Milliseconds, 1200.0, "1.20 s"),
            (Unit::Hertz, 80.0, "80 Hz"),
            (Unit::Hertz, 3150.0, "3.15 kHz"),
            (Unit::Hertz, 12_500.0, "12.5 kHz"),
            (Unit::Ratio, 4.0, "4.0:1"),
            (Unit::Q, 0.707, "0.71"),
            (Unit::Share, 0.35, "35 %"),
        ];
        for (unit, value, expected) in cases {
            assert_eq!(text(&readout(unit, value)), expected, "{unit:?} {value}");
        }
    }

    #[test]
    fn keys_move_hundredths_tenths_and_to_the_ends() {
        let compressor = Effect::default_of(EffectKind::Compressor);
        let threshold = compressor
            .parameters()
            .into_iter()
            .find(|p| p.id == ParameterId::Threshold)
            .unwrap();
        // -80 to 0 dB: a hundredth is 0.8 dB.
        let up = step_for_key(&threshold, "up").unwrap();
        assert!((up - (threshold.value + 0.8)).abs() < 1e-3, "{up}");
        let page = step_for_key(&threshold, "pagedown").unwrap();
        assert!((page - (threshold.value - 8.0)).abs() < 1e-3, "{page}");
        assert_eq!(step_for_key(&threshold, "home"), Some(-80.0));
        assert_eq!(step_for_key(&threshold, "end"), Some(0.0));
        assert_eq!(step_for_key(&threshold, "a"), None);
        assert_eq!(step_for_key(&threshold, "tab"), None);
    }

    #[test]
    fn rows_name_each_control_and_number_effects_of_one_kind() {
        let mut eq = EqSettings::default();
        eq.bands[1] = Some(EqBand {
            kind: FilterKind::Peaking,
            frequency_hz: 3000.0,
            q: 1.0,
            gain_db: 2.5,
        });
        let expander = Effect::Gate(GateSettings {
            mode: GateMode::Expander { ratio: 2.0 },
            ..GateSettings::default()
        });
        let compressor = Effect::default_of(EffectKind::Compressor);
        let mut chain = EffectChain::of(&[Effect::Eq(eq), compressor, expander, compressor]);
        chain.slots[1].bypass = true;
        chain.slots[3].mix = 0.5;
        let rows = rows(&chain, None);

        let titles: Vec<String> = rows.iter().map(|row| text(&row.title)).collect();
        assert_eq!(titles, ["EQ", "Compressor", "Expander", "Compressor"]);
        let names: Vec<String> = rows[0].parameters.iter().map(|p| text(&p.name)).collect();
        assert_eq!(names, ["Band 2 frequency", "Band 2 Q", "Band 2 gain"]);
        assert_eq!(text(&rows[0].parameters[0].readout), "3.00 kHz");
        assert_eq!(text(&rows[0].parameters[0].spoken), "EQ band 2 frequency");

        assert!(rows[1].bypass);
        assert_eq!(text(&rows[1].bypass_spoken), "Bypass Compressor 1");
        assert_eq!(text(&rows[3].mix_spoken), "Wet and dry mix of Compressor 2");
        assert_eq!(text(&rows[3].mix_readout), "50 %");
        assert_eq!(
            text(&rows[3].parameters[0].spoken),
            "Compressor 2 threshold"
        );
        assert_eq!(text(&rows[2].bypass_spoken), "Bypass Expander");
        // Every control sits where its value is.
        for row in &rows {
            for control in &row.parameters {
                assert!((control.position - control.parameter.position()).abs() < f32::EPSILON);
            }
        }
    }

    fn node() -> NodeRef {
        NodeRef::Bus(openrecord_domain::audio_routing::BusId::from_raw(1))
    }

    #[test]
    fn the_queue_folds_the_values_of_one_gesture_and_keeps_moves_in_order() {
        let compressor = |ratio| {
            Effect::Compressor(CompressorSettings {
                ratio,
                ..CompressorSettings::default()
            })
        };
        let set = |index, ratio| EffectEdit::Set {
            index,
            effect: compressor(ratio),
        };
        let drag = Some(EditGesture(1));
        let mut queue = EffectQueue {
            in_flight: true,
            ..EffectQueue::default()
        };
        queue.push(node(), Job::Edit(set(0, 2.0)), drag);
        queue.push(node(), Job::Edit(set(0, 3.0)), drag);
        // Another slot, a move, then the same slot again: nothing folds
        // across the move.
        queue.push(node(), Job::Edit(set(1, 5.0)), drag);
        queue.push(node(), Job::Edit(EffectEdit::Move { from: 0, to: 1 }), None);
        queue.push(node(), Job::Edit(set(0, 4.0)), drag);
        queue.push(node(), Job::Edit(set(0, 6.0)), Some(EditGesture(2)));
        let order: Vec<EffectEdit> = std::iter::from_fn(|| queue.next())
            .map(|(_, job, _)| match job {
                Job::Edit(edit) => edit,
                other => panic!("an edit, not {other:?}"),
            })
            .collect();
        assert_eq!(
            order,
            [
                set(0, 3.0),
                set(1, 5.0),
                EffectEdit::Move { from: 0, to: 1 },
                set(0, 4.0),
                set(0, 6.0),
            ]
        );
        // Bypass toggles never fold, even under a gesture.
        let mut queue = EffectQueue::default();
        let bypass = |bypass| EffectEdit::Bypass { index: 0, bypass };
        queue.push(node(), Job::Edit(bypass(true)), drag);
        queue.push(node(), Job::Edit(bypass(false)), drag);
        assert!(queue.busy());
        assert_eq!(std::iter::from_fn(|| queue.next()).count(), 2);
        queue.clear();
        assert!(!queue.busy());
    }

    #[test]
    fn the_editor_maps_controls_to_edits_the_routing_accepts() {
        let chain = EffectChain::of(&[
            Effect::default_of(EffectKind::Compressor),
            Effect::default_of(EffectKind::Delay),
            Effect::default_of(EffectKind::Limiter),
        ]);
        let mut editor = EffectsEditor::new(node(), "Mic", chain.clone());
        assert_eq!(text(&editor.heading), "Effects of Mic");
        assert_eq!(editor.rows.len(), 3);

        // The far end of the threshold is 0 dB; a reset goes back to the
        // default.
        let threshold = Control::Parameter(0, ParameterId::Threshold);
        let Some(EffectEdit::Set { effect, .. }) = editor.edit_at(threshold, 1.0) else {
            panic!("a threshold edit");
        };
        assert!(matches!(effect, Effect::Compressor(c) if c.threshold_db.abs() < f32::EPSILON));
        let mut moved = chain.clone();
        EffectEdit::Set { index: 0, effect }
            .apply(&mut moved)
            .expect("in range");
        editor.show(moved);
        let Some(EffectEdit::Set { effect, .. }) = editor.reset(threshold) else {
            panic!("a reset");
        };
        assert!(
            matches!(effect, Effect::Compressor(c) if (c.threshold_db + 18.0).abs() < f32::EPSILON)
        );

        // The mix: a share, reset to fully wet, stepped by hundredths.
        assert_eq!(
            editor.edit_at(Control::Mix(0), 0.25),
            Some(EffectEdit::Mix {
                index: 0,
                mix: 0.25
            })
        );
        assert!(matches!(
            editor.edit_for_key(Control::Mix(0), "down"),
            Some(EffectEdit::Mix { index: 0, mix }) if (mix - 0.99).abs() < 1e-6
        ));
        assert_eq!(editor.edit_for_key(Control::Mix(0), "tab"), None);

        // A delay's longest time taken under its time takes the time
        // down with it, so the routing accepts the edit.
        let max_time = Control::Parameter(1, ParameterId::MaxTime);
        let edit = editor.edit_at(max_time, 0.0).expect("a max time edit");
        let mut shrunk = editor.chain.clone();
        edit.apply(&mut shrunk).expect("the time follows");
        assert!(matches!(
            shrunk.slots[1].effect,
            Effect::Delay(d) if d.time_ms <= d.max_time_ms
        ));

        // The lookahead and the longest time rebuild the effect; the
        // threshold does not.
        assert!(editor.rebuilds(Control::Parameter(2, ParameterId::Lookahead)));
        assert!(editor.rebuilds(max_time));
        assert!(!editor.rebuilds(threshold));
        assert!(!editor.rebuilds(Control::Mix(2)));
        // A control of a slot that is not there makes no edit.
        assert_eq!(editor.edit_at(Control::Mix(9), 0.5), None);
    }

    #[test]
    fn choices_turn_eq_bands_on_and_switch_modes() {
        let mut editor = EffectsEditor::new(
            node(),
            "Mic",
            EffectChain::of(&[
                Effect::default_of(EffectKind::Eq),
                Effect::default_of(EffectKind::Gate),
            ]),
        );
        // An EQ with no band offers its first band, off.
        let bands = &editor.choices[0];
        assert_eq!(bands.len(), 1);
        assert_eq!(text(&bands[0].name), "Band 1");
        let labels: Vec<&str> = bands[0].options.iter().map(|o| o.label).collect();
        assert_eq!(
            labels,
            [
                "Off",
                "Low pass",
                "High pass",
                "Low shelf",
                "High shelf",
                "Bell"
            ]
        );
        assert!(bands[0].options[0].selected);
        assert_eq!(
            text(&bands[0].options[5].spoken),
            "EQ band 1 response: Bell"
        );
        // The current option makes no edit.
        assert_eq!(editor.choose(0, 0, 0), None);

        // A bell turns band 1 on at 1 kHz; band 2 is offered next, and
        // band 1 has its frequency, Q and gain.
        let edit = editor.choose(0, 0, 5).expect("a bell");
        let mut chain = editor.chain.clone();
        edit.apply(&mut chain).expect("in range");
        editor.show(chain);
        let names: Vec<String> = editor.choices[0].iter().map(|c| text(&c.name)).collect();
        assert_eq!(names, ["Band 1", "Band 2"]);
        assert!(editor.choices[0][0].options[5].selected);
        let ids: Vec<ParameterId> = editor.rows[0]
            .parameters
            .iter()
            .map(|p| p.parameter.id)
            .collect();
        assert_eq!(
            ids,
            [
                ParameterId::EqFrequency(0),
                ParameterId::EqQ(0),
                ParameterId::EqGain(0)
            ]
        );
        assert_eq!(text(&editor.rows[0].parameters[0].readout), "1.00 kHz");

        // A gate becomes an expander, which has a ratio and a new title.
        let edit = editor.choose(1, 0, 1).expect("an expander");
        let mut chain = editor.chain.clone();
        edit.apply(&mut chain).expect("in range");
        editor.show(chain);
        assert_eq!(text(&editor.rows[1].title), "Expander");
        assert!(editor.rows[1]
            .parameters
            .iter()
            .any(|p| p.parameter.id == ParameterId::ExpanderRatio));
    }

    #[test]
    fn every_stop_shown_is_listed_once_in_tab_order() {
        let mut editor = EffectsEditor::new(
            node(),
            "Mic",
            EffectChain::of(&[Effect::default_of(EffectKind::Compressor)]),
        );
        let stops = editor.stops();
        assert_eq!(stops[..3], [Stop::Add, Stop::Presets, Stop::Close]);
        assert_eq!(stops[3], Stop::Bypass(0));
        assert!(stops.contains(&Stop::Choice(0, 0, 1)));
        assert!(stops.contains(&Stop::Control(Control::Parameter(0, ParameterId::Makeup))));
        let unique: std::collections::HashSet<Stop> = stops.iter().copied().collect();
        assert_eq!(unique.len(), stops.len());
        editor.adding = true;
        assert!(editor.stops().contains(&Stop::Kind(EffectKind::Denoise)));

        // The presets follow the effects to add, Apply, Rename then Delete
        // per row, then Apply per built-in preset.
        editor.adding = false;
        editor.presets_open = true;
        let voice = EffectPreset {
            id: EffectPresetId::from_raw(4),
            name: "Voice".into(),
            chain: EffectChain::of(&[Effect::default_of(EffectKind::Eq)]),
        };
        editor.set_presets(std::slice::from_ref(&voice));
        let built_in = editor.factory.len();
        assert_eq!(
            editor.stops()[3..9],
            [
                Stop::SaveStart,
                Stop::Import,
                Stop::Apply(0),
                Stop::Rename(0),
                Stop::Export(0),
                Stop::Delete(0)
            ]
        );
        assert_eq!(editor.stops()[9..10], [Stop::ApplyFactory(0)]);
        assert_eq!(
            editor.stops()[8 + built_in],
            Stop::ApplyFactory(built_in - 1)
        );
        assert_eq!(editor.presets.as_ref().expect("read")[0].name, "Voice");
        // A Delete pressed on a preset that went away is forgotten.
        editor.deleting = Some(voice.id);
        editor.set_presets(&[]);
        assert_eq!(editor.deleting, None);
        assert_eq!(
            editor.stops()[3..6],
            [Stop::SaveStart, Stop::Import, Stop::ApplyFactory(0)]
        );
        assert_eq!(editor.stops()[5 + built_in], Stop::Bypass(0));
    }
}

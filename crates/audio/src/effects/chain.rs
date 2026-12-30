//! Effect chains: ordered effects with bypass and wet/dry (ADR-0071).
//!
//! An [`EffectChain`] runs its effects in order, in place. Each slot has
//!
//! - a **wet/dry mix** (`0..=1`, smoothed): the output is
//!   `dry·(1 − mix) + wet·mix`, where the dry signal is delayed by the
//!   effect's latency so the two line up (a limiter's 5 ms lookahead
//!   would otherwise comb with its own input);
//! - a **bypass**: switching it crossfades between the effect and the
//!   dry signal over [`SMOOTHING_SECONDS`]. Once faded out, the effect is
//!   not processed at all and the slot passes its input **bit for bit**,
//!   delayed by the effect's latency; switched back on, the effect is
//!   reset first, so it does not replay stale state, and faded in once
//!   its latency has passed (before that it would only give the silence
//!   its reset left in its delay lines).
//!
//! A bypassed slot keeps its latency, so the **latency of a chain**
//! ([`EffectChain::latency`]) is the sum of the latencies of all its
//! effects, bypassed or not, and does not move when a slot is bypassed:
//! a recording or a stream in sync stays in sync.
//!
//! A NaN or an infinite sample never reaches an effect: it would stay in
//! its memories (a filter's state, a delay line) until a reset, and keep
//! its output NaN. The chain turns such a sample into silence first, and
//! resets an effect that still gives one, silencing that too.
//!
//! A chain that **replaces** another on the same node fades in over it
//! ([`EffectChain::fade_in`]): the old chain keeps playing alone until
//! the new one's latency has passed, then the output crossfades to the
//! new chain over [`SMOOTHING_SECONDS`], so an edit that rebuilds a
//! chain does not click. Both chains run during the fade. A node's first
//! chain fades in the same way over the dry signal, and a removed chain
//! fades out to it ([`EffectChain::fade_out`]).
//!
//! A chain is built on the control thread from plain data
//! ([`ChainSpec`]) and prepared there; its run-time changes
//! ([`ChainEdit`]) are small `Copy` values applied by the mixer thread
//! between blocks, without allocating.

use openrecord_domain::audio_routing::PluginEffect;

use super::biquad::BandParams;
use super::compressor::{Compressor, CompressorParams};
use super::delay::{Delay, DelayParams};
use super::denoise::{Denoise, DenoiseParams};
use super::eq::{ParametricEq, MAX_BANDS};
use super::gate::{Gate, GateParams};
use super::limiter::{Limiter, LimiterParams};
use super::plugin::{PluginInsert, PluginLinks};
use super::reverb::{Reverb, ReverbParams};
use super::smooth::Smoothed;
use super::{sanitize, AudioBlockMut, Effect, ProcessSpec, SMOOTHING_SECONDS};

/// Most effects in one chain.
pub const MAX_SLOTS: usize = 16;

/// What an effect is built from. Configuration that sizes buffers (the
/// limiter's lookahead, the delay's longest time) is fixed here.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EffectConfig {
    /// A parametric EQ with up to [`MAX_BANDS`] bands.
    Eq {
        /// The bands, `None` for an unused one.
        bands: [Option<BandParams>; MAX_BANDS],
    },
    /// A compressor.
    Compressor(CompressorParams),
    /// A lookahead limiter.
    Limiter {
        /// Lookahead in ms: the latency.
        lookahead_ms: f32,
        /// Run-time parameters.
        params: LimiterParams,
    },
    /// A noise gate or downward expander.
    Gate(GateParams),
    /// A feedback delay.
    Delay {
        /// Longest time, in ms.
        max_time_ms: f32,
        /// Run-time parameters.
        params: DelayParams,
    },
    /// A reverb.
    Reverb(ReverbParams),
    /// A spectral noise suppressor.
    Denoise(DenoiseParams),
    /// Made by a plugin.
    Plugin(PluginEffect),
}

impl EffectConfig {
    /// An EQ with `bands` (the first [`MAX_BANDS`]).
    #[must_use]
    pub fn eq(bands: &[BandParams]) -> Self {
        let mut all = [None; MAX_BANDS];
        for (slot, band) in all.iter_mut().zip(bands) {
            *slot = Some(*band);
        }
        Self::Eq { bands: all }
    }

    fn build(&self, links: &PluginLinks) -> ChainEffect {
        match *self {
            Self::Eq { bands } => {
                let mut eq = ParametricEq::new();
                for (i, band) in bands.iter().enumerate() {
                    eq.set_band(i, *band);
                }
                ChainEffect::Eq(Box::new(eq))
            }
            Self::Compressor(p) => ChainEffect::Compressor(Compressor::new(p)),
            Self::Limiter {
                lookahead_ms,
                params,
            } => ChainEffect::Limiter(Limiter::new(lookahead_ms, params)),
            Self::Gate(p) => ChainEffect::Gate(Gate::new(p)),
            Self::Delay {
                max_time_ms,
                params,
            } => ChainEffect::Delay(Delay::new(max_time_ms, params)),
            Self::Reverb(p) => ChainEffect::Reverb(Reverb::new(p)),
            Self::Denoise(p) => ChainEffect::Denoise(Denoise::new(p)),
            Self::Plugin(plugin) => {
                ChainEffect::Plugin(Box::new(PluginInsert::new(plugin, links.clone())))
            }
        }
    }

    /// Fold a run-time change into the configuration, so a chain rebuilt
    /// from it starts where the running one is. `false` when the change
    /// is for another kind of effect or names no EQ band.
    pub fn apply(&mut self, params: EffectParams) -> bool {
        match (self, params) {
            (Self::Eq { bands }, EffectParams::EqBand { index, band }) => {
                bands.get_mut(index).is_some_and(|slot| {
                    *slot = band;
                    true
                })
            }
            (Self::Compressor(p), EffectParams::Compressor(new)) => {
                *p = new;
                true
            }
            (Self::Limiter { params, .. }, EffectParams::Limiter(new)) => {
                *params = new;
                true
            }
            (Self::Gate(p), EffectParams::Gate(new)) => {
                *p = new;
                true
            }
            (Self::Delay { params, .. }, EffectParams::Delay(new)) => {
                *params = new;
                true
            }
            (Self::Reverb(p), EffectParams::Reverb(new)) => {
                *p = new;
                true
            }
            (Self::Denoise(p), EffectParams::Denoise(new)) => {
                *p = new;
                true
            }
            _ => false,
        }
    }
}

/// A run-time change of one effect's parameters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EffectParams {
    /// Set or clear one EQ band.
    EqBand {
        /// Band index (`0..`[`MAX_BANDS`]).
        index: usize,
        /// The band, or `None` to switch it off.
        band: Option<BandParams>,
    },
    /// Compressor parameters.
    Compressor(CompressorParams),
    /// Limiter parameters (not the lookahead).
    Limiter(LimiterParams),
    /// Gate parameters.
    Gate(GateParams),
    /// Delay parameters (not the longest time).
    Delay(DelayParams),
    /// Reverb parameters.
    Reverb(ReverbParams),
    /// Noise suppression parameters.
    Denoise(DenoiseParams),
}

/// One slot of a [`ChainSpec`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SlotSpec {
    /// The effect.
    pub effect: EffectConfig,
    /// Whether it is bypassed.
    pub bypass: bool,
    /// Wet share of the slot's output (`0..=1`).
    pub mix: f32,
}

impl SlotSpec {
    /// `effect`, active and fully wet.
    #[must_use]
    pub fn new(effect: EffectConfig) -> Self {
        Self {
            effect,
            bypass: false,
            mix: 1.0,
        }
    }
}

/// A chain as plain data: what the control side keeps and rebuilds from.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ChainSpec {
    /// The slots, in processing order (at most [`MAX_SLOTS`]; the rest
    /// are ignored).
    pub slots: Vec<SlotSpec>,
}

impl ChainSpec {
    /// A chain of `effects`, each active and fully wet.
    #[must_use]
    pub fn of(effects: &[EffectConfig]) -> Self {
        Self {
            slots: effects.iter().copied().map(SlotSpec::new).collect(),
        }
    }

    /// Fold `edit` into the spec. `false` when it names no slot a chain
    /// runs (none, or one past [`MAX_SLOTS`]), the wrong kind of effect
    /// or no EQ band.
    pub fn apply(&mut self, edit: ChainEdit) -> bool {
        let slot = match edit {
            ChainEdit::Bypass { slot, .. }
            | ChainEdit::Mix { slot, .. }
            | ChainEdit::Params { slot, .. } => slot,
        };
        if slot >= MAX_SLOTS {
            return false;
        }
        match edit {
            ChainEdit::Bypass { slot, bypass } => self.slots.get_mut(slot).is_some_and(|s| {
                s.bypass = bypass;
                true
            }),
            ChainEdit::Mix { slot, mix } => self.slots.get_mut(slot).is_some_and(|s| {
                s.mix = sanitize(mix, 0.0, 1.0, 1.0);
                true
            }),
            ChainEdit::Params { slot, params } => self
                .slots
                .get_mut(slot)
                .is_some_and(|s| s.effect.apply(params)),
        }
    }
}

/// A run-time change of a chain, applied between two blocks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ChainEdit {
    /// Bypass a slot, or bring it back.
    Bypass {
        /// Slot index.
        slot: usize,
        /// Whether it is bypassed.
        bypass: bool,
    },
    /// Change a slot's wet share (`0..=1`).
    Mix {
        /// Slot index.
        slot: usize,
        /// Wet share.
        mix: f32,
    },
    /// Change a slot's effect parameters.
    Params {
        /// Slot index.
        slot: usize,
        /// The parameters; ignored when they are for another kind of
        /// effect.
        params: EffectParams,
    },
}

/// An effect held by a chain.
#[derive(Debug)]
pub enum ChainEffect {
    /// Parametric EQ (boxed: it holds every band's memories).
    Eq(Box<ParametricEq>),
    /// Compressor.
    Compressor(Compressor),
    /// Lookahead limiter.
    Limiter(Limiter),
    /// Gate or expander.
    Gate(Gate),
    /// Feedback delay.
    Delay(Delay),
    /// Reverb.
    Reverb(Reverb),
    /// Noise suppression.
    Denoise(Denoise),
    /// Made by a plugin.
    Plugin(Box<PluginInsert>),
}

impl ChainEffect {
    fn effect(&self) -> &dyn Effect {
        match self {
            Self::Eq(e) => &**e,
            Self::Compressor(e) => e,
            Self::Limiter(e) => e,
            Self::Gate(e) => e,
            Self::Delay(e) => e,
            Self::Reverb(e) => e,
            Self::Denoise(e) => e,
            Self::Plugin(e) => &**e,
        }
    }

    fn effect_mut(&mut self) -> &mut dyn Effect {
        match self {
            Self::Eq(e) => &mut **e,
            Self::Compressor(e) => e,
            Self::Limiter(e) => e,
            Self::Gate(e) => e,
            Self::Delay(e) => e,
            Self::Reverb(e) => e,
            Self::Denoise(e) => e,
            Self::Plugin(e) => &mut **e,
        }
    }

    /// Apply `params` through the effect's own setter. Real time. `false`
    /// when they are for another kind of effect or name no EQ band.
    pub fn apply(&mut self, params: EffectParams) -> bool {
        match (self, params) {
            (Self::Eq(e), EffectParams::EqBand { index, band }) if index < MAX_BANDS => {
                e.set_band(index, band);
                true
            }
            (Self::Compressor(e), EffectParams::Compressor(p)) => {
                e.set_params(p);
                true
            }
            (Self::Limiter(e), EffectParams::Limiter(p)) => {
                e.set_params(p);
                true
            }
            (Self::Gate(e), EffectParams::Gate(p)) => {
                e.set_params(p);
                true
            }
            (Self::Delay(e), EffectParams::Delay(p)) => {
                e.set_params(p);
                true
            }
            (Self::Reverb(e), EffectParams::Reverb(p)) => {
                e.set_params(p);
                true
            }
            (Self::Denoise(e), EffectParams::Denoise(p)) => {
                e.set_params(p);
                true
            }
            _ => false,
        }
    }
}

/// One effect of a chain with its bypass, mix and latency compensation.
#[derive(Debug)]
pub struct ChainSlot {
    effect: ChainEffect,
    bypass: bool,
    /// 1 while the effect plays, 0 once bypassed.
    active: Smoothed,
    /// Samples to wait, after a reset on un-bypass, before fading in.
    hold: usize,
    mix: Smoothed,
    latency: usize,
    /// Planar dry delay lines, `latency` samples per channel.
    dry_line: Vec<f32>,
    dry_pos: usize,
    channels: usize,
}

impl ChainSlot {
    fn new(spec: &SlotSpec, links: &PluginLinks) -> Self {
        let on = if spec.bypass { 0.0 } else { 1.0 };
        Self {
            effect: spec.effect.build(links),
            bypass: spec.bypass,
            active: Smoothed::new(on),
            hold: 0,
            mix: Smoothed::new(f64::from(sanitize(spec.mix, 0.0, 1.0, 1.0))),
            latency: 0,
            dry_line: Vec::new(),
            dry_pos: 0,
            channels: 0,
        }
    }

    /// The effect.
    #[must_use]
    pub fn effect(&self) -> &ChainEffect {
        &self.effect
    }

    /// Whether the slot is bypassed (or fading out).
    #[must_use]
    pub fn is_bypassed(&self) -> bool {
        self.bypass
    }

    /// The effect's latency, which the slot keeps when bypassed.
    #[must_use]
    pub fn latency(&self) -> usize {
        self.latency
    }

    fn prepare(&mut self, spec: ProcessSpec) {
        self.effect.effect_mut().prepare(spec);
        self.latency = self.effect.effect().latency();
        self.channels = spec.channels;
        self.dry_line = vec![0.0; spec.channels * self.latency];
        self.active
            .prepare(f64::from(spec.sample_rate), SMOOTHING_SECONDS);
        self.mix
            .prepare(f64::from(spec.sample_rate), SMOOTHING_SECONDS);
        self.clear();
    }

    fn clear(&mut self) {
        self.dry_line.fill(0.0);
        self.dry_pos = 0;
        self.hold = 0;
        self.active.snap();
        self.mix.snap();
    }

    fn reset(&mut self) {
        self.effect.effect_mut().reset();
        self.clear();
    }

    fn set_bypass(&mut self, bypass: bool) {
        if bypass == self.bypass {
            return;
        }
        self.bypass = bypass;
        if bypass {
            self.active.set_target(0.0);
            if self.hold > 0 {
                // Still waiting out the latency after a reset: the effect
                // was never faded in (`active` is 0), so the slot is
                // bypassed at once. Switched on again, it is reset and
                // waits again, rather than fading in an effect whose
                // lines still hold the silence of the last reset.
                self.hold = 0;
                self.active.snap();
            }
        } else {
            if self.active.is_settled() {
                // Faded out: the effect has not run since; clear what it
                // remembers from before, and let its first output reach
                // the end of its delay lines before fading it in.
                self.effect.effect_mut().reset();
                self.hold = self.latency;
            }
            self.active.set_target(1.0);
        }
    }

    fn set_mix(&mut self, mix: f32) {
        self.mix.set_target(f64::from(sanitize(mix, 0.0, 1.0, 1.0)));
    }

    /// Copy the dry signal of the first `channels` channels, delayed by
    /// the latency, into `dry` (or in place when `dry` is `None`).
    fn delay_dry(
        &mut self,
        block: &mut AudioBlockMut<'_>,
        channels: usize,
        dry: Option<&mut [f32]>,
    ) {
        let frames = block.frames();
        let latency = self.latency;
        if let Some(dry) = dry {
            for c in 0..channels {
                let out = &mut dry[c * frames..(c + 1) * frames];
                if latency == 0 {
                    out.copy_from_slice(block.channel(c));
                    continue;
                }
                let line = &mut self.dry_line[c * latency..(c + 1) * latency];
                let mut pos = self.dry_pos;
                for (o, &x) in out.iter_mut().zip(block.channel(c)) {
                    *o = line[pos];
                    line[pos] = x;
                    pos = if pos + 1 == latency { 0 } else { pos + 1 };
                }
            }
        } else {
            if latency == 0 {
                return;
            }
            for c in 0..channels {
                let line = &mut self.dry_line[c * latency..(c + 1) * latency];
                let mut pos = self.dry_pos;
                for x in block.channel_mut(c) {
                    std::mem::swap(&mut line[pos], x);
                    pos = if pos + 1 == latency { 0 } else { pos + 1 };
                }
            }
        }
        if latency > 0 {
            self.dry_pos = (self.dry_pos + frames) % latency;
        }
    }

    fn process(&mut self, block: &mut AudioBlockMut<'_>, dry: &mut [f32]) {
        let channels = self.channels.min(block.channels());
        let frames = block.frames();
        if self.bypass && self.active.is_settled() {
            // Faded out: the dry signal, bit for bit, one latency late.
            self.delay_dry(block, channels, None);
            return;
        }
        let dry = &mut dry[..channels * frames];
        self.delay_dry(block, channels, Some(dry));
        self.effect.effect_mut().process(block);
        #[allow(clippy::float_cmp)]
        if self.hold == 0
            && self.active.is_settled()
            && self.mix.is_settled()
            && self.mix.value() == 1.0
        {
            return;
        }
        for n in 0..frames {
            let active = if self.hold > 0 {
                self.hold -= 1;
                0.0
            } else {
                self.active.next_value()
            };
            let wet_share = active * self.mix.next_value();
            for c in 0..channels {
                let d = f64::from(dry[c * frames + n]);
                let w = f64::from(block.get(c, n));
                block.set(c, n, (d * (1.0 - wet_share) + w * wet_share) as f32);
            }
        }
    }
}

/// An ordered chain of effects.
#[derive(Debug, Default)]
pub struct EffectChain {
    slots: Vec<ChainSlot>,
    /// Dry scratch, `channels × max_frames`.
    dry: Vec<f32>,
    /// Scratch for blocks longer than `max_frames`.
    work: Vec<f32>,
    spec: Option<ProcessSpec>,
    /// The chain this one replaced on its node: played while this one
    /// fades in, then kept until the mixer retires it.
    replaced: Option<Box<EffectChain>>,
    /// Samples processed since this chain began to fade in, while it
    /// does.
    fading: Option<usize>,
    /// Samples processed since the chain, removed from its node, began
    /// to fade out to the dry signal.
    leaving: Option<usize>,
    /// What the chain fades in over or out to, `channels × max_frames`:
    /// a copy of the input, which the replaced chain processes.
    fade_input: Vec<f32>,
}

impl EffectChain {
    /// A chain built from `spec`, not prepared (it passes its input
    /// through until [`Effect::prepare`]), where no plugin runs.
    #[must_use]
    pub fn new(spec: &ChainSpec) -> Self {
        Self::with_plugins(spec, &PluginLinks::default())
    }

    /// A chain built from `spec`, not prepared, whose plugin effects are
    /// reached through `links`.
    #[must_use]
    pub fn with_plugins(spec: &ChainSpec, links: &PluginLinks) -> Self {
        Self {
            slots: spec
                .slots
                .iter()
                .take(MAX_SLOTS)
                .map(|slot| ChainSlot::new(slot, links))
                .collect(),
            dry: Vec::new(),
            work: Vec::new(),
            spec: None,
            replaced: None,
            fading: None,
            leaving: None,
            fade_input: Vec::new(),
        }
    }

    /// The slots, in order.
    #[must_use]
    pub fn slots(&self) -> &[ChainSlot] {
        &self.slots
    }

    /// What the chain was prepared for.
    #[must_use]
    pub fn process_spec(&self) -> Option<ProcessSpec> {
        self.spec
    }

    /// Apply `edit`. Real time. `false` when it names no slot, the
    /// wrong kind of effect or no EQ band.
    pub fn edit(&mut self, edit: ChainEdit) -> bool {
        match edit {
            ChainEdit::Bypass { slot, bypass } => self.slots.get_mut(slot).is_some_and(|s| {
                s.set_bypass(bypass);
                true
            }),
            ChainEdit::Mix { slot, mix } => self.slots.get_mut(slot).is_some_and(|s| {
                s.set_mix(mix);
                true
            }),
            ChainEdit::Params { slot, params } => self
                .slots
                .get_mut(slot)
                .is_some_and(|s| s.effect.apply(params)),
        }
    }

    /// Key the compressors of this chain, and of the chain it is fading
    /// in over, with `peaks` (one per frame of the next block), or let
    /// them detect their own input again with `None` (ADR-0200). Real
    /// time: allocates nothing.
    pub fn set_sidechain(&mut self, peaks: Option<&[f32]>) {
        for slot in &mut self.slots {
            if let ChainEffect::Compressor(compressor) = &mut slot.effect {
                compressor.set_key(peaks);
            }
        }
        if let Some(replaced) = self.replaced.as_mut() {
            replaced.set_sidechain(peaks);
        }
    }

    /// Fade in over `replaced`, the chain this one replaces on its node,
    /// or over the dry signal when `None`. Real time: allocates nothing.
    ///
    /// `replaced` keeps playing alone until this chain's latency has
    /// passed (before that, this chain gives the silence its delay lines
    /// start from), then the output crossfades from it to this chain over
    /// [`SMOOTHING_SECONDS`]. Once faded in, [`take_replaced`] hands
    /// `replaced` back for the mixer to retire.
    ///
    /// Returns a chain to retire now. That is `replaced` itself when this
    /// chain cannot fade (it is not prepared, already fades, or is
    /// prepared for another channel count than `replaced`). Otherwise it
    /// is the chain `replaced` was still fading in over, if any: only the
    /// latest replacement fades, so a chain replaced again before it has
    /// faded in steps from its mix to its own output.
    ///
    /// [`take_replaced`]: Self::take_replaced
    pub fn fade_in(&mut self, replaced: Option<Box<EffectChain>>) -> Option<Box<EffectChain>> {
        let channels = self.spec.map(|spec| spec.channels);
        let fits = channels.is_some()
            && self.replaced.is_none()
            && self.fading.is_none()
            && replaced
                .as_ref()
                .is_none_or(|r| r.spec.map(|spec| spec.channels) == channels);
        if !fits {
            return replaced;
        }
        let mut replaced = replaced;
        let earlier = replaced.as_mut().and_then(|r| {
            r.fading = None;
            r.replaced.take()
        });
        self.replaced = replaced;
        self.fading = Some(0);
        earlier
    }

    /// Whether the chain is still fading in over what it replaced.
    #[must_use]
    pub fn is_fading_in(&self) -> bool {
        self.fading.is_some()
    }

    /// Fade out to the dry signal over [`SMOOTHING_SECONDS`], once
    /// removed from its node; [`has_left`] tells when it is over. Returns
    /// the chain this one was still fading in over, to retire now. Real
    /// time.
    ///
    /// [`has_left`]: Self::has_left
    pub fn fade_out(&mut self) -> Option<Box<EffectChain>> {
        self.fading = None;
        if self.leaving.is_none() {
            self.leaving = Some(0);
        }
        self.replaced.take()
    }

    /// Whether the chain was removed from its node ([`fade_out`]).
    ///
    /// [`fade_out`]: Self::fade_out
    #[must_use]
    pub fn is_leaving(&self) -> bool {
        self.leaving.is_some()
    }

    /// Whether the chain has faded out after its removal, or was not
    /// prepared and had nothing to fade.
    #[must_use]
    pub fn has_left(&self) -> bool {
        match (self.leaving, self.spec) {
            (Some(done), Some(spec)) => done >= fade_length(spec),
            (Some(_), None) => true,
            (None, _) => false,
        }
    }

    /// End a fade at once: a chain fading in plays alone from its next
    /// block, a chain fading out has left. Real time.
    pub fn end_fade(&mut self) {
        self.fading = None;
        if let Some(done) = &mut self.leaving {
            *done = usize::MAX;
        }
    }

    /// The chain this one replaced, once faded in, for the mixer to
    /// retire. Real time.
    pub fn take_replaced(&mut self) -> Option<Box<EffectChain>> {
        if self.fading.is_some() {
            None
        } else {
            self.replaced.take()
        }
    }

    fn process_fitting(&mut self, block: &mut AudioBlockMut<'_>) {
        match (self.fading, self.leaving, self.spec) {
            (_, Some(done), Some(spec)) => self.process_leaving(block, done, spec),
            (Some(done), None, Some(spec)) => self.process_fading(block, done, spec),
            _ => self.run_slots(block),
        }
    }

    fn run_slots(&mut self, block: &mut AudioBlockMut<'_>) {
        silence_non_finite(block);
        for slot in &mut self.slots {
            slot.process(block, &mut self.dry);
            if silence_non_finite(block) {
                slot.reset();
            }
        }
    }

    /// Run the replaced chain (or nothing, for the dry signal) on a copy
    /// of `block` and this chain on `block`, and crossfade: the replaced
    /// output alone for this chain's latency, then a linear ramp to this
    /// chain's over [`SMOOTHING_SECONDS`]. `done` samples have gone by
    /// since the fade began.
    fn process_fading(&mut self, block: &mut AudioBlockMut<'_>, done: usize, spec: ProcessSpec) {
        let channels = spec.channels.min(block.channels());
        let frames = block.frames();
        let hold = self.latency();
        let length = fade_length(spec);
        let mut input = std::mem::take(&mut self.fade_input);
        let from = &mut input[..channels * frames];
        for c in 0..channels {
            from[c * frames..(c + 1) * frames].copy_from_slice(block.channel(c));
        }
        if let Some(mut sub) = AudioBlockMut::new(&mut *from, channels) {
            match self.replaced.as_mut() {
                Some(replaced) => replaced.process(&mut sub),
                // The dry signal, without what the chain would silence.
                None => {
                    silence_non_finite(&mut sub);
                }
            }
        }
        self.run_slots(block);
        for n in 0..frames {
            let position = done + n;
            let share = if position < hold {
                0.0
            } else {
                ((position - hold) as f64 / length as f64).min(1.0)
            };
            for c in 0..channels {
                let old = f64::from(from[c * frames + n]);
                let new = f64::from(block.get(c, n));
                block.set(c, n, (old + (new - old) * share) as f32);
            }
        }
        self.fade_input = input;
        let done = done + frames;
        self.fading = (done < hold + length).then_some(done);
    }
}

impl EffectChain {
    /// Run this chain on `block` and crossfade from its output to the
    /// dry signal (the input, its non-finite samples silenced) over
    /// [`SMOOTHING_SECONDS`]; `done` samples have gone by since the fade
    /// began. Faded out, the input passes through.
    fn process_leaving(&mut self, block: &mut AudioBlockMut<'_>, done: usize, spec: ProcessSpec) {
        let length = fade_length(spec);
        if done >= length {
            silence_non_finite(block);
            return;
        }
        let channels = spec.channels.min(block.channels());
        let frames = block.frames();
        let mut input = std::mem::take(&mut self.fade_input);
        let dry = &mut input[..channels * frames];
        for c in 0..channels {
            dry[c * frames..(c + 1) * frames].copy_from_slice(block.channel(c));
        }
        if let Some(mut sub) = AudioBlockMut::new(&mut *dry, channels) {
            silence_non_finite(&mut sub);
        }
        self.run_slots(block);
        for n in 0..frames {
            let share = ((done + n) as f64 / length as f64).min(1.0);
            for c in 0..channels {
                let wet = f64::from(block.get(c, n));
                let plain = f64::from(dry[c * frames + n]);
                block.set(c, n, (wet + (plain - wet) * share) as f32);
            }
        }
        self.fade_input = input;
        self.leaving = Some(done + frames);
    }
}

/// Samples over which a chain fades in or out.
fn fade_length(spec: ProcessSpec) -> usize {
    ((SMOOTHING_SECONDS * f64::from(spec.sample_rate)).round() as usize).max(1)
}

/// Replace every NaN or infinite sample of `block` with silence. Whether
/// there was one. Real time.
fn silence_non_finite(block: &mut AudioBlockMut<'_>) -> bool {
    let mut found = false;
    for sample in block.samples_mut() {
        if !sample.is_finite() {
            *sample = 0.0;
            found = true;
        }
    }
    found
}

impl Effect for EffectChain {
    fn prepare(&mut self, spec: ProcessSpec) {
        let spec = ProcessSpec {
            max_frames: spec.max_frames.max(1),
            ..spec
        };
        for slot in &mut self.slots {
            slot.prepare(spec);
        }
        self.dry = vec![0.0; spec.channels * spec.max_frames];
        self.work = vec![0.0; spec.channels * spec.max_frames];
        self.fade_input = vec![0.0; spec.channels * spec.max_frames];
        self.replaced = None;
        self.fading = None;
        self.leaving = None;
        self.spec = Some(spec);
    }

    /// Also ends a fade: what the chain replaced stops playing, and a
    /// removed chain has left.
    fn reset(&mut self) {
        for slot in &mut self.slots {
            slot.reset();
        }
        self.end_fade();
    }

    /// The sum of every slot's latency, bypassed or not.
    fn latency(&self) -> usize {
        self.slots.iter().map(ChainSlot::latency).sum()
    }

    fn process(&mut self, block: &mut AudioBlockMut<'_>) {
        let Some(spec) = self.spec else {
            return;
        };
        if block.frames() <= spec.max_frames {
            self.process_fitting(block);
            return;
        }
        // Longer than prepared: run it piece by piece through `work`.
        let channels = spec.channels.min(block.channels());
        let total = block.frames();
        let mut start = 0;
        let mut work = std::mem::take(&mut self.work);
        while start < total {
            let frames = spec.max_frames.min(total - start);
            let piece = &mut work[..channels * frames];
            for c in 0..channels {
                piece[c * frames..(c + 1) * frames]
                    .copy_from_slice(&block.channel(c)[start..start + frames]);
            }
            if let Some(mut sub) = AudioBlockMut::new(piece, channels) {
                self.process_fitting(&mut sub);
            }
            for c in 0..channels {
                block.channel_mut(c)[start..start + frames]
                    .copy_from_slice(&piece[c * frames..(c + 1) * frames]);
            }
            start += frames;
        }
        self.work = work;
    }
}

//! What encoding on the processor asks of the computer, and what to do
//! when it asks too much (ADR-0349).
//!
//! Without an encoder on a graphics card, Record and Go Live encode with
//! Microsoft's H.264 encoder or with rav1e, on the processor and in the
//! computer's memory. Two things are said to the user then:
//!
//! - before a start, in Settings > Video, when the canvases need much of
//!   the memory that is free ([`SoftwareEncoding::large_memory`]);
//! - while it runs, when pictures are left out because the encoder does
//!   not keep up ([`KeepUp`]), with what can be changed
//!   ([`SoftwareEncoding::advice`]).

use std::collections::VecDeque;

use openrecord_domain::canvas::CanvasSet;

use crate::ports::resources::{DroppedFrames, ResourceSnapshot};

/// An encoder that runs on the processor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SoftwareEncoder {
    /// Microsoft's H.264 encoder, part of Windows.
    MicrosoftH264,
    /// rav1e, AV1.
    Rav1e,
}

impl SoftwareEncoder {
    /// Bytes one session holds, whatever its picture, and bytes for each
    /// pixel of it, as measured (ADR-0349).
    const fn held(self) -> (u64, u64) {
        match self {
            Self::MicrosoftH264 => (75_000_000, 46),
            Self::Rav1e => (8_000_000, 144),
        }
    }
}

/// How Record and Go Live encode on the processor of this computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SoftwareEncoding {
    /// The encoder they open.
    pub encoder: SoftwareEncoder,
    /// A canvas of more pixels is encoded at about this many (ADR-0321);
    /// `None`: every canvas is encoded at its own size.
    pub most_pixels: Option<u64>,
    /// Record and Go Live encode a canvas once for both (ADR-0090).
    pub shares_encoder: bool,
    /// The encoder has a faster preset than the one it is opened with.
    pub faster_preset: bool,
}

/// What to change so that a software encoder keeps up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeepUpAdvice {
    /// A faster preset, or a smaller picture or fewer of them.
    FasterPreset,
    /// A smaller canvas or a lower frame rate.
    SmallerPicture,
    /// The picture is already small: a lower frame rate, fewer canvases,
    /// or less work for the processor beside it.
    LessWork,
}

/// Memory the encoders need that is much of what is free.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LargeMemory {
    /// Bytes they need, at most, to record and stream every canvas.
    pub needed: u64,
    /// Bytes free now.
    pub free: u64,
}

impl SoftwareEncoding {
    /// Bytes the encoders hold, at most, while every canvas turned on in
    /// `canvases` is recorded and streamed.
    #[must_use]
    pub fn memory_bytes(&self, canvases: &CanvasSet) -> u64 {
        let (session, pixel) = self.encoder.held();
        let one: u64 = canvases
            .enabled()
            .map(|canvas| {
                let size = canvas.settings().size;
                let pixels = u64::from(size.width) * u64::from(size.height);
                let pixels = self.most_pixels.map_or(pixels, |most| pixels.min(most));
                session + pixel * pixels
            })
            .sum();
        if self.shares_encoder {
            one
        } else {
            2 * one
        }
    }

    /// What `canvases` need when it is more than half of the memory
    /// `resources` says is free; `None` when it is less, or not known.
    #[must_use]
    pub fn large_memory(
        &self,
        canvases: &CanvasSet,
        resources: &ResourceSnapshot,
    ) -> Option<LargeMemory> {
        let total = resources.system_memory_total_bytes?;
        let free = total.saturating_sub(resources.system_memory_used_bytes?);
        let needed = self.memory_bytes(canvases);
        (needed > free / 2).then_some(LargeMemory { needed, free })
    }

    /// What to change when it does not keep up.
    #[must_use]
    pub const fn advice(&self) -> KeepUpAdvice {
        if self.faster_preset {
            KeepUpAdvice::FasterPreset
        } else if self.most_pixels.is_some() {
            KeepUpAdvice::LessWork
        } else {
            KeepUpAdvice::SmallerPicture
        }
    }
}

/// Readings of the outputs' frames, one about each second, that a
/// judgement looks back over.
pub const WINDOW: usize = 10;

/// The share of pictures left out, in percent, from which an output does
/// not keep up: one second in twenty.
pub const BEHIND_PERCENT: u64 = 5;

/// Pictures are being left out for as long as [`KeepUp`] looked back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Behind {
    /// Share of the pictures left out over the [`WINDOW`], in percent, 1
    /// to 100.
    pub percent: u8,
}

/// Tells once, for as long as outputs run, that they do not keep up.
///
/// Fed the outputs' counters about once a second. A start, a scene that
/// loads or one slow moment is not enough: at least [`BEHIND_PERCENT`] of
/// the pictures must be left out over the whole [`WINDOW`], and still over
/// its last half.
#[derive(Debug, Default)]
pub struct KeepUp {
    readings: VecDeque<DroppedFrames>,
    told: bool,
}

impl KeepUp {
    /// Take the counters read now, `None` while nothing runs. `Some` the
    /// first time the outputs running do not keep up.
    pub fn read(&mut self, now: Option<DroppedFrames>) -> Option<Behind> {
        let Some(now) = now else {
            *self = Self::default();
            return None;
        };
        // An output that started or stopped changes what is counted.
        let counts_on = |last: &DroppedFrames| last.lost <= now.lost && last.frames <= now.frames;
        if !self.readings.back().is_none_or(counts_on) {
            self.readings.clear();
        }
        self.readings.push_back(now);
        if self.readings.len() <= WINDOW {
            return None;
        }
        while self.readings.len() > WINDOW + 1 {
            self.readings.pop_front();
        }
        let since = |index: usize| {
            let then = self.readings[index];
            let (lost, frames) = (now.lost - then.lost, now.frames - then.frames);
            // Every picture left out is one of the frames handled.
            (100 * lost.min(frames)).checked_div(frames).unwrap_or(0)
        };
        let percent = since(0);
        if self.told || percent < BEHIND_PERCENT || since(WINDOW / 2) < BEHIND_PERCENT {
            return None;
        }
        self.told = true;
        Some(Behind {
            percent: u8::try_from(percent).unwrap_or(100),
        })
    }
}

#[cfg(test)]
mod tests;

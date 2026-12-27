//! An encoder that did not open gets another try once it is asked
//! something else (ADR-0350).
//!
//! A driver may refuse a size, a rate or a setting and take the next one:
//! what it refused is remembered, not the encoder. The first encoder that
//! did not open is kept with, for each thing it was asked, what runs
//! instead: a start that asks one of them again goes straight to that
//! answer, whichever it is, and one that asks something new tries the
//! encoder with it, once. So Record and Go Live, or two canvases, started
//! in turn try nothing again. While a pipeline runs, the outputs that join
//! it stay on its encoder.

use std::sync::Arc;

use openrecord_application::ports::encoding::{RateControlMode, VideoCodec, VideoEncoderConfig};
use openrecord_application::services::encoder_settings::output::EncoderControls;
use openrecord_application::services::program_output::ProgramRate;
use tracing::info;

use super::super::plan::VideoPath;
use super::output_settings::{saved, settle};
use super::{media_foundation, Prepared, SceneShape, WindowsProgram};

/// Answers kept: more than the canvases and streams of one evening ask.
const KEPT: usize = 16;

/// What an encoder is asked by a start: how it opens, and the rate a
/// stream that joins has it switch to.
#[derive(Debug, Clone)]
pub(super) struct Asked {
    pub(super) config: VideoEncoderConfig,
    pub(super) then: RateControlMode,
}

impl PartialEq for Asked {
    fn eq(&self, other: &Self) -> bool {
        let parts = |asked: &Self| {
            let config = &asked.config;
            (
                (config.codec, config.width, config.height),
                (config.frame_rate, config.input_pixel_format),
                (config.color_space, config.rate_control, config.gop),
                (config.preset, config.latency),
                asked.then,
            )
        };
        parts(self) == parts(other)
    }
}

/// The first encoder that did not open, and what runs for each thing asked
/// since.
#[derive(Debug)]
pub(super) struct Refusals {
    first: Arc<Prepared>,
    answers: Vec<(Asked, Arc<Prepared>)>,
}

impl Refusals {
    /// `first` did not open.
    pub(super) const fn of(first: Arc<Prepared>) -> Self {
        Self {
            first,
            answers: Vec::new(),
        }
    }

    /// The first encoder that did not open.
    pub(super) const fn first(&self) -> &Arc<Prepared> {
        &self.first
    }

    /// `asked` runs on `prepared`.
    pub(super) fn note(&mut self, asked: Asked, prepared: Arc<Prepared>) {
        self.answers.retain(|(known, _)| *known != asked);
        if self.answers.len() == KEPT {
            self.answers.remove(0);
        }
        self.answers.push((asked, prepared));
    }

    /// What runs for `asked`: the answer known, or what `retry` gives
    /// instead of the first encoder, itself when that is nothing.
    pub(super) fn answer(
        &mut self,
        asked: Asked,
        retry: impl FnOnce(&Prepared, &Asked) -> Option<Prepared>,
    ) -> Arc<Prepared> {
        if let Some((_, known)) = self.answers.iter().find(|(known, _)| *known == asked) {
            return Arc::clone(known);
        }
        info!("the encoder that did not open is tried again: it is asked something else");
        let runs = retry(&self.first, &asked).map_or_else(|| Arc::clone(&self.first), Arc::new);
        self.note(asked, Arc::clone(&runs));
        runs
    }
}

impl WindowsProgram {
    /// What a start now asks the encoder of `prepared`; `None` when that is
    /// not known, or when it is not asked for the program's H.264.
    pub(super) fn asked(&self, prepared: &Prepared) -> Option<Asked> {
        let composed = self.scene_in_use(prepared).is_some();
        self.asked_of(prepared.path, prepared.encoder.as_ref(), composed)
    }

    fn asked_of(
        &self,
        path: VideoPath,
        controls: Option<&EncoderControls>,
        composed: bool,
    ) -> Option<Asked> {
        let shape = if composed {
            self.scene_shape(path)
        } else {
            self.slowed(SceneShape::of_path(path))
        };
        let settled = |rate| {
            let (_, mut config) = path.encoder(rate);
            shape.apply_to_encoder(&mut config);
            if let Some(codec) = self.encode.and_then(|encode| encode.codec) {
                config.codec = codec;
            }
            let mut config =
                settle(config, controls, saved(self.canvases.as_deref()), rate).ok()?;
            config.rate_control = self.own_rate(path, config.rate_control, rate);
            Some(config)
        };
        let stream = settled(ProgramRate::Stream { max_kbps: None })?;
        let then = stream.rate_control;
        // A stream's own program only streams.
        let config = if self.encode.is_some() {
            stream
        } else {
            settled(ProgramRate::Recording)?
        };
        (config.codec == VideoCodec::H264).then_some(Asked { config, then })
    }

    /// What records instead of `first`, which did not open before, now that
    /// a start asks something else of it; `None` when it opens.
    pub(super) fn tried_again(&self, first: &Prepared) -> Option<Prepared> {
        let composed = self.scene_in_use(first).is_some();
        media_foundation::proven_for(first, |path, controls| {
            self.asked_of(path, Some(controls), composed)
        })
    }
}

#[cfg(test)]
#[path = "encoder_retry_tests.rs"]
mod tests;

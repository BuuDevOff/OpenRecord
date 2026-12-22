//! The sentences of Settings about what Record and Go Live take and
//! encode, chosen from what the services say of this computer's video
//! path (ADR-0292), so they stay true when the path or its wiring
//! changes. While the services do not say, each sentence names the
//! condition instead of a result.

use gpui::App;
use openrecord_application::ports::recorder::RecordedCanvases;
use openrecord_application::services::encoder_settings::program_facts::ProgramFacts;

use crate::locale::Key;
use crate::services::UiServices;

/// What the services in `cx` say of the video path, if they know it.
pub(super) fn current(cx: &App) -> Option<ProgramFacts> {
    cx.try_global::<UiServices>()
        .and_then(|services| services.output_encoder.program_facts())
}

/// What Record captures, for the Recording page.
pub(super) fn recorded_picture(facts: Option<ProgramFacts>) -> Key {
    match facts.map(|facts| facts.draws_canvases) {
        Some(true) => Key::RecordingFactScene,
        Some(false) => Key::RecordingFactDisplay,
        None => Key::RecordingFactCapture,
    }
}

/// What Record and Go Live do with the canvases, for the Video page.
pub(super) fn canvases_used(facts: Option<ProgramFacts>) -> Key {
    match facts {
        Some(facts) if !facts.draws_canvases => Key::VideoCanvasesNotDrawn,
        Some(facts) if facts.encodes_small => Key::VideoCanvasesDrawnSmall,
        Some(_) => Key::VideoCanvasesDrawn,
        None => Key::VideoUsedAtStart,
    }
}

/// Why `chosen`, the canvases to record, are not all recorded, for the
/// Recording page: where no canvas is drawn, only the PC one is, from
/// the display.
pub(super) fn canvases_not_recorded(
    facts: Option<ProgramFacts>,
    chosen: RecordedCanvases,
) -> Option<Key> {
    let drawn = facts.is_none_or(|facts| facts.draws_canvases);
    (!drawn && chosen != RecordedCanvases::Pc).then_some(Key::SelectionPcOnly)
}

/// What a replay save holds, for the Recording page, where Record does
/// not feed it: the replay rides on the program's encoder (ADR-0121),
/// which a recording with an encoder of its own does not start.
pub(super) fn replay_source(facts: Option<ProgramFacts>) -> Option<Key> {
    facts
        .is_some_and(|facts| !facts.shares_encoder)
        .then_some(Key::ReplayStreamOnly)
}

/// Whether the stream's bitrate stays as it started, for the Adaptive
/// resources section: Record shares the encoder exactly where its rate
/// switches while it runs (ADR-0090).
pub(super) fn stream_bitrate_fixed(facts: Option<ProgramFacts>) -> bool {
    facts.is_some_and(|facts| !facts.shares_encoder)
}

/// Whether Record and Go Live share an encoder, for the Output page;
/// nothing is said while it is not known.
pub(super) fn encoder_shared(facts: Option<ProgramFacts>) -> Option<Key> {
    facts.map(|facts| {
        if facts.shares_encoder {
            Key::StatusShared
        } else {
            Key::StatusSeparate
        }
    })
}

#[cfg(test)]
#[path = "program_facts_tests.rs"]
mod tests;

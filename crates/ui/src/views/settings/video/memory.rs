//! The memory the canvases need where the processor encodes them
//! (ADR-0349), said under them while it is much of what is free.
//!
//! The memory is read off the UI thread when the page is drawn, at most
//! every [`FRESH`], and only where a software encoder is used.

use std::time::{Duration, Instant};

use gpui::Context;
use openrecord_application::ports::resources::ResourceSnapshot;
use openrecord_application::services::software_encoding::{LargeMemory, SoftwareEncoding};
use openrecord_domain::canvas::CanvasSet;

use super::super::SettingsView;
use crate::locale::{fill, Key, Language};
use crate::services::UiServices;

/// How long a reading of the computer's memory is used for.
const FRESH: Duration = Duration::from_secs(5);

/// The computer's memory as last read.
#[derive(Debug, Default)]
pub(super) struct MemoryReading {
    last: Option<(Instant, ResourceSnapshot)>,
    reading: bool,
}

impl MemoryReading {
    fn is_stale(&self) -> bool {
        self.last
            .as_ref()
            .is_none_or(|(at, _)| at.elapsed() >= FRESH)
    }
}

impl SettingsView {
    /// What to say of the memory `canvases` need, in `language`: nothing
    /// where a graphics card encodes, or while there is room.
    pub(super) fn memory_warning(
        &mut self,
        canvases: &CanvasSet,
        language: Language,
        cx: &mut Context<'_, Self>,
    ) -> Option<String> {
        let encoding = cx
            .try_global::<UiServices>()?
            .output_encoder
            .software_encoding()?;
        let memory = &self.canvases.memory;
        if memory.is_stale() && !memory.reading {
            self.read_memory(cx);
        }
        let (_, resources) = self.canvases.memory.last.as_ref()?;
        let large = encoding.large_memory(canvases, resources)?;
        Some(warning(large, encoding, language))
    }

    fn read_memory(&mut self, cx: &mut Context<'_, Self>) {
        let Some(monitor) = cx
            .try_global::<UiServices>()
            .map(|services| services.resources.clone())
        else {
            return;
        };
        self.canvases.memory.reading = true;
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move { monitor.sample() })
                .await;
            this.update(cx, |view, cx| {
                view.canvases.memory = MemoryReading {
                    last: Some((Instant::now(), read)),
                    reading: false,
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

/// The sentence. A canvas the encoder takes small anyway needs no less
/// when it is made smaller, so that is not proposed for it.
fn warning(large: LargeMemory, encoding: SoftwareEncoding, language: Language) -> String {
    let key = if encoding.most_pixels.is_some() {
        Key::SoftwareLargeMemorySmall
    } else {
        Key::SoftwareLargeMemory
    };
    fill(
        key,
        language,
        &[
            ("needed", &gigabytes(large.needed, language)),
            ("free", &gigabytes(large.free, language)),
        ],
    )
}

/// `bytes` in GB of 2^30 bytes, as Windows counts them, to one decimal
/// written as `language` writes it.
fn gigabytes(bytes: u64, language: Language) -> String {
    #[allow(clippy::cast_precision_loss)] // shown to one decimal
    let written = format!("{:.1}", bytes as f64 / f64::from(1_u32 << 30));
    match language {
        Language::English => written,
        Language::French | Language::Portuguese => written.replace('.', ","),
    }
}

#[cfg(test)]
#[path = "memory_tests.rs"]
mod tests;

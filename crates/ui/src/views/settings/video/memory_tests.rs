//! The Video page on a computer that encodes on its processor, with much
//! or little memory free, in GPUI's test window (ADR-0040).

use std::sync::Arc;

use gpui::{px, size, TestAppContext, VisualTestContext, WeakEntity, Window};
use openrecord_application::ports::resources::ResourceMonitor;
use openrecord_application::services::encoder_settings::output::OutputEncoder;
use openrecord_application::services::encoder_settings::output_plan::OutputEncoderSource;
use openrecord_application::services::software_encoding::SoftwareEncoder;

use super::*;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::settings::SettingsCategory;

const MICROSOFT: SoftwareEncoding = SoftwareEncoding {
    encoder: SoftwareEncoder::MicrosoftH264,
    most_pixels: None,
    shares_encoder: true,
    faster_preset: true,
};

struct Encodes(Option<SoftwareEncoding>);

impl OutputEncoderSource for Encodes {
    fn output_encoder(&self) -> Option<OutputEncoder> {
        None
    }

    fn software_encoding(&self) -> Option<SoftwareEncoding> {
        self.0
    }
}

/// A computer of 8 GB with this much free.
struct Free(u64);

impl ResourceMonitor for Free {
    fn sample(&self) -> ResourceSnapshot {
        ResourceSnapshot {
            system_memory_used_bytes: Some((8 << 30) - self.0),
            system_memory_total_bytes: Some(8 << 30),
            ..ResourceSnapshot::default()
        }
    }
}

/// Whether the Video page warns of the memory.
fn warns(encoding: Option<SoftwareEncoding>, free: u64) -> bool {
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        output_encoder: Arc::new(Encodes(encoding)),
        resources: Arc::new(Free(free)),
        ..UiServices::in_memory()
    });
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1200.0), px(4000.0)), |_, cx| {
        let mut view = SettingsView::new(WeakEntity::new_invalid(), cx);
        view.select(SettingsCategory::Video, cx);
        view
    });
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    // The canvases, then the memory, are read, each drawn by the next
    // frame.
    for _ in 0..4 {
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
    }
    cx.debug_bounds("video-memory").is_some()
}

#[test]
fn the_page_warns_before_a_start_when_the_canvases_need_much_of_the_free_memory() {
    let needed = MICROSOFT.memory_bytes(&CanvasSet::standard());
    assert!(warns(Some(MICROSOFT), needed));
    assert!(!warns(Some(MICROSOFT), 4 * needed), "there is room");
    assert!(!warns(None, needed), "a graphics card encodes");
}

#[test]
fn the_sentence_gives_both_figures_and_what_helps_on_this_encoder() {
    let large = LargeMemory {
        needed: 3 << 29,
        free: 2 << 30,
    };
    let said = warning(large, MICROSOFT, Language::English);
    assert!(said.contains("up to 1.5 GB of memory, of which 2.0 GB is free"));
    assert!(said.ends_with("turn off a canvas or make it smaller."));
    let small = SoftwareEncoding {
        encoder: SoftwareEncoder::Rav1e,
        most_pixels: Some(640 * 360),
        ..MICROSOFT
    };
    let said = warning(large, small, Language::English);
    assert!(said.ends_with("close other programs or turn off a canvas."));
    let french = warning(large, MICROSOFT, Language::French);
    assert!(french.contains("1,5\u{a0}Go"), "{french}");
}

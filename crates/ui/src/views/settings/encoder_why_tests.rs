//! The Output page says which encoder is used and why the others are not.

use std::sync::Arc;

use gpui::{px, size, TestAppContext, VisualTestContext, WeakEntity, Window};
use openrecord_application::services::encoder_settings::output::OutputEncoder;
use openrecord_application::services::encoder_settings::output_plan::OutputEncoderSource;

use super::*;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::settings::{SettingsCategory, SettingsView};

/// A computer with an AMD card whose encoder did not open.
fn fallen_back() -> EncoderChoice {
    EncoderChoice {
        encoder: EncoderInUse::MicrosoftH264,
        passed: vec![
            PassedOver::NoNvidia,
            PassedOver::HardwareNotOpened(BackendKind::HardwareAmd),
        ],
    }
}

#[test]
fn each_encoder_and_each_reason_is_a_sentence_in_every_language() {
    let vendors = [
        BackendKind::HardwareNvidia,
        BackendKind::HardwareAmd,
        BackendKind::HardwareIntel,
        BackendKind::HardwareOther,
    ];
    let mut encoders = vec![
        EncoderInUse::Nvenc,
        EncoderInUse::MicrosoftH264,
        EncoderInUse::SoftwareAv1,
    ];
    encoders.extend(vendors.map(EncoderInUse::HardwareH264));
    let mut passed = vec![
        PassedOver::NoNvidia,
        PassedOver::NvencNotOffered,
        PassedOver::NoHardwareEncoder,
        PassedOver::NoMicrosoftEncoder,
        PassedOver::MicrosoftNotOpened,
    ];
    passed.extend(vendors.map(PassedOver::HardwareNoDevice));
    passed.extend(vendors.map(PassedOver::HardwareNotOpened));
    for language in Language::ALL {
        for encoder in &encoders {
            let choice = EncoderChoice {
                encoder: *encoder,
                passed: passed.clone(),
            };
            let lines = sentences(&choice, language);
            assert_eq!(lines.len(), 1 + passed.len());
            for line in lines {
                assert!(line.starts_with(char::is_uppercase), "{line}");
                assert!(line.ends_with('.'), "{line}");
                assert!(!line.contains(['{', '}']), "{line}");
            }
        }
    }
    assert_eq!(
        sentences(&fallen_back(), Language::English),
        [
            "Videos are encoded in H.264 on the processor, by Microsoft's encoder.",
            "NVENC is not used: no NVIDIA graphics card was found.",
            "The encoder of the AMD graphics card is not used: it did not open.",
        ]
    );
}

/// A source that knows the choice only.
struct Chose(EncoderChoice);

impl OutputEncoderSource for Chose {
    fn output_encoder(&self) -> Option<OutputEncoder> {
        None
    }

    fn encoder_choice(&self) -> Option<EncoderChoice> {
        Some(self.0.clone())
    }
}

#[test]
fn the_output_page_tells_the_reasons() {
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        output_encoder: Arc::new(Chose(fallen_back())),
        ..UiServices::in_memory()
    });
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1200.0), px(4000.0)), |_, cx| {
        let mut view = SettingsView::new(WeakEntity::new_invalid(), cx);
        view.select(SettingsCategory::Output, cx);
        view
    });
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    for _ in 0..2 {
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
    }
    let drawn = cx.update(|_, cx| super::super::status_pages::output_now(cx));
    for sentence in sentences(&fallen_back(), Language::English) {
        assert!(drawn.contains(&sentence), "{sentence:?} in {drawn:?}");
    }
}

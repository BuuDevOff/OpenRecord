//! Which encoder Record and Go Live open and why, on the Output page
//! (ADR-0330): the encoder in use, then each one before it in the order
//! with the reason it is not used, as the services say of this computer.
//! Nothing is said while they do not know.

use gpui::App;
use openrecord_application::ports::encoding::BackendKind;
use openrecord_application::services::encoder_settings::encoder_choice::{
    EncoderChoice, EncoderInUse, PassedOver,
};

use crate::locale::{fill, text, Key, Language};
use crate::services::UiServices;

/// The sentences of the services in `cx`, none while they do not know.
pub(super) fn current(cx: &App, language: Language) -> Vec<String> {
    cx.try_global::<UiServices>()
        .and_then(|services| services.output_encoder.encoder_choice())
        .map_or_default(|choice| sentences(&choice, language))
}

/// The encoder of `choice`, then why each one before it is not used.
pub(super) fn sentences(choice: &EncoderChoice, language: Language) -> Vec<String> {
    let say = |key| text(key, language).to_owned();
    let used = match choice.encoder {
        EncoderInUse::Nvenc => say(Key::EncoderWhyNvenc),
        EncoderInUse::HardwareH264(vendor) => about(
            vendor,
            (Key::EncoderWhyCard, Key::EncoderWhyOtherCard),
            language,
        ),
        EncoderInUse::MicrosoftH264 => say(Key::EncoderWhyMicrosoft),
        EncoderInUse::SoftwareAv1 => say(Key::EncoderWhyAv1),
    };
    let passed = choice.passed.iter().map(|passed| match *passed {
        PassedOver::ChosenCardMissing => say(Key::EncoderWhyChosenCardMissing),
        PassedOver::ChosenCardNotNvidia => say(Key::EncoderWhyChosenCardNotNvidia),
        PassedOver::ChosenCardNoEncoder => say(Key::EncoderWhyChosenCardNoEncoder),
        PassedOver::NoNvidia => say(Key::EncoderWhyNoNvidia),
        PassedOver::NvencNotOffered => say(Key::EncoderWhyNvencNotOffered),
        PassedOver::NoHardwareEncoder => say(Key::EncoderWhyNoHardware),
        PassedOver::HardwareNoDevice(vendor) => about(
            vendor,
            (
                Key::EncoderWhyCardNoDevice,
                Key::EncoderWhyOtherCardNoDevice,
            ),
            language,
        ),
        PassedOver::HardwareNotOpened(vendor) => about(
            vendor,
            (
                Key::EncoderWhyCardNotOpened,
                Key::EncoderWhyOtherCardNotOpened,
            ),
            language,
        ),
        PassedOver::NoMicrosoftEncoder => say(Key::EncoderWhyNoMicrosoft),
        PassedOver::MicrosoftNotOpened => say(Key::EncoderWhyMicrosoftNotOpened),
    });
    std::iter::once(used).chain(passed).collect()
}

/// The first of `keys` with the name of `vendor`, the second for a
/// graphics card whose maker has none here.
fn about(vendor: BackendKind, keys: (Key, Key), language: Language) -> String {
    let name = match vendor {
        BackendKind::HardwareNvidia => "NVIDIA",
        BackendKind::HardwareAmd => "AMD",
        BackendKind::HardwareIntel => "Intel",
        _ => return text(keys.1, language).to_owned(),
    };
    fill(keys.0, language, &[("vendor", name)])
}

#[cfg(test)]
#[path = "encoder_why_tests.rs"]
mod tests;

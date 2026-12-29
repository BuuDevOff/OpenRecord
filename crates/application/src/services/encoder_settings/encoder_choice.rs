//! Which video encoder Record and Go Live open on this computer, and why
//! (`TASK.md` 7.1c.2 and 7.2b, ADR-0330).
//!
//! The order is fixed: NVENC, then the H.264 encoder of another graphics
//! card (AMD, Intel or another vendor, through Media Foundation), then
//! Microsoft's software H.264 encoder, then the software AV1 encoder,
//! which runs everywhere at a small size. The composition root takes the
//! first there is and keeps why it passed over each one before it, for
//! Settings > Output to tell and, when an encoder that was there did not
//! open, for Record to say ([`EncoderChoice::fallback_note`]).

use crate::ports::encoding::BackendKind;

/// A video encoder Record and Go Live open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EncoderInUse {
    /// NVIDIA NVENC, H.264.
    Nvenc,
    /// The H.264 encoder of a graphics card of this vendor, through its
    /// driver's Media Foundation transform.
    HardwareH264(BackendKind),
    /// Microsoft's software H.264 encoder.
    MicrosoftH264,
    /// The software AV1 encoder.
    SoftwareAv1,
}

/// Why an encoder that comes earlier in the order is not used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PassedOver {
    /// The graphics card chosen on the Advanced page is not there: the
    /// order is followed as if none was chosen (ADR-0345).
    ChosenCardMissing,
    /// The graphics card chosen on the Advanced page is not an NVIDIA one
    /// (ADR-0345).
    ChosenCardNotNvidia,
    /// The graphics card chosen on the Advanced page has no H.264 encoder
    /// (ADR-0345).
    ChosenCardNoEncoder,
    /// No NVIDIA graphics card is there.
    NoNvidia,
    /// An NVIDIA graphics card is there, but its driver or the card does
    /// not offer NVENC H.264.
    NvencNotOffered,
    /// No graphics card offers an H.264 encoder.
    NoHardwareEncoder,
    /// The card of this vendor offers one, but no Direct3D 11 device was
    /// made on it.
    HardwareNoDevice(BackendKind),
    /// The encoder of the card of this vendor did not open.
    HardwareNotOpened(BackendKind),
    /// This Windows has no Microsoft H.264 encoder.
    NoMicrosoftEncoder,
    /// Microsoft's H.264 encoder did not open.
    MicrosoftNotOpened,
}

/// How far the H.264 encoder of a graphics card came before it was passed
/// over (ADR-0436). It goes in the performance reports as one of these
/// words, never with what the driver answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CardRefusal {
    /// No card lists one.
    NotListed,
    /// No Direct3D 11 device was made on the card.
    NoDevice,
    /// The driver did not make the encoder.
    Activate,
    /// The encoder did not take the card's device.
    Device,
    /// It refused a setting of the recording.
    Settings,
    /// It refused the size, the rate or the format of the pictures.
    Types,
    /// It opened and did not encode the trial's pictures, before or after
    /// the change of bitrate.
    Frames,
    /// It encoded and could not go to a stream's bitrate.
    RateChange,
    /// It passed its trial and did not open later.
    Later,
}

impl CardRefusal {
    /// Every one, in the order they are met.
    pub const ALL: [Self; 9] = [
        Self::NotListed,
        Self::NoDevice,
        Self::Activate,
        Self::Device,
        Self::Settings,
        Self::Types,
        Self::Frames,
        Self::RateChange,
        Self::Later,
    ];

    /// Its name in a report.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::NotListed => "not_listed",
            Self::NoDevice => "no_device",
            Self::Activate => "activate",
            Self::Device => "device",
            Self::Settings => "settings",
            Self::Types => "types",
            Self::Frames => "frames",
            Self::RateChange => "rate_change",
            Self::Later => "later",
        }
    }
}

/// What Record says while the graphics card chosen is not there.
pub const CARD_MISSING: &str = "The graphics card chosen in Settings is not there: \
     the automatic choice is used instead.";

/// The encoder chosen, and the ones passed over, in their order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncoderChoice {
    /// What Record and Go Live open.
    pub encoder: EncoderInUse,
    /// Why each encoder before it in the order is not used.
    pub passed: Vec<PassedOver>,
}

impl EncoderInUse {
    /// Why the encoders after this one are used once it did not open;
    /// `None` for the ones nothing comes after: NVENC reports its own
    /// failure, and the software AV1 encoder is the last.
    #[must_use]
    pub const fn refusal(self) -> Option<PassedOver> {
        match self {
            Self::HardwareH264(vendor) => Some(PassedOver::HardwareNotOpened(vendor)),
            Self::MicrosoftH264 => Some(PassedOver::MicrosoftNotOpened),
            Self::Nvenc | Self::SoftwareAv1 => None,
        }
    }

    /// The encoder in a sentence of the recorder.
    #[must_use]
    pub const fn words(self) -> &'static str {
        match self {
            Self::Nvenc => "NVENC",
            Self::HardwareH264(BackendKind::HardwareAmd) => "the AMD graphics card's encoder",
            Self::HardwareH264(BackendKind::HardwareIntel) => "the Intel graphics card's encoder",
            Self::HardwareH264(BackendKind::HardwareNvidia) => "the NVIDIA graphics card's encoder",
            Self::HardwareH264(_) => "the graphics card's encoder",
            Self::MicrosoftH264 => "the software H.264 encoder",
            Self::SoftwareAv1 => "the software AV1 encoder",
        }
    }
}

impl EncoderChoice {
    /// The last encoder that did not open and made room for this one.
    #[must_use]
    pub fn after_refusal(&self) -> Option<EncoderInUse> {
        self.passed.iter().rev().find_map(|passed| match passed {
            PassedOver::HardwareNotOpened(vendor) => Some(EncoderInUse::HardwareH264(*vendor)),
            PassedOver::MicrosoftNotOpened => Some(EncoderInUse::MicrosoftH264),
            _ => None,
        })
    }

    /// What Record says while it runs on this encoder because another did
    /// not open, or because the graphics card chosen is not there; `None`
    /// when the first choice opened.
    #[must_use]
    pub fn fallback_note(&self) -> Option<String> {
        let Some(refused) = self.after_refusal() else {
            return self
                .passed
                .contains(&PassedOver::ChosenCardMissing)
                .then(|| CARD_MISSING.to_owned());
        };
        let refused = refused.words();
        let mut sentence = format!(
            "{refused} did not open: {} is used instead.",
            self.encoder.words()
        );
        if let Some(first) = sentence.get_mut(..1) {
            first.make_ascii_uppercase();
        }
        Some(sentence)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AMD: EncoderInUse = EncoderInUse::HardwareH264(BackendKind::HardwareAmd);

    #[test]
    fn a_chosen_card_that_is_gone_is_said_unless_an_encoder_failed_after_it() {
        let mut choice = EncoderChoice {
            encoder: AMD,
            passed: vec![PassedOver::ChosenCardMissing, PassedOver::NoNvidia],
        };
        assert_eq!(choice.fallback_note().as_deref(), Some(CARD_MISSING));
        choice.encoder = EncoderInUse::MicrosoftH264;
        choice.passed.extend(AMD.refusal());
        assert!(choice.fallback_note().unwrap().contains("did not open"));
        choice.passed = vec![
            PassedOver::ChosenCardNotNvidia,
            PassedOver::ChosenCardNoEncoder,
        ];
        assert_eq!(choice.fallback_note(), None, "as the user chose");
    }

    #[test]
    fn an_encoder_that_did_not_open_is_named_with_the_one_used_instead() {
        let first = EncoderChoice {
            encoder: AMD,
            passed: vec![PassedOver::NoNvidia],
        };
        assert_eq!(first.after_refusal(), None);
        assert_eq!(first.fallback_note(), None, "nothing refused to open");

        let mut passed = first.passed;
        passed.extend(AMD.refusal());
        let second = EncoderChoice {
            encoder: EncoderInUse::MicrosoftH264,
            passed: passed.clone(),
        };
        assert_eq!(second.after_refusal(), Some(AMD));
        assert_eq!(
            second.fallback_note().as_deref(),
            Some(
                "The AMD graphics card's encoder did not open: \
                 the software H.264 encoder is used instead."
            )
        );

        passed.extend(EncoderInUse::MicrosoftH264.refusal());
        let last = EncoderChoice {
            encoder: EncoderInUse::SoftwareAv1,
            passed,
        };
        assert_eq!(last.after_refusal(), Some(EncoderInUse::MicrosoftH264));
        assert_eq!(
            last.fallback_note().as_deref(),
            Some(
                "The software H.264 encoder did not open: \
                 the software AV1 encoder is used instead."
            )
        );
        assert_eq!(EncoderInUse::Nvenc.refusal(), None);
        assert_eq!(EncoderInUse::SoftwareAv1.refusal(), None);
    }
}

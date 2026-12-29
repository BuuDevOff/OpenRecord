//! The video codec chosen for recordings alone (ADR-0343).
//!
//! A recording usually takes the picture of the encoder Go Live streams
//! from (ADR-0090). AV1 is the graphics card's, beside that encoder's H.264
//! (ADR-0360). VP9 is chosen for recordings only: no platform here
//! takes it live. A recording in either always has an encoder of its own.
//! The containers that hold it are the matrix's to say (ADR-0070), so the
//! same choice kept while another container is picked changes nothing
//! until one of them is picked again ([`RecordingCodec::in_container`]).
//!
//! Without a choice, the launcher takes AV1 where the card encodes it and
//! nothing else uses the shared encoder (ADR-0435).

use super::RecordingContainer;
use crate::ports::encoding::VideoCodec;

/// The video codec of the recordings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RecordingCodec {
    /// AV1 where the graphics card encodes it and the shared encoder does
    /// not run already, the usual codec otherwise (ADR-0435).
    #[default]
    Automatic,
    /// The one of the encoder Record and Go Live share.
    Usual,
    /// AV1, on the graphics card, on an encoder of the recording's own
    /// (ADR-0360).
    Av1,
    /// VP9, on an encoder of the recording's own.
    Vp9,
}

impl RecordingCodec {
    /// Every choice, the default first.
    pub const ALL: [Self; 4] = [Self::Automatic, Self::Usual, Self::Av1, Self::Vp9];

    /// The codec asked for by name; `None` for the shared encoder's,
    /// whatever it is, and for the automatic choice.
    #[must_use]
    pub const fn video_codec(self) -> Option<VideoCodec> {
        match self {
            Self::Automatic | Self::Usual => None,
            Self::Av1 => Some(VideoCodec::Av1),
            Self::Vp9 => Some(VideoCodec::Vp9),
        }
    }

    /// What a recording into `container` is encoded in: this choice where
    /// the container takes it, the usual codec otherwise. Settings and the
    /// launcher both ask here, so what is offered is what is recorded.
    #[must_use]
    pub fn in_container(self, container: RecordingContainer) -> Self {
        match self.video_codec() {
            Some(codec) if container.check(codec, &[]).is_err() => Self::Usual,
            _ => self,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vp9_is_recorded_in_matroska_and_webm_only() {
        assert_eq!(RecordingCodec::default(), RecordingCodec::Automatic);
        for container in RecordingContainer::ALL {
            let takes = matches!(
                container,
                RecordingContainer::Matroska | RecordingContainer::WebM
            );
            let recorded = if takes {
                RecordingCodec::Vp9
            } else {
                RecordingCodec::Usual
            };
            assert_eq!(RecordingCodec::Vp9.in_container(container), recorded);
            for any in [RecordingCodec::Automatic, RecordingCodec::Usual] {
                assert_eq!(any.in_container(container), any);
            }
        }
    }

    #[test]
    fn av1_is_recorded_in_every_container() {
        for container in RecordingContainer::ALL {
            let recorded = RecordingCodec::Av1.in_container(container);
            assert_eq!(recorded, RecordingCodec::Av1, "{container}");
        }
    }
}

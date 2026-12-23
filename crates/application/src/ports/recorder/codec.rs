//! The video codec chosen for recordings alone (ADR-0343).
//!
//! A recording usually takes the picture of the encoder Go Live streams
//! from (ADR-0090). VP9 is chosen for recordings only: no platform here
//! takes it live, so such a recording always has an encoder of its own.
//! The containers that hold it are the matrix's to say (ADR-0070), so the
//! same choice kept while another container is picked changes nothing
//! until one of them is picked again ([`RecordingCodec::in_container`]).

use super::RecordingContainer;
use crate::ports::encoding::VideoCodec;

/// The video codec of the recordings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RecordingCodec {
    /// The one of the encoder Record and Go Live share.
    #[default]
    Usual,
    /// VP9, on an encoder of the recording's own.
    Vp9,
}

impl RecordingCodec {
    /// Every choice, the default first.
    pub const ALL: [Self; 2] = [Self::Usual, Self::Vp9];

    /// The codec asked for; `None` for the shared encoder's, whatever it
    /// is.
    #[must_use]
    pub const fn video_codec(self) -> Option<VideoCodec> {
        match self {
            Self::Usual => None,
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
        assert_eq!(RecordingCodec::default(), RecordingCodec::Usual);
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
            assert_eq!(
                RecordingCodec::Usual.in_container(container),
                RecordingCodec::Usual
            );
        }
    }
}

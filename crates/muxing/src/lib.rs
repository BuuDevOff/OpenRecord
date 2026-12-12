//! Open Record — container muxing.
//!
//! Implements the port of [`openrecord_application::ports::muxing`]. Today
//! it writes fragmented MP4 with one video track: AV1 (ADR-0010), H.264
//! or HEVC (ADR-0018). Audio tracks, Matroska and WebM come later.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod annexb;
mod av1;
mod avc;
mod boxes;
mod fmp4;
mod hevc;
mod scan;

use std::time::Duration;

use openrecord_application::ports::muxing::{
    Container, ContainerWriter, MuxError, MuxSink, MuxingPort, TrackConfig,
};

pub use fmp4::Fmp4Writer;
pub use scan::{scan_fragmented_mp4, FragmentScan, ScanError};

/// [`MuxingPort`] for the containers this crate writes.
#[derive(Debug, Clone, Copy)]
pub struct Muxer {
    max_fragment_duration: Duration,
}

impl Muxer {
    /// Fragments last at most two seconds by default. A fragment is written
    /// when the next packet arrives, so with continuous frames a crash loses
    /// about two seconds plus the encoder delay. The recording canvas
    /// repeats frames while the source is idle, which keeps frames
    /// continuous for on-change sources too (ADR-0012).
    pub const DEFAULT_MAX_FRAGMENT: Duration = Duration::from_secs(2);

    /// A muxer whose fragments last at most `max_fragment_duration`.
    #[must_use]
    pub fn new(max_fragment_duration: Duration) -> Self {
        Self {
            max_fragment_duration,
        }
    }
}

impl Default for Muxer {
    fn default() -> Self {
        Self::new(Self::DEFAULT_MAX_FRAGMENT)
    }
}

impl MuxingPort for Muxer {
    fn supported_containers(&self) -> Vec<Container> {
        vec![Container::FMp4]
    }

    fn open(
        &self,
        container: Container,
        tracks: Vec<TrackConfig>,
        sink: MuxSink,
    ) -> Result<Box<dyn ContainerWriter>, MuxError> {
        if container != Container::FMp4 {
            return Err(MuxError::Unsupported(format!(
                "{container:?} is not implemented yet"
            )));
        }
        let mut tracks = tracks.into_iter();
        let (Some(TrackConfig::Video(video)), None) = (tracks.next(), tracks.next()) else {
            return Err(MuxError::Unsupported(
                "fragmented MP4 currently takes exactly one video track".into(),
            ));
        };
        Ok(Box::new(Fmp4Writer::new(
            sink,
            video,
            self.max_fragment_duration,
        )?))
    }
}

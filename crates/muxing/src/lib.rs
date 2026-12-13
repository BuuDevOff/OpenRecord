//! Open Record — container muxing.
//!
//! Implements the port of [`openrecord_application::ports::muxing`]. Today
//! it writes fragmented MP4 with one video track: AV1 (ADR-0010), H.264
//! or HEVC (ADR-0018). A second writer puts AAC audio tracks next to an
//! AV1 video track or alone (ADR-0022). Matroska and WebM come later.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod annexb;
mod audio_entry;
mod av1;
mod avc;
mod boxes;
mod fmp4;
mod fmp4_multitrack;
mod hevc;
mod scan;

use std::time::Duration;

use openrecord_application::ports::muxing::{
    Container, ContainerWriter, MuxError, MuxSink, MuxingPort, TrackConfig,
};

pub use fmp4::Fmp4Writer;
pub use fmp4_multitrack::{Fmp4MultitrackWriter, MAX_TRACKS};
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
        // Exactly one video track keeps the single-track writer, whose
        // output is unchanged; anything else uses the multitrack one.
        if let [TrackConfig::Video(video)] = tracks.as_slice() {
            return Ok(Box::new(Fmp4Writer::new(
                sink,
                video.clone(),
                self.max_fragment_duration,
            )?));
        }
        Ok(Box::new(Fmp4MultitrackWriter::new(
            sink,
            tracks,
            self.max_fragment_duration,
        )?))
    }
}

#[cfg(test)]
mod tests {
    use bytes::Bytes;
    use openrecord_application::ports::encoding::{AudioCodec, VideoCodec};
    use openrecord_application::ports::muxing::{AudioTrackConfig, SyncWrite, VideoTrackConfig};
    use openrecord_media_core::{ColorSpace, FrameRate};

    use super::*;
    use crate::fmp4::tests::packet;

    /// A sink whose bytes the test can read after the writer is gone.
    #[derive(Debug, Clone, Default)]
    struct Shared(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

    impl std::io::Write for Shared {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl SyncWrite for Shared {
        fn sync_data(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    fn video() -> VideoTrackConfig {
        VideoTrackConfig {
            codec: VideoCodec::Av1,
            width: 320,
            height: 180,
            frame_rate: FrameRate::FPS_30,
            timescale: 30,
            codec_config: Some(Bytes::from_static(&[0x81, 0x00, 0x0C, 0x00])),
            color_space: ColorSpace::BT709_SDR,
        }
    }

    #[test]
    fn a_single_video_track_still_uses_the_single_track_writer() {
        let packets: Vec<_> = (0..9).map(|i| packet(i, i % 3 == 0)).collect();
        let through_port = Shared::default();
        let mut writer = Muxer::default()
            .open(
                Container::FMp4,
                vec![TrackConfig::Video(video())],
                Box::new(through_port.clone()),
            )
            .unwrap();
        for packet in &packets {
            writer.write_packet(0, packet).unwrap();
        }
        writer.finish().unwrap();
        let mut direct = Vec::new();
        let mut single =
            Fmp4Writer::new(&mut direct, video(), Muxer::DEFAULT_MAX_FRAGMENT).unwrap();
        for packet in &packets {
            single.write_packet(0, packet).unwrap();
        }
        single.finish().unwrap();
        drop(single);
        assert_eq!(*through_port.0.lock().unwrap(), direct, "byte-identical");
    }

    #[test]
    fn audio_tracks_open_the_multitrack_writer() {
        let audio = AudioTrackConfig {
            codec: AudioCodec::Aac,
            sample_rate: 48_000,
            channels: 1,
            timescale: 48_000,
            codec_config: Some(Bytes::from_static(&[0x11, 0x88])),
            priming_samples: 0,
            frame_samples: 1024,
            name: "Mic".into(),
            language: *b"und",
            default: true,
            avg_bitrate: 96_000,
            max_bitrate: 96_000,
        };
        let opened = Muxer::default().open(
            Container::FMp4,
            vec![
                TrackConfig::Video(video()),
                TrackConfig::Audio(audio.clone()),
            ],
            Box::new(Shared::default()),
        );
        assert!(format!("{opened:?}").contains("Fmp4MultitrackWriter"));
        assert!(Muxer::default()
            .open(
                Container::FMp4,
                vec![TrackConfig::Audio(audio)],
                Box::new(Shared::default()),
            )
            .is_ok());
        assert!(matches!(
            Muxer::default().open(Container::FMp4, vec![], Box::new(Shared::default())),
            Err(MuxError::Unsupported(_))
        ));
    }
}

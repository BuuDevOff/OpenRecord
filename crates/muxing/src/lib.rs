//! Open Record — container muxing.
//!
//! Implements the port of [`openrecord_application::ports::muxing`]. Today
//! it writes fragmented MP4 with one video track: AV1 (ADR-0010), H.264
//! or HEVC (ADR-0018). A second writer puts AAC and Opus audio tracks next
//! to the video track or alone (ADR-0022, ADR-0053, ADR-0310). A third writes classic MP4
//! and QuickTime files, with the `moov` at the end, which are not
//! crash-safe: recordings keep fragmented MP4 (ADR-0070). A fourth writes
//! Matroska and WebM, whose complete clusters stay readable when writing
//! stops (ADR-0070), with FLAC and PCM audio in Matroska (ADR-0098);
//! [`scan_matroska`] reads such a file back. [`FileRemuxer`] copies a
//! finished fragmented MP4, Matroska or WebM recording into a classic MP4
//! with its `moov` first, without decoding (`TASK.md` 8.7), and
//! [`finish_in_place`] turns a fragmented MP4 recording into a classic MP4
//! or MOV at its stop without moving a sample (ADR-0264).
//! [`FileStemExporter`] writes each audio track of a finished recording
//! to a WAV file of its own, decoding through the decoders it is given
//! (ADR-0204).

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod annexb;
mod audio_entry;
mod av1;
mod avc;
mod boxes;
mod classic;
mod ebml;
mod fmp4;
mod fmp4_multitrack;
mod hevc;
mod lossless;
mod matroska;
mod matroska_scan;
mod opus;
mod remux;
mod remux_file;
mod sample_table;
mod scan;
mod stems;

use std::time::{Duration, SystemTime};

use openrecord_application::ports::muxing::{
    check_tracks, Container, ContainerWriter, MuxError, MuxSink, MuxingPort, TrackConfig,
};

pub use classic::{ClassicFlavor, ClassicMp4Writer};
pub use fmp4::Fmp4Writer;
pub use fmp4_multitrack::{Fmp4MultitrackWriter, MAX_TRACKS};
pub use matroska::{MatroskaFlavor, MatroskaWriter};
pub use matroska_scan::{
    scan_matroska, scan_matroska_reader, MatroskaBlock, MatroskaColour, MatroskaReadError,
    MatroskaScan, MatroskaTrack,
};
pub use remux::{
    finish_file, finish_in_place, plan_cut, plan_defragment, plan_matroska_remux,
    write_defragmented, write_length, write_length_in_place, CutParts, DefragmentError,
    Defragmented, FinishFile, Finished,
};
pub use remux_file::FileRemuxer;
pub use scan::{scan_fragmented_mp4, FragmentScan, ScanError};
pub use stems::FileStemExporter;

/// [`MuxingPort`] for the containers this crate writes:
///
/// - [`Container::FMp4`]: fragmented MP4, the default for recordings. A
///   crash keeps every fragment written before it (ADR-0010, ADR-0013).
/// - [`Container::Mp4`] and [`Container::Mov`]: classic MP4 and
///   QuickTime with the `moov` at the end (ADR-0070), for one video track
///   and up to 32 audio tracks: AAC, and Opus in MP4 (ADR-0310). **Not
///   crash-safe**: a file whose writing
///   stops before [`ContainerWriter::finish`] has no `moov`, and no
///   player can read it. The sink must be an empty file not opened for
///   appending, or another sink that can rewrite
///   ([`SyncWrite::can_rewrite`]).
/// - [`Container::Mkv`] and [`Container::WebM`]: Matroska and WebM
///   (ADR-0070) with at most one video track and up to 32 audio tracks,
///   in clusters that start at video keyframes. A file whose writing stops
///   keeps every complete cluster. Pipes work (sizes stay unknown); a
///   sink that can rewrite also gets the sizes, the `Cues` and the
///   `Duration` at [`ContainerWriter::finish`]. A file opened for
///   appending fails when the first cluster closes. Matroska takes FLAC
///   and PCM audio too (ADR-0098): a FLAC track needs the encoder's
///   `fLaC` record, a PCM track a `WAVEFORMATEX` record of its sample
///   format. WebM refuses codecs other than AV1, VP8, VP9 and Opus.
///
/// [`MuxingPort::open`] first checks every track's codec against the
/// compatibility matrix of the port
/// ([`check_tracks`](openrecord_application::ports::muxing::check_tracks),
/// ADR-0070) and refuses a codec the container does not take with
/// [`MuxError::Unsupported`] and the matrix's reason, before a writer is
/// made or a byte is written.
///
/// A muxer made [`with_clock`](Muxer::with_clock) stamps every file with
/// the time its clock gives when the file is opened, one made
/// [`with_creation_time`](Muxer::with_creation_time) with a fixed time:
/// `mvhd`, `tkhd` and `mdhd` in the MP4 family, the segment's `DateUTC`
/// in Matroska and WebM. Without either the MP4 family says "unknown" (0)
/// and Matroska has no `DateUTC` (ADR-0227).
///
/// [`SyncWrite::can_rewrite`]: openrecord_application::ports::muxing::SyncWrite::can_rewrite
#[derive(Debug, Clone, Copy)]
pub struct Muxer {
    max_fragment_duration: Duration,
    creation_time: Option<CreationTime>,
}

/// Where a [`Muxer`] takes the creation time of the files it opens.
#[derive(Debug, Clone, Copy)]
enum CreationTime {
    Fixed(SystemTime),
    /// Read when each file is opened.
    Clock(fn() -> SystemTime),
}

impl Muxer {
    /// Fragments last at most two seconds by default. A fragment is written
    /// when the next packet arrives, so with continuous frames a crash loses
    /// about two seconds plus the encoder delay. The recording canvas
    /// repeats frames while the source is idle, which keeps frames
    /// continuous for on-change sources too (ADR-0012). Classic MP4 and
    /// MOV use the same duration for their chunks, Matroska and WebM as the
    /// longest cluster before one is cut between keyframes.
    pub const DEFAULT_MAX_FRAGMENT: Duration = Duration::from_secs(2);

    /// A muxer whose fragments last at most `max_fragment_duration`.
    #[must_use]
    pub fn new(max_fragment_duration: Duration) -> Self {
        Self {
            max_fragment_duration,
            creation_time: None,
        }
    }

    /// The same muxer, stamping every file it opens with `time`.
    #[must_use]
    pub fn with_creation_time(self, time: SystemTime) -> Self {
        Self {
            creation_time: Some(CreationTime::Fixed(time)),
            ..self
        }
    }

    /// The same muxer, stamping each file with the time `clock` gives
    /// when the file is opened: `Muxer::default().with_clock(SystemTime::now)`
    /// for a muxer kept from one recording, or one split part, to the next.
    #[must_use]
    pub fn with_clock(self, clock: fn() -> SystemTime) -> Self {
        Self {
            creation_time: Some(CreationTime::Clock(clock)),
            ..self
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
        vec![
            Container::FMp4,
            Container::Mp4,
            Container::Mov,
            Container::Mkv,
            Container::WebM,
        ]
    }

    fn open(
        &self,
        container: Container,
        tracks: Vec<TrackConfig>,
        sink: MuxSink,
    ) -> Result<Box<dyn ContainerWriter>, MuxError> {
        check_tracks(container, &tracks)?;
        let creation_time = self.creation_time.map(|stamp| match stamp {
            CreationTime::Fixed(time) => time,
            CreationTime::Clock(clock) => clock(),
        });
        let classic = match container {
            Container::FMp4 => None,
            Container::Mp4 => Some(ClassicFlavor::Mp4),
            Container::Mov => Some(ClassicFlavor::QuickTime),
            Container::Mkv | Container::WebM => {
                let flavor = if container == Container::Mkv {
                    MatroskaFlavor::Matroska
                } else {
                    MatroskaFlavor::WebM
                };
                let writer = MatroskaWriter::new(sink, flavor, tracks, self.max_fragment_duration)?;
                return Ok(match creation_time {
                    Some(time) => Box::new(writer.with_creation_time(time)),
                    None => Box::new(writer),
                });
            }
        };
        if let Some(flavor) = classic {
            let writer = ClassicMp4Writer::new(sink, flavor, tracks, self.max_fragment_duration)?;
            return Ok(match creation_time {
                Some(time) => Box::new(writer.with_creation_time(time)),
                None => Box::new(writer),
            });
        }
        // Exactly one video track keeps the single-track writer, whose
        // output is unchanged; anything else uses the multitrack one.
        if let [TrackConfig::Video(video)] = tracks.as_slice() {
            let writer = Fmp4Writer::new(sink, video.clone(), self.max_fragment_duration)?;
            return Ok(match creation_time {
                Some(time) => Box::new(writer.with_creation_time(time)),
                None => Box::new(writer),
            });
        }
        let writer = Fmp4MultitrackWriter::new(sink, tracks, self.max_fragment_duration)?;
        Ok(match creation_time {
            Some(time) => Box::new(writer.with_creation_time(time)),
            None => Box::new(writer),
        })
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

    #[test]
    fn mp4_and_mov_open_the_classic_writer_on_sinks_that_can_rewrite() {
        let muxer = Muxer::default();
        assert_eq!(
            muxer.supported_containers(),
            [
                Container::FMp4,
                Container::Mp4,
                Container::Mov,
                Container::Mkv,
                Container::WebM
            ]
        );
        for container in [Container::Mp4, Container::Mov] {
            let opened = muxer
                .open(
                    container,
                    vec![TrackConfig::Video(video())],
                    Box::new(Vec::<u8>::new()),
                )
                .unwrap();
            assert!(format!("{opened:?}").contains("ClassicMp4Writer"));
            // A sink that cannot rewrite the mdat size is refused up front.
            assert!(matches!(
                muxer.open(
                    container,
                    vec![TrackConfig::Video(video())],
                    Box::new(Shared::default())
                ),
                Err(MuxError::Unsupported(_))
            ));
        }
    }

    /// A sink that can rewrite and whose bytes the test can read.
    #[derive(Debug, Clone, Default)]
    struct Rewritable(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

    impl std::io::Write for Rewritable {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl SyncWrite for Rewritable {
        fn sync_data(&mut self) -> std::io::Result<()> {
            Ok(())
        }

        fn can_rewrite(&self) -> bool {
            true
        }

        fn rewrite_behind(&mut self, distance: u64, bytes: &[u8]) -> std::io::Result<()> {
            self.0.lock().unwrap().rewrite_behind(distance, bytes)
        }
    }

    /// A valid track of `codec`: the records each writer needs.
    fn video_of(codec: VideoCodec) -> VideoTrackConfig {
        match codec {
            VideoCodec::H264 | VideoCodec::Hevc => crate::fmp4::tests::nal_track(codec),
            _ => VideoTrackConfig { codec, ..video() },
        }
    }

    fn audio_of(codec: AudioCodec) -> AudioTrackConfig {
        let config = match codec {
            AudioCodec::Opus => b"OpusHead\x01\x02\x38\x01\x80\xBB\x00\x00\x00\x00\x00".to_vec(),
            AudioCodec::Flac => crate::lossless::tests::flac_record(48_000, 2, 16),
            AudioCodec::Pcm => crate::lossless::tests::wave_format(1, 2, 48_000, 16),
            AudioCodec::Aac => vec![0x11, 0x90],
        };
        AudioTrackConfig {
            codec,
            sample_rate: 48_000,
            channels: 2,
            timescale: 48_000,
            codec_config: Some(Bytes::from(config)),
            priming_samples: 0,
            frame_samples: if codec == AudioCodec::Opus { 960 } else { 1024 },
            name: "Mic".into(),
            language: *b"und",
            default: true,
            avg_bitrate: 96_000,
            max_bitrate: 96_000,
        }
    }

    #[test]
    fn open_refuses_every_codec_the_matrix_refuses_before_writing() {
        use openrecord_application::ports::muxing::check_combination;

        let videos = [
            None,
            Some(VideoCodec::Av1),
            Some(VideoCodec::H264),
            Some(VideoCodec::Hevc),
            Some(VideoCodec::Vp8),
            Some(VideoCodec::Vp9),
        ];
        let audios = [
            None,
            Some(AudioCodec::Aac),
            Some(AudioCodec::Opus),
            Some(AudioCodec::Flac),
            Some(AudioCodec::Pcm),
        ];
        let muxer = Muxer::default();
        let (mut opened, mut refused, mut layouts) = (0, 0, 0);
        for container in Container::ALL {
            for video in videos {
                for audio in audios {
                    if video.is_none() && audio.is_none() {
                        continue;
                    }
                    let mut tracks = Vec::new();
                    tracks.extend(video.map(|codec| TrackConfig::Video(video_of(codec))));
                    tracks.extend(audio.map(|codec| TrackConfig::Audio(audio_of(codec))));
                    let sink = Rewritable::default();
                    let result = muxer.open(container, tracks, Box::new(sink.clone()));
                    let case = format!("{video:?} + {audio:?} in {container}");
                    match check_combination(container, video, audio) {
                        Err(incompatibility) => {
                            assert!(!incompatibility.fit.is_written());
                            let Err(MuxError::Unsupported(message)) = result else {
                                panic!("{case}: opened or failed otherwise: {result:?}");
                            };
                            assert_eq!(message, incompatibility.to_string(), "{case}");
                            refused += 1;
                        }
                        // Classic files need a video track: a layout rule of
                        // the writer, not of the matrix.
                        Ok(())
                            if video.is_none()
                                && matches!(container, Container::Mp4 | Container::Mov) =>
                        {
                            let Err(MuxError::Unsupported(message)) = result else {
                                panic!("{case}: audio alone opened: {result:?}");
                            };
                            assert!(message.contains("video"), "{case}: {message}");
                            layouts += 1;
                        }
                        Ok(()) => {
                            assert!(result.is_ok(), "{case}: {result:?}");
                            opened += 1;
                        }
                    }
                    assert!(sink.0.lock().unwrap().is_empty(), "{case}: bytes written");
                }
            }
        }
        // 5 containers x 29 layouts; 70 written combinations less the 5
        // empty ones, 3 of them audio alone in MP4 (AAC, Opus) and MOV.
        assert_eq!((opened, refused, layouts), (62, 80, 3));
    }

    #[test]
    fn open_refuses_a_later_audio_track_the_container_does_not_take() {
        let muxer = Muxer::default();
        let tracks = |audios: &[AudioCodec]| {
            std::iter::once(TrackConfig::Video(video_of(VideoCodec::H264)))
                .chain(audios.iter().enumerate().map(|(index, &codec)| {
                    TrackConfig::Audio(AudioTrackConfig {
                        default: index == 0,
                        ..audio_of(codec)
                    })
                }))
                .collect::<Vec<_>>()
        };
        let sink = Rewritable::default();
        let refused = muxer.open(
            Container::Mp4,
            tracks(&[AudioCodec::Aac, AudioCodec::Aac, AudioCodec::Flac]),
            Box::new(sink.clone()),
        );
        let Err(MuxError::Unsupported(message)) = refused else {
            panic!("FLAC as the third audio track opened: {refused:?}");
        };
        assert_eq!(
            message,
            "FLAC in MP4: the MP4 and QuickTime writers do not write FLAC: \
             write Matroska (.mkv) instead"
        );
        assert!(sink.0.lock().unwrap().is_empty(), "bytes written");

        let taken = muxer.open(
            Container::Mkv,
            tracks(&[
                AudioCodec::Aac,
                AudioCodec::Opus,
                AudioCodec::Flac,
                AudioCodec::Pcm,
            ]),
            Box::new(sink.clone()),
        );
        assert!(taken.is_ok(), "{taken:?}");
    }

    /// The creation time of every `mvhd`, `tkhd` and `mdhd` in `file`.
    fn mp4_times(file: &[u8]) -> Vec<u64> {
        let mut times = Vec::new();
        for kind in [b"mvhd", b"tkhd", b"mdhd"] {
            for (at, _) in file
                .windows(4)
                .enumerate()
                .filter(|(_, bytes)| bytes == kind)
            {
                let body = &file[at + 4..];
                times.push(if body[0] == 1 {
                    u64::from_be_bytes(body[4..12].try_into().unwrap())
                } else {
                    u64::from(u32::from_be_bytes(body[4..8].try_into().unwrap()))
                });
            }
        }
        times
    }

    /// `file` remuxed to classic MP4.
    fn remuxed(file: &[u8], matroska: bool) -> Vec<u8> {
        let mut input = std::io::Cursor::new(file);
        let plan = if matroska {
            plan_matroska_remux(&mut input)
        } else {
            plan_defragment(&mut input)
        }
        .unwrap();
        let mut output = Vec::new();
        write_defragmented(&plan, &mut input, &mut output, &|| false).unwrap();
        output
    }

    #[test]
    fn a_creation_time_stamps_every_container_and_survives_a_remux() {
        use std::time::UNIX_EPOCH;

        // 2026-12-22 12:00:00 UTC; 3 880 785 600 s after 1904-01-01.
        let time = UNIX_EPOCH + Duration::from_hours(499_428);
        let aac = AudioTrackConfig {
            channels: 1,
            codec_config: Some(Bytes::from_static(&[0x11, 0x88])),
            ..audio_of(AudioCodec::Aac)
        };
        for container in Container::ALL {
            let mut layouts = vec![vec![TrackConfig::Video(video())]];
            if container != Container::WebM {
                layouts.push(vec![
                    TrackConfig::Video(video()),
                    TrackConfig::Audio(aac.clone()),
                ]);
            }
            for tracks in layouts {
                for stamp in [Some(time), None] {
                    let case = format!("{container} with {} tracks, {stamp:?}", tracks.len());
                    let muxer = match stamp {
                        Some(time) => Muxer::default().with_creation_time(time),
                        None => Muxer::default(),
                    };
                    let count = tracks.len();
                    let sink = Rewritable::default();
                    let mut writer = muxer
                        .open(container, tracks.clone(), Box::new(sink.clone()))
                        .unwrap();
                    for index in 0..9 {
                        writer
                            .write_packet(0, &packet(index, index % 3 == 0))
                            .unwrap();
                    }
                    writer.finish().unwrap();
                    drop(writer);
                    let file = sink.0.lock().unwrap().clone();
                    let matroska = matches!(container, Container::Mkv | Container::WebM);
                    if matroska {
                        assert_eq!(scan_matroska(&file).unwrap().created, stamp, "{case}");
                    } else {
                        let seconds = if stamp.is_some() { 3_880_785_600 } else { 0 };
                        assert_eq!(mp4_times(&file), vec![seconds; 1 + 2 * count], "{case}");
                    }
                    // A remux to classic MP4 keeps the time.
                    if matches!(container, Container::FMp4 | Container::Mkv) {
                        let seconds = if stamp.is_some() { 3_880_785_600 } else { 0 };
                        assert_eq!(
                            mp4_times(&remuxed(&file, matroska)),
                            vec![seconds; 1 + 2 * count],
                            "{case}, remuxed"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_clock_is_read_when_each_file_is_opened() {
        use std::sync::atomic::{AtomicU64, Ordering};
        use std::time::UNIX_EPOCH;

        static HOURS: AtomicU64 = AtomicU64::new(499_428);
        fn clock() -> SystemTime {
            UNIX_EPOCH + Duration::from_hours(HOURS.fetch_add(1, Ordering::SeqCst))
        }
        // One muxer, kept from one file to the next as a split recording
        // keeps it.
        let muxer = Muxer::default().with_clock(clock);
        let mut created = Vec::new();
        for _ in 0..2 {
            let sink = Rewritable::default();
            let mut writer = muxer
                .open(
                    Container::Mkv,
                    vec![TrackConfig::Video(video())],
                    Box::new(sink.clone()),
                )
                .unwrap();
            writer.write_packet(0, &packet(0, true)).unwrap();
            writer.finish().unwrap();
            drop(writer);
            created.push(scan_matroska(&sink.0.lock().unwrap()).unwrap().created);
        }
        assert_eq!(
            created,
            [
                Some(UNIX_EPOCH + Duration::from_hours(499_428)),
                Some(UNIX_EPOCH + Duration::from_hours(499_429)),
            ]
        );
    }

    #[test]
    fn mkv_and_webm_open_the_matroska_writer_on_any_sink() {
        let muxer = Muxer::default();
        for container in [Container::Mkv, Container::WebM] {
            for sink in [
                Box::new(Vec::<u8>::new()) as MuxSink,
                Box::new(Shared::default()),
            ] {
                let opened = muxer
                    .open(container, vec![TrackConfig::Video(video())], sink)
                    .unwrap();
                assert!(format!("{opened:?}").contains("MatroskaWriter"));
            }
        }
        let mut h264 = video();
        h264.codec = VideoCodec::H264;
        let refused = muxer
            .open(
                Container::WebM,
                vec![TrackConfig::Video(h264)],
                Box::new(Vec::<u8>::new()),
            )
            .unwrap_err();
        assert!(
            refused.to_string().contains("WebM holds AV1, VP8 or VP9"),
            "{refused}"
        );
    }
}

//! Splitting over fake muxers and encoders: the split core fed packets by
//! hand in any order, the encoder's keyframe requests, and whole
//! recordings with audio and a pause through [`Recording::start_split`].

use std::collections::HashMap;
use std::sync::atomic::AtomicUsize;

use openrecord_domain::ids::{AudioTrackId, RecordingSessionId};
use openrecord_domain::recording::RecordingState;
use openrecord_media_core::{ColorSpace, FrameRate, ManualMediaClock, PixelFormat};

use super::*;
use crate::ports::audio_engine::{AudioEnginePort, TapId};
use crate::ports::capture::{
    CaptureSourceId, VideoCaptureConfig, VideoCaptureSourceDescriptor, VideoSourceKind,
};
use crate::ports::compositor::{CanvasFormat, CompositorError, FrameConverter};
use crate::ports::encoding::{
    AudioCodec, AudioEncoderConfig, BackendId, EncodingPort, GopConfig, LatencyMode, PacketFraming,
    QualityPreset, RateControlMode, VideoCodec,
};
use crate::ports::muxing::VideoTrackConfig;
use crate::services::audio_encode_hub::AudioEncodeHub;
use crate::services::program_output::fakes::{
    self, wait_until, AudioSeen, FakeEncoding, FakeEngine, KeepingMuxing, ManualCapture,
    AUDIO_BLOCK, GOP,
};
use crate::services::recording::{Recording, RecordingError, RecordingPlan};
use crate::services::recording_audio::{
    AudioRecordingPlan, AudioTrackPlan, RecordingAudio, AAC_FRAME_SAMPLES,
};

const KEY_BYTES: usize = 4096;
const INTER_BYTES: usize = 512;
const PRIMING: u32 = 1024;
/// Samples per audio packet of the hand-fed streams.
const BLOCK: i64 = 1024;

fn frame_time(index: i64) -> Timestamp {
    FrameRate::FPS_30.pts(index)
}

fn video(index: i64, keyframe: bool) -> EncodedPacket {
    let size = if keyframe { KEY_BYTES } else { INTER_BYTES };
    EncodedPacket {
        video_codec: Some(VideoCodec::H264),
        framing: PacketFraming::LengthPrefixed4,
        data: Bytes::from(vec![0_u8; size]),
        pts: frame_time(index),
        dts: frame_time(index),
        is_keyframe: keyframe,
    }
}

/// A packet of `BLOCK` samples at `sample`, carrying its sample count
/// the way the fakes read it.
fn audio(sample: i64) -> EncodedPacket {
    let samples = u32::try_from(BLOCK).unwrap();
    EncodedPacket {
        video_codec: None,
        framing: PacketFraming::Raw,
        data: Bytes::from(samples.to_le_bytes().to_vec()),
        pts: Timestamp::new(sample, 48_000),
        dts: Timestamp::new(sample, 48_000),
        is_keyframe: true,
    }
}

fn tracks(audio_tracks: usize) -> Vec<TrackConfig> {
    let mut tracks = vec![TrackConfig::Video(VideoTrackConfig {
        codec: VideoCodec::H264,
        width: 16,
        height: 16,
        frame_rate: FrameRate::FPS_30,
        timescale: 90_000,
        codec_config: Some(Bytes::from_static(fakes::AVCC)),
        color_space: ColorSpace::BT709_SDR,
    })];
    for number in 1..=audio_tracks {
        tracks.push(TrackConfig::Audio(AudioTrackConfig {
            codec: AudioCodec::Aac,
            sample_rate: 48_000,
            channels: 2,
            timescale: 48_000,
            codec_config: Some(Bytes::from_static(&[0x11, 0x90])),
            priming_samples: PRIMING,
            frame_samples: AAC_FRAME_SAMPLES,
            name: format!("Track {number}"),
            language: *b"und",
            default: number == 1,
            avg_bitrate: 160_000,
            max_bitrate: 160_000,
        }));
    }
    tracks
}

fn output() -> RecordingOutput {
    RecordingOutput {
        sink: Box::new(Vec::<u8>::new()),
        journal: None,
    }
}

/// The numbers asked of the naming, in order.
type Asked = Arc<Mutex<Vec<u32>>>;

/// A naming that hands out memory sinks, refusing the first `refuse`
/// calls.
fn naming(asked: &Asked, refuse: usize) -> Box<dyn NextRecordingFile> {
    let asked = Arc::clone(asked);
    let calls = AtomicUsize::new(0);
    Box::new(move |number: u32| {
        asked.lock().unwrap().push(number);
        if calls.fetch_add(1, Ordering::SeqCst) < refuse {
            return Err(io::Error::new(io::ErrorKind::StorageFull, "refused"));
        }
        Ok(output())
    })
}

/// A split core over a [`KeepingMuxing`], whose file 0 is the first file.
struct Rig {
    mux: Option<SplitMux>,
    muxing: Arc<KeepingMuxing>,
    asked: Asked,
    log: Arc<Mutex<SplitLog>>,
    signal: Arc<KeyframeSignal>,
}

impl Rig {
    fn new(limits: SplitLimits, audio_tracks: usize, refuse: usize) -> Self {
        Self::over(limits, audio_tracks, refuse, |muxing| muxing)
    }

    /// A rig whose later files are opened through what `split_muxing`
    /// makes of the keeping muxer.
    fn over(
        limits: SplitLimits,
        audio_tracks: usize,
        refuse: usize,
        split_muxing: impl FnOnce(Arc<KeepingMuxing>) -> Arc<dyn MuxingPort>,
    ) -> Self {
        let muxing = Arc::new(KeepingMuxing::default());
        let asked = Asked::default();
        let log = Arc::new(Mutex::new(SplitLog::default()));
        let signal = Arc::new(KeyframeSignal::default());
        let first = muxing
            .open(Container::FMp4, tracks(audio_tracks), output().sink)
            .unwrap();
        let setup = SplitSetup {
            plan: SplitPlan {
                limits,
                next: naming(&asked, refuse),
                muxing: split_muxing(Arc::clone(&muxing)),
            },
            container: Container::FMp4,
            tracks: tracks(audio_tracks),
            policy: SyncPolicy::Never,
            signal: Arc::clone(&signal),
            log: Arc::clone(&log),
        };
        Self {
            mux: Some(SplitMux::new(setup, first, Durability::none())),
            muxing,
            asked,
            log,
            signal,
        }
    }

    fn mux(&mut self) -> &mut SplitMux {
        self.mux.as_mut().expect("still writing")
    }

    fn finish(&mut self) -> MuxLoopReport {
        self.mux.take().expect("still writing").finish()
    }

    fn cancel(&mut self) -> MuxLoopReport {
        self.mux.take().expect("still writing").cancel()
    }

    fn write(&mut self, track: TrackIndex, packet: EncodedPacket) {
        self.mux().write(track, packet).unwrap();
    }

    /// Frames `range` with a keyframe every [`GOP`].
    fn video(&mut self, range: std::ops::Range<i64>) {
        for index in range {
            self.write(VIDEO, video(index, index % GOP == 0));
        }
    }

    fn files(&self) -> Vec<RecordedFile> {
        self.log.lock().unwrap().files.clone()
    }

    /// The frame indices of every file the muxer opened, in order.
    fn frames(&self) -> Vec<Vec<i64>> {
        (0..self.muxing.opened())
            .map(|file| {
                let frames: Vec<i64> = self.muxing.file(file).iter().map(|(dts, _)| *dts).collect();
                if let Some(&(_, keyframe)) = self.muxing.file(file).first() {
                    assert!(keyframe, "file {file} does not start on a keyframe");
                }
                frames
            })
            .collect()
    }
}

fn limit(seconds: u64) -> SplitLimits {
    SplitLimits {
        max_bytes: None,
        max_duration: Some(Duration::from_secs(seconds)),
    }
}

fn finished(report: &MuxLoopReport) -> MuxSummary {
    match &report.exit {
        MuxLoopExit::Finished(summary) => *summary,
        other => panic!("expected a finished recording, got {other:?}"),
    }
}

#[test]
fn limits_need_one_bound_above_zero() {
    assert!(SplitLimits::default().validate().is_err());
    let zero_bytes = SplitLimits {
        max_bytes: Some(0),
        max_duration: None,
    };
    assert!(zero_bytes.validate().is_err());
    assert!(limit(0).validate().is_err());
    assert!(limit(1).validate().is_ok());
    let both = SplitLimits {
        max_bytes: Some(1),
        max_duration: Some(Duration::from_millis(1)),
    };
    assert!(both.validate().is_ok());
}

#[test]
fn time_comparisons_are_exact_across_time_bases() {
    // 1 s at 30 Hz is 48,000 samples at 48 kHz.
    assert!(!before(Timestamp::new(48_000, 48_000), frame_time(30)));
    assert!(before(Timestamp::new(47_999, 48_000), frame_time(30)));
    assert!(reaches(
        frame_time(0),
        frame_time(30),
        Duration::from_secs(1)
    ));
    assert!(!reaches(
        frame_time(0),
        frame_time(29),
        Duration::from_secs(1)
    ));
    // 29.97 fps: 1001 ticks of 30,000 Hz per frame.
    let ntsc = |frame: i64| Timestamp::new(frame * 1001, 30_000);
    assert!(!reaches(ntsc(0), ntsc(29), Duration::from_secs(1)));
    assert!(reaches(ntsc(0), ntsc(30), Duration::from_secs(1)));
}

#[test]
fn a_duration_limit_starts_each_file_at_the_first_keyframe_past_it() {
    let mut rig = Rig::new(limit(1), 0, 0);
    rig.video(0..100);
    let report = rig.finish();
    let summary = finished(&report);

    let frames = rig.frames();
    let starts: Vec<i64> = frames.iter().map(|file| file[0]).collect();
    println!("files start at frames {starts:?}");
    assert_eq!(starts, [0, 30, 60, 90]);
    let all: Vec<i64> = frames.concat();
    assert_eq!(
        all,
        (0..100).collect::<Vec<_>>(),
        "every frame once, in order"
    );
    assert_eq!(*rig.asked.lock().unwrap(), [2, 3, 4]);
    assert_eq!(report.packets_written, 100);
    assert_eq!(summary.samples, 100, "the summary adds up every file");

    let files = rig.files();
    let numbers: Vec<u32> = files.iter().map(|file| file.number).collect();
    assert_eq!(numbers, [1, 2, 3, 4]);
    assert_eq!(files[0].start, Some(frame_time(0)));
    assert_eq!(files[0].end, Some(frame_time(30)));
    assert_eq!(files[3].start, Some(frame_time(90)));
    assert_eq!(files[3].end, None);
    assert!(files.iter().all(|file| file.summary.is_some()));
    assert_eq!(files[1].video_packets, 30);
    let payload = (KEY_BYTES * 2 + INTER_BYTES * 28) as u64;
    assert_eq!(files[1].payload_bytes, payload);
}

#[test]
fn a_size_limit_asks_for_a_keyframe_and_ends_the_file_at_it() {
    // A keyframe and ten inter frames reach the limit.
    let max_bytes = (KEY_BYTES + INTER_BYTES * 10) as u64;
    let limits = SplitLimits {
        max_bytes: Some(max_bytes),
        max_duration: None,
    };
    let mut rig = Rig::new(limits, 0, 0);
    rig.video(0..10);
    assert!(!rig.signal.wanted.load(Ordering::SeqCst), "under the limit");
    rig.video(10..11);
    assert!(
        rig.signal.wanted.swap(false, Ordering::SeqCst),
        "the encoder is asked for a keyframe once the limit is reached"
    );
    rig.video(11..50);
    finished(&rig.finish());

    let starts: Vec<i64> = rig.frames().iter().map(|file| file[0]).collect();
    assert_eq!(starts, [0, 15, 30, 45]);
    assert_eq!(rig.frames().concat(), (0..50).collect::<Vec<_>>());
    let files = rig.files();
    assert!(
        files[..3]
            .iter()
            .all(|file| file.payload_bytes >= max_bytes),
        "{files:?}"
    );
}

#[test]
fn a_keyframe_the_encoder_makes_on_request_ends_the_file() {
    let limits = SplitLimits {
        max_bytes: Some((KEY_BYTES + INTER_BYTES * 3) as u64),
        max_duration: None,
    };
    let mut rig = Rig::new(limits, 0, 0);
    rig.write(VIDEO, video(0, true));
    for index in 1..=3 {
        rig.write(VIDEO, video(index, false));
    }
    // The limit is reached at frame 3; frame 3 itself was a keyframe
    // presented no later: only a later one splits.
    assert!(rig.signal.wanted.load(Ordering::SeqCst));
    rig.write(VIDEO, video(4, false));
    rig.write(VIDEO, video(5, true));
    rig.write(VIDEO, video(6, false));
    finished(&rig.finish());
    assert_eq!(rig.frames(), [vec![0, 1, 2, 3, 4], vec![5, 6]]);
}

/// Arrival order of a recording's packets: video on time, track 1 early
/// by `lead`, track 2 late by `lag` (in 48 kHz samples).
fn interleaved(frames: i64, lead: i64, lag: i64) -> Vec<(TrackIndex, EncodedPacket)> {
    let end = frames * 1600;
    let mut events: Vec<(i64, usize, TrackIndex, EncodedPacket)> = Vec::new();
    for index in 0..frames {
        events.push((index * 1600, 0, VIDEO, video(index, index % GOP == 0)));
    }
    let mut sample = 0;
    while sample < end {
        events.push((sample - lead, 1, 1, audio(sample)));
        events.push((sample + lag, 2, 2, audio(sample)));
        sample += BLOCK;
    }
    events.sort_by_key(|(at, order, _, _)| (*at, *order));
    events
        .into_iter()
        .map(|(_, _, track, packet)| (track, packet))
        .collect()
}

/// Check that each audio track is written whole, once, in order, each
/// packet in the file whose span holds its time.
fn check_audio(rig: &Rig, frames: i64) {
    let files = rig.files();
    let end = frames * 1600;
    let mut seen: HashMap<TrackIndex, Vec<i64>> = HashMap::new();
    for (index, file) in files.iter().enumerate() {
        let packets: Vec<AudioSeen> = rig.muxing.audio(index);
        for packet in &packets {
            let at = Timestamp::new(packet.pts, 48_000);
            if let Some(start) = file.start.filter(|_| index > 0) {
                assert!(
                    !before(at, start),
                    "file {}: audio {at} before its start",
                    file.number
                );
            }
            if let Some(end) = file.end {
                assert!(
                    before(at, end),
                    "file {}: audio {at} past its end",
                    file.number
                );
            }
            seen.entry(packet.track).or_default().push(packet.pts);
        }
    }
    let whole: Vec<i64> = (0..end).step_by(usize::try_from(BLOCK).unwrap()).collect();
    for track in [1, 2] {
        assert_eq!(
            seen[&track], whole,
            "track {track}: every packet once, in order"
        );
    }
}

#[test]
fn audio_goes_by_its_time_whether_it_comes_early_or_late() {
    let frames = 100;
    // Track 1 comes 200 ms before its time, track 2 300 ms after.
    let mut rig = Rig::new(limit(1), 2, 0);
    for (track, packet) in interleaved(frames, 9_600, 14_400) {
        rig.write(track, packet);
    }
    rig.mux().close_track(VIDEO).unwrap();
    rig.mux().close_track(1).unwrap();
    rig.mux().close_track(2).unwrap();
    finished(&rig.finish());

    let starts: Vec<i64> = rig.frames().iter().map(|file| file[0]).collect();
    assert_eq!(starts, [0, 30, 60, 90]);
    assert_eq!(rig.frames().concat(), (0..frames).collect::<Vec<_>>());
    check_audio(&rig, frames);
    let counts: Vec<usize> = (0..4).map(|file| rig.muxing.audio(file).len()).collect();
    println!("audio packets per file: {counts:?}");

    // The packet that straddles 1 s (47,104 to 48,128) stays in file 1.
    let first: Vec<i64> = rig.muxing.audio(0).iter().map(|seen| seen.pts).collect();
    assert!(first.contains(&47_104) && !first.contains(&48_128));
    // Files after the first start mid-stream: no priming.
    for (file, priming) in [(0, PRIMING), (1, 0), (3, 0)] {
        let primings: Vec<u32> = rig
            .muxing
            .tracks(file)
            .iter()
            .filter_map(|track| match track {
                TrackConfig::Audio(audio) => Some(audio.priming_samples),
                TrackConfig::Video(_) => None,
            })
            .collect();
        assert_eq!(primings, [priming, priming], "file {file}");
    }
}

#[test]
fn an_old_file_stays_open_until_late_audio_has_passed_its_end() {
    let mut rig = Rig::new(limit(1), 1, 0);
    rig.video(0..31);
    // The split happened at frame 30, but audio has only come to 0.5 s.
    let mut sample = 0;
    while sample < 24_000 {
        rig.write(1, audio(sample));
        sample += BLOCK;
    }
    assert!(rig.files().is_empty(), "file 1 waits for its audio");
    while sample < 48_000 + BLOCK {
        rig.write(1, audio(sample));
        sample += BLOCK;
    }
    let files = rig.files();
    assert_eq!(files.len(), 1, "file 1 is finished once audio passed 1 s");
    assert!(files[0].summary.is_some());
    assert_eq!(rig.muxing.audio(1).len(), 1, "48,128 went to file 2");
    finished(&rig.finish());
}

#[test]
fn the_end_mark_stays_in_the_file_of_the_packet_it_announces() {
    // The sound ends just after the keyframe that starts file 2 (48,000),
    // inside a packet that started before it (ADR-0310).
    let mut rig = Rig::new(limit(1), 1, 0);
    rig.video(0..31);
    let last = 47_500;
    rig.write(1, audio(last - BLOCK));
    let (last_at, end) = (Timestamp::new(last, 48_000), Timestamp::new(48_100, 48_000));
    rig.write(1, EncodedPacket::audio_end(last_at, end));
    assert!(rig.files().is_empty(), "file 1 waits for its last packet");
    rig.write(1, audio(last));
    rig.mux().close_track(1).unwrap();
    finished(&rig.finish());

    let written = |file| -> Vec<i64> { rig.muxing.audio(file).iter().map(|s| s.pts).collect() };
    assert_eq!(written(0), [last - BLOCK, 48_100, last]);
    assert_eq!(written(1), Vec::<i64>::new());
}

#[test]
fn a_file_that_cannot_be_opened_is_asked_for_again_at_the_next_keyframe() {
    let frames = 70;
    let mut rig = Rig::new(limit(1), 2, 1);
    for (track, packet) in interleaved(frames, 4_800, 4_800) {
        rig.write(track, packet);
    }
    for track in 0..3 {
        rig.mux().close_track(track).unwrap();
    }
    finished(&rig.finish());

    assert_eq!(
        *rig.asked.lock().unwrap(),
        [2, 2],
        "refused, then asked again"
    );
    assert_eq!(rig.log.lock().unwrap().open_failures, 1);
    let starts: Vec<i64> = rig.frames().iter().map(|file| file[0]).collect();
    assert_eq!(starts, [0, 45], "refused at 30, opened at 45");
    assert_eq!(rig.frames().concat(), (0..frames).collect::<Vec<_>>());
    check_audio(&rig, frames);
}

#[test]
fn a_size_limit_routes_audio_that_comes_early_or_late() {
    let frames = 100;
    // Reached about three frames before a keyframe, closer than track 1
    // leads the video: audio past that keyframe has come already.
    let limits = SplitLimits {
        max_bytes: Some((KEY_BYTES * 3 + INTER_BYTES * 40) as u64),
        max_duration: None,
    };
    let mut rig = Rig::new(limits, 2, 0);
    for (track, packet) in interleaved(frames, 9_600, 14_400) {
        rig.write(track, packet);
    }
    for track in 0..3 {
        rig.mux().close_track(track).unwrap();
    }
    finished(&rig.finish());

    let starts: Vec<i64> = rig.frames().iter().map(|file| file[0]).collect();
    println!("files start at frames {starts:?}");
    assert!(starts.len() >= 3, "{starts:?}");
    assert_eq!(rig.frames().concat(), (0..frames).collect::<Vec<_>>());
    check_audio(&rig, frames);
}

/// Opens the keeping muxer's files, except the first one asked, whose
/// container refuses every packet.
#[derive(Debug)]
struct RefusingFirst {
    inner: Arc<KeepingMuxing>,
    refused: AtomicBool,
}

#[derive(Debug)]
struct Refusing;

impl ContainerWriter for Refusing {
    fn write_packet(
        &mut self,
        _track: TrackIndex,
        _packet: &EncodedPacket,
    ) -> Result<(), MuxError> {
        Err(MuxError::InvalidPacket("refused".into()))
    }

    fn finish(&mut self) -> Result<MuxSummary, MuxError> {
        Ok(MuxSummary::default())
    }

    fn checkpoint(&self) -> crate::ports::muxing::Checkpoint {
        crate::ports::muxing::Checkpoint::default()
    }

    fn sync(&mut self) -> Result<(), MuxError> {
        Ok(())
    }
}

impl MuxingPort for RefusingFirst {
    fn supported_containers(&self) -> Vec<Container> {
        vec![Container::FMp4]
    }

    fn open(
        &self,
        container: Container,
        tracks: Vec<TrackConfig>,
        sink: crate::ports::muxing::MuxSink,
    ) -> Result<Box<dyn ContainerWriter>, MuxError> {
        if self.refused.swap(true, Ordering::SeqCst) {
            self.inner.open(container, tracks, sink)
        } else {
            Ok(Box::new(Refusing))
        }
    }
}

#[test]
fn a_container_that_refuses_the_keyframe_is_retried_at_the_next_one() {
    let frames = 70;
    let mut rig = Rig::over(limit(1), 1, 0, |inner| {
        Arc::new(RefusingFirst {
            inner,
            refused: AtomicBool::new(false),
        })
    });
    for (track, packet) in interleaved(frames, 4_800, 4_800)
        .into_iter()
        .filter(|(track, _)| *track < 2)
    {
        rig.write(track, packet);
    }
    for track in 0..2 {
        rig.mux().close_track(track).unwrap();
    }
    finished(&rig.finish());

    assert_eq!(*rig.asked.lock().unwrap(), [2, 2]);
    assert_eq!(rig.log.lock().unwrap().open_failures, 1);
    let starts: Vec<i64> = rig.frames().iter().map(|file| file[0]).collect();
    assert_eq!(starts, [0, 45], "refused at 30, started at 45");
    assert_eq!(rig.frames().concat(), (0..frames).collect::<Vec<_>>());
    let numbers: Vec<u32> = rig.files().iter().map(|file| file.number).collect();
    assert_eq!(numbers, [1, 2], "the refused container is not a file");
}

#[test]
fn a_cancel_keeps_every_open_file_readable() {
    let mut rig = Rig::new(limit(1), 1, 0);
    rig.video(0..40);
    rig.write(1, audio(0));
    let report = rig.cancel();
    match report.exit {
        MuxLoopExit::Cancelled(Some(summary)) => assert_eq!(summary.samples, 40),
        other => panic!("expected a cancelled recording, got {other:?}"),
    }
    let files = rig.files();
    assert_eq!(
        files.len(),
        2,
        "the file waiting for audio and the current one"
    );
    assert!(files.iter().all(|file| file.summary.is_some()));
}

#[test]
fn held_audio_is_bounded_when_no_keyframe_comes() {
    let mut rig = Rig::new(limit(1), 1, 0);
    rig.write(VIDEO, video(0, true));
    for index in 1..31 {
        rig.write(VIDEO, video(index, false));
    }
    // No keyframe after the limit: audio past 1 s is held, up to the bound.
    let packets = i64::try_from(MAX_HELD_AUDIO).unwrap() + 100;
    for packet in 0..packets {
        rig.write(1, audio(48_000 + packet * BLOCK));
    }
    assert!(rig.mux().held.len() < 100, "held {}", rig.mux().held.len());
    finished(&rig.finish());
    assert_eq!(rig.muxing.opened(), 1);
    assert_eq!(rig.muxing.audio(0).len(), usize::try_from(packets).unwrap());
}

/// Makes a keyframe only when asked, after the first frame.
#[derive(Debug)]
struct OnRequest {
    config: VideoEncoderConfig,
    requested: bool,
    pending: Vec<EncodedPacket>,
}

impl VideoEncoder for OnRequest {
    fn feed(&mut self, frame: &VideoFrame) -> Result<(), EncoderError> {
        let keyframe = self.pending.is_empty() && frame.pts().ticks == 0 || self.requested;
        self.requested = false;
        let mut packet = video(frame.pts().ticks, keyframe);
        packet.pts = frame.pts();
        packet.dts = frame.pts();
        self.pending.push(packet);
        Ok(())
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        out.append(&mut self.pending);
        Ok(())
    }

    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        self.drain(out)
    }

    fn request_keyframe(&mut self) {
        self.requested = true;
    }

    fn config(&self) -> &VideoEncoderConfig {
        &self.config
    }
}

fn encoder_config() -> VideoEncoderConfig {
    VideoEncoderConfig {
        codec: VideoCodec::H264,
        input_pixel_format: fakes::CANVAS.pixel_format,
        width: fakes::CANVAS.width,
        height: fakes::CANVAS.height,
        frame_rate: FrameRate::FPS_30,
        color_space: fakes::CANVAS.color_space,
        rate_control: RateControlMode::ConstantQuantization { qp: 30 },
        gop: GopConfig::streaming_default(30),
        preset: QualityPreset::Balanced,
        latency: LatencyMode::ZeroLatency,
    }
}

fn frame(index: i64) -> VideoFrame {
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width: 1,
        height: 1,
        stride: 4,
        data: Arc::from(vec![0_u8; 4].into_boxed_slice()),
        color_space: ColorSpace::SRGB,
        pts: frame_time(index),
    }
}

fn keyframes(encoder: &mut SplitKeyframes, range: std::ops::Range<i64>) -> Vec<i64> {
    let mut out = Vec::new();
    for index in range {
        encoder.feed(&frame(index)).unwrap();
    }
    encoder.drain(&mut out).unwrap();
    out.iter()
        .filter(|packet| packet.is_keyframe)
        .map(|packet| packet.pts.ticks)
        .collect()
}

#[test]
fn the_encoder_is_asked_for_a_keyframe_where_each_file_starts() {
    let signal = Arc::new(KeyframeSignal::default());
    let inner = Box::new(OnRequest {
        config: encoder_config(),
        requested: false,
        pending: Vec::new(),
    });
    let mut encoder = SplitKeyframes::new(inner, Arc::clone(&signal), Some(Duration::from_secs(1)));
    assert_eq!(keyframes(&mut encoder, 0..70), [0, 30, 60]);

    // A size limit reached: the next frame.
    signal.want();
    assert_eq!(keyframes(&mut encoder, 70..72), [70]);
    // The mux thread started a file there: a second later.
    signal.started(frame_time(70));
    assert_eq!(keyframes(&mut encoder, 72..101), [100]);
}

// ---------------------------------------------------------------------------
// Whole recordings
// ---------------------------------------------------------------------------

/// A canvas that hands frames on unchanged.
#[derive(Debug)]
struct PassThrough;

impl FrameConverter for PassThrough {
    fn canvas(&self) -> CanvasFormat {
        fakes::CANVAS
    }

    fn convert(&mut self, frame: &VideoFrame) -> Result<VideoFrame, CompositorError> {
        Ok(frame.clone())
    }
}

fn recording_plan() -> RecordingPlan {
    RecordingPlan {
        id: RecordingSessionId::from_raw(7),
        title: "split".into(),
        source: source(),
        capture: VideoCaptureConfig::default(),
        encoder_backend: BackendId::new("fake"),
        encoder: encoder_config(),
        repeat_after: None,
        container: Container::FMp4,
        sync_policy: SyncPolicy::Never,
        packet_queue_capacity: 64,
        drain_timeout: Duration::from_secs(10),
    }
}

/// The source the manual capture stands for.
fn source() -> VideoCaptureSourceDescriptor {
    VideoCaptureSourceDescriptor {
        id: CaptureSourceId::new("test:manual"),
        kind: VideoSourceKind::SyntheticTest,
        display_name: "manual".into(),
        native_resolution: Some((fakes::CANVAS.width, fakes::CANVAS.height)),
        max_frame_rate: None,
        supports_hdr: false,
        has_audio: false,
    }
}

fn recording_audio(engine: &Arc<FakeEngine>, encoding: &Arc<FakeEncoding>) -> RecordingAudio {
    let tracks = (1..=2)
        .map(|number| AudioTrackPlan {
            tap: TapId::Track(AudioTrackId::from_raw(number)),
            name: format!("Track {number}"),
            language: *b"und",
            default: number == 1,
            encoder: AudioEncoderConfig {
                codec: AudioCodec::Aac,
                sample_rate: 48_000,
                channels: 2,
                bitrate_kbps: 160,
            },
            frame_samples: AAC_FRAME_SAMPLES,
        })
        .collect();
    RecordingAudio {
        plan: AudioRecordingPlan::new(BackendId::new("fake"), tracks),
        engine: Arc::clone(engine) as Arc<dyn AudioEnginePort>,
        hub: Arc::new(AudioEncodeHub::new(
            Arc::clone(encoding) as Arc<dyn EncodingPort>
        )),
    }
}

fn video_written(muxing: &KeepingMuxing) -> usize {
    (0..muxing.opened()).map(|file| muxing.len(file)).sum()
}

/// Samples at 48 kHz in `frames` frames at 30 fps.
fn samples(frames: i64) -> i64 {
    frames * 1600
}

#[test]
fn a_paused_recording_splits_on_its_recorded_time_with_audio_whole() {
    let capture = ManualCapture::default();
    let encoding = Arc::new(FakeEncoding::default());
    let muxing = Arc::new(KeepingMuxing::default());
    let engine = Arc::new(FakeEngine::default());
    let clock = Arc::new(ManualMediaClock::new());
    let asked = Asked::default();
    let split = SplitPlan {
        limits: limit(1),
        next: naming(&asked, 0),
        muxing: Arc::clone(&muxing) as Arc<dyn MuxingPort>,
    };
    let mut recording = futures::executor::block_on(Recording::start_split(
        recording_plan(),
        Some(recording_audio(&engine, &encoding)),
        split,
        Arc::clone(&clock) as Arc<dyn openrecord_media_core::MediaClock>,
        &capture,
        &*encoding,
        Box::new(PassThrough),
        output(),
    ))
    .expect("the split recording starts");
    wait_until("both taps to open", || engine.taps() == 2);

    // 40 frames, then a pause over frames 40 to 59, then 40 more. Audio
    // is captured after its time: no block that reaches past a press is
    // fed before the press.
    assert_eq!(capture.feed(40), 40);
    engine.feed_until(samples(40) - AUDIO_BLOCK);
    wait_until("39 frames to be written", || video_written(&muxing) >= 39);
    clock.set(frame_time(40)).unwrap();
    recording.pause().unwrap();
    assert_eq!(capture.feed(20), 20);
    engine.feed_until(samples(60) - AUDIO_BLOCK);
    clock.set(frame_time(60)).unwrap();
    recording.resume().unwrap();
    assert_eq!(capture.feed(40), 40);
    engine.feed_until(samples(100));
    let SplitRecordingReport {
        report,
        files,
        open_failures,
    } = recording.stop_split().unwrap();

    assert_eq!(report.state, RecordingState::Stopped, "{report:?}");
    assert_eq!(open_failures, 0);
    assert_eq!(*asked.lock().unwrap(), [2, 3]);
    assert_eq!(files.len(), 3);
    let spans: Vec<(Option<Timestamp>, Option<Timestamp>)> =
        files.iter().map(|file| (file.start, file.end)).collect();
    println!("files: {spans:?}");
    // The recorded timeline has 80 frames; files start at 1 s and 2 s of
    // it, so the second file holds both sides of the pause.
    let ticks = |at: Option<Timestamp>| at.map(|at| at.rescale(30).unwrap().ticks);
    assert_eq!(
        files
            .iter()
            .map(|file| ticks(file.start))
            .collect::<Vec<_>>(),
        [Some(0), Some(30), Some(60)]
    );
    let video: Vec<Vec<(i64, bool)>> = (0..3).map(|file| muxing.file(file)).collect();
    assert!(
        video.iter().all(|file| file[0].1),
        "each file starts on a keyframe"
    );
    let counts: Vec<usize> = video.iter().map(Vec::len).collect();
    assert_eq!(counts, [30, 30, 20]);
    let all: Vec<i64> = video.concat().iter().map(|(dts, _)| *dts).collect();
    let step = all[1] - all[0];
    assert!(
        all.windows(2).all(|pair| pair[1] - pair[0] == step),
        "no frame lost or repeated: {all:?}"
    );

    // Each track: contiguous from the first file to the last, each packet
    // in the file whose span holds it.
    for track in [1, 2] {
        let mut next: Option<i64> = None;
        for (index, file) in files.iter().enumerate() {
            for seen in muxing
                .audio(index)
                .iter()
                .filter(|seen| seen.track == track)
            {
                let at = Timestamp::new(seen.pts, 48_000);
                if index > 0 {
                    assert!(
                        !before(at, file.start.unwrap()),
                        "track {track}: {at} early"
                    );
                }
                if let Some(end) = file.end {
                    assert!(before(at, end), "track {track}: {at} late in file {index}");
                }
                if let Some(expected) = next {
                    assert_eq!(seen.pts, expected, "track {track}: a gap or an overlap");
                }
                next = Some(seen.pts + seen.samples);
            }
        }
        assert_eq!(next, Some(samples(80)), "track {track} ends with the video");
    }
}

#[test]
fn a_recording_without_limits_is_refused_before_anything_opens() {
    let capture = ManualCapture::default();
    let encoding = FakeEncoding::default();
    let muxing = Arc::new(KeepingMuxing::default());
    let split = SplitPlan {
        limits: SplitLimits::default(),
        next: naming(&Asked::default(), 0),
        muxing: Arc::clone(&muxing) as Arc<dyn MuxingPort>,
    };
    let started = futures::executor::block_on(Recording::start_split(
        recording_plan(),
        None,
        split,
        Arc::new(ManualMediaClock::new()),
        &capture,
        &encoding,
        Box::new(PassThrough),
        output(),
    ));
    assert!(matches!(started, Err(RecordingError::InvalidPlan(_))));
    assert_eq!(muxing.opened(), 0);
    assert_eq!(capture.opens.load(Ordering::SeqCst), 0);
}

#[test]
fn a_recording_that_is_not_split_reports_no_file() {
    let capture = ManualCapture::default();
    let encoding = FakeEncoding::default();
    let muxing = KeepingMuxing::default();
    let recording = futures::executor::block_on(Recording::start(
        recording_plan(),
        Arc::new(ManualMediaClock::new()),
        &capture,
        &encoding,
        Box::new(PassThrough),
        &muxing,
        output(),
    ))
    .unwrap();
    assert!(recording.split_log().is_none());
    assert_eq!(capture.feed(5), 5);
    let report = recording.stop_split().unwrap();
    assert_eq!(report.files, []);
    assert_eq!(report.report.state, RecordingState::Stopped);
    assert_eq!(muxing.len(0), 5);
}

//! A recording whose encoder takes several times as long for a picture as
//! the picture lasts (ADR-0349), through the app's own launcher and the
//! meters the window reads: pictures are left out, the bar's meters count
//! them while it records, the window has something to tell, and the sound
//! and the file stay right.

use openrecord_application::ports::encoding::{
    AudioEncoder, AudioEncoderConfig, BackendDescriptor, Bytes, EncodedPacket, EncoderError,
    EncodingPort, VideoEncoder,
};
use openrecord_application::ports::resources::DroppedFrames;
use openrecord_application::services::program_output::ProgramOutputs;
use openrecord_application::services::software_encoding::KeepUp;
use openrecord_ui::UiServices;

use super::*;
use crate::stats::{with_meters_of, OwnRecordings};

/// What each picture takes at least: four pictures a second of the 30.
const EACH: Duration = Duration::from_millis(250);

/// rav1e, slow whatever the machine is.
#[derive(Debug)]
struct Slow(Box<dyn VideoEncoder + Send>);

impl VideoEncoder for Slow {
    fn feed(&mut self, frame: &VideoFrame) -> Result<(), EncoderError> {
        std::thread::sleep(EACH);
        self.0.feed(frame)
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        self.0.drain(out)
    }

    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        self.0.flush(out)
    }

    fn request_keyframe(&mut self) {
        self.0.request_keyframe();
    }

    fn config(&self) -> &VideoEncoderConfig {
        self.0.config()
    }

    fn codec_config(&self) -> Option<Bytes> {
        self.0.codec_config()
    }
}

struct SlowEncoding;

#[async_trait]
impl EncodingPort for SlowEncoding {
    async fn describe_backends(&self) -> Result<Vec<BackendDescriptor>, ApplicationError> {
        Rav1eBackend.describe_backends().await
    }

    async fn open_video_encoder(
        &self,
        backend: &BackendId,
        config: VideoEncoderConfig,
    ) -> Result<Box<dyn VideoEncoder + Send>, EncoderError> {
        let encoder = Rav1eBackend.open_video_encoder(backend, config).await?;
        Ok(Box::new(Slow(encoder)))
    }

    async fn open_audio_encoder(
        &self,
        backend: &BackendId,
        config: AudioEncoderConfig,
    ) -> Result<Box<dyn AudioEncoder + Send>, EncoderError> {
        Rav1eBackend.open_audio_encoder(backend, config).await
    }
}

struct SlowVideo;

impl VideoSide for SlowVideo {
    fn setup(&self) -> Result<String, String> {
        PatternVideo.setup()
    }

    fn name(&self) -> &'static str {
        "slow-test-pattern"
    }

    fn open(&self, clock: &Arc<dyn MediaClock>, session: u64) -> Result<VideoParts, LaunchError> {
        let mut parts = PatternVideo.open(clock, session)?;
        parts.encoding = Box::new(SlowEncoding);
        Ok(parts)
    }
}

/// No program pipeline runs beside the recording.
struct NoProgram;

impl openrecord_application::services::program_output::ProgramLauncher for NoProgram {
    fn setup(&self) -> Result<String, String> {
        Err("Nothing to capture in a test.".to_owned())
    }

    fn launch(
        &self,
        _rate: openrecord_application::services::program_output::ProgramRate,
    ) -> Result<openrecord_application::services::program_output::ProgramPipeline, String> {
        Err("Nothing to capture in a test.".to_owned())
    }
}

#[test]
fn a_recording_its_encoder_does_not_keep_up_with_is_told_and_keeps_its_sound() {
    if !mf_available() {
        return;
    }
    let scratch = Scratch::new("slow-encoder");
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let backend = devices();
    let feeder = Feeder::start(backend.clone(), Arc::clone(&clock));
    let audio = Arc::new(
        AppAudio::start(
            engine_parts(&backend, &clock),
            Some(saved_routing(&scratch.0)),
            AudioEncoders::platform(),
        )
        .with_hold_blocks(30_000),
    );
    let own = Arc::new(OwnRecordings::default());
    let mut services = UiServices::in_memory();
    let outputs = Arc::new(ProgramOutputs::new(
        Arc::new(NoProgram),
        Arc::new(openrecord_muxing::Muxer::default()),
    ));
    with_meters_of(&mut services, &audio, &outputs, None, Arc::clone(&own));
    let dropped = || services.output_meters.sample().dropped;

    let (reports_tx, reports) = mpsc::channel::<AudioRecordingReport>();
    let recorder = recorder(
        AvLauncher::new(SlowVideo, Some(Arc::clone(&audio)), Arc::clone(&clock))
            .counted_in(Arc::clone(&own))
            .with_audio_reports(reports_tx),
        &scratch.0,
    );
    wait_for_streams(&backend, 2);
    assert_eq!(dropped(), None, "nothing records yet");
    recorder.start().expect("the recording starts");

    // What the window does each second, sooner here: it has something to
    // tell once enough readings show the encoder behind.
    let mut keep_up = KeepUp::default();
    let deadline = Instant::now() + Duration::from_secs(120);
    let behind = loop {
        assert!(Instant::now() < deadline, "nothing was told");
        std::thread::sleep(Duration::from_millis(300));
        let now = dropped();
        assert!(now.is_some(), "a running recording is counted");
        if let Some(behind) = keep_up.read(now) {
            break behind;
        }
    };
    println!("{}% of the pictures are left out", behind.percent);
    assert!(behind.percent > 50, "{behind:?}");
    // The encoder's own figures move while it records, not at its end only.
    let encoded = own.progress();
    assert_eq!(encoded.len(), 1, "one recording runs");
    assert!(encoded[0].frames_encoded > 0, "{encoded:?}");
    assert!(encoded[0].latency.max() >= Some(EACH), "{encoded:?}");
    let DroppedFrames { lost, .. } = dropped().unwrap();
    let file = recorder.stop().expect("the recording stops");
    assert_eq!(dropped(), None, "it stopped");
    assert_eq!(own.progress().len(), 0, "nothing encodes any more");
    drop(feeder);

    // The file is whole, and says no fewer pictures lost than the bar did.
    assert!(file.complete, "{file:?}");
    assert!(file.dropped >= lost, "{} and {lost}", file.dropped);
    let movie = fmp4::read(&std::fs::read(&file.path).unwrap()).expect("a readable file");
    let video = &movie.tracks[0];
    assert_eq!(video.samples.len() as u64, file.frames);
    // The pictures kept last as long as the recording: those left out make
    // the one before them stay, never the film run faster.
    let span: u64 = video.samples.iter().map(|s| u64::from(s.duration)).sum();
    #[allow(clippy::cast_precision_loss)]
    let seconds = span as f64 / f64::from(video.timescale);
    let lasted = file.recorded.as_secs_f64();
    println!("{seconds:.2} s of picture for {lasted:.2} s recorded");
    assert!(seconds > lasted - 1.5 && seconds < lasted + 0.5);
    // Not one sample is missing from the sound, which lasts as long.
    let report = reports.recv_timeout(Duration::from_secs(30)).unwrap();
    let samples = report.gate.end.unwrap() - report.gate.origin.unwrap();
    assert_eq!(
        u64::try_from(samples).unwrap() * u64::from(video.timescale),
        span * u64::from(RATE)
    );
    for track in &report.tracks {
        assert_eq!(
            i64::try_from(track.gate.samples_forwarded).unwrap(),
            samples
        );
        assert_eq!(track.gate.blocks_dropped_waiting, 0);
        assert!(track.gate.reached_end);
    }
    for (track, reported) in movie.tracks[1..].iter().zip(&report.tracks) {
        assert_eq!(track.samples.len() as u64, reported.packets);
    }
    check_routed_tracks(&movie, samples);
}

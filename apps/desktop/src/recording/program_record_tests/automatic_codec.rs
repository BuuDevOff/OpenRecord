//! The codec of a recording nobody chose one for (ADR-0435): AV1 on a card
//! that encodes it while nothing runs on the program's encoder, the usual
//! one in every other case, and never a word about it. The card is a
//! launcher that counts; the stream is a real one of the test program.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::ports::recorder::{RecordingCodec, ENCODER_NOT_STARTED};
use openrecord_application::services::recorder_space::SpaceValve;

use super::encoder_place::{Counted, Live};
use super::*;
use crate::recording::program_record::chosen_codec::AV1_BESIDE_STREAM;
use crate::recording::system::SETTING_REFUSED;

/// A graphics card that encodes AV1, or says why it does not.
#[derive(Default)]
struct Card {
    runs: Counted,
    refuses: Option<&'static str>,
    asked: AtomicUsize,
}

impl RecordingLauncher for Card {
    fn setup(&self) -> Result<String, String> {
        Ok("AV1 on the card.".into())
    }

    fn launch(&self, path: &Path) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        self.launch_in(path, RecordingContainer::FragmentedMp4)
    }

    fn launch_in(
        &self,
        path: &Path,
        container: RecordingContainer,
    ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        match self.refuses {
            Some(reason) => Err(LaunchError::Failed(reason.to_owned())),
            None => self.runs.launch_in(path, container),
        }
    }
}

/// The test program in H.264, on a computer with `card`.
struct OnCard {
    program: TestProgram,
    card: Option<Arc<Card>>,
}

impl ProgramLauncher for OnCard {
    fn setup(&self) -> Result<String, String> {
        ProgramLauncher::setup(&self.program)
    }

    fn launch(&self, rate: ProgramRate) -> Result<ProgramPipeline, String> {
        self.program.launch(rate)
    }

    /// Known, as for H.264, so that the clips can run.
    fn rate_control(&self, rate: ProgramRate) -> Option<RateControlMode> {
        matches!(rate, ProgramRate::Recording)
            .then_some(RateControlMode::ConstantQuality { quality: 40 })
    }
}

impl ProgramSide for OnCard {
    fn records(&self) -> bool {
        self.program.records()
    }

    fn setup(&self) -> Result<String, String> {
        ProgramSide::setup(&self.program)
    }

    fn video_codec(&self) -> VideoCodec {
        self.program.video_codec()
    }

    fn encode(&self) -> ProgramEncode {
        self.program.encode()
    }

    fn no_sound(&self) -> Option<NoSound> {
        None
    }

    fn canvas_note(&self) -> Option<String> {
        None
    }

    fn codec_launcher(
        self: Arc<Self>,
        codec: RecordingCodec,
        _valve: Option<SpaceValve>,
    ) -> Option<Arc<dyn RecordingLauncher>> {
        assert_eq!(codec, RecordingCodec::Av1, "nothing else is tried");
        self.card.clone().map(|card| card as _)
    }

    fn codec_setup(&self, codec: RecordingCodec) -> Option<Result<String, String>> {
        assert_eq!(codec, RecordingCodec::Av1, "nothing else is told");
        self.card.as_ref().map(|card| card.setup())
    }
}

struct Computer {
    recorder: ProgramRecorder,
    outputs: Arc<ProgramOutputs>,
    /// Where a recording in the usual codec starts.
    usual: Arc<Counted>,
    card: Option<Arc<Card>>,
    preferences: Arc<InMemoryPreferencesStore>,
}

impl Computer {
    /// Nothing saved, as at the first launch.
    fn with(card: Option<Card>) -> Self {
        let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
        let card = card.map(Arc::new);
        let program = Arc::new(OnCard {
            program: TestProgram {
                records: false,
                codec: VideoCodec::H264,
                ..TestProgram::new(&clock)
            },
            card: card.clone(),
        });
        let outputs = Arc::new(ProgramOutputs::new(
            Arc::clone(&program) as _,
            Arc::new(Muxer::default()),
        ));
        let usual = Arc::new(Counted::default());
        let preferences = Arc::new(InMemoryPreferencesStore::default());
        let recorder = ProgramRecorder::new(program, Arc::clone(&outputs), Arc::clone(&usual) as _)
            .with_codec_choice(Some(Arc::clone(&preferences) as _));
        Self {
            recorder,
            outputs,
            usual,
            card,
            preferences,
        }
    }

    fn record(&self, container: RecordingContainer) -> Box<dyn LaunchedRecording> {
        self.recorder
            .launch_in(Path::new("clip"), container)
            .expect("the recording starts")
    }

    /// Recordings started in AV1, and in the usual codec.
    fn started(&self) -> (usize, usize) {
        let av1 = self.card.as_ref();
        (
            av1.map_or(0, |card| card.runs.started.load(Ordering::SeqCst)),
            self.usual.started.load(Ordering::SeqCst),
        )
    }
}

#[test]
fn an_idle_card_records_in_av1_and_says_so_before() {
    let computer = Computer::with(Some(Card::default()));
    assert_eq!(computer.recorder.setup().unwrap(), "AV1 on the card.");
    for (at, container) in RecordingContainer::ALL.into_iter().enumerate() {
        let run = computer.record(container);
        assert_eq!(run.note(), None);
        run.stop().unwrap();
        assert_eq!(computer.started(), (at + 1, 0), "{container}");
    }
}

/// The recording began alone: Go Live opens its own encoder and leaves it.
#[test]
fn going_live_leaves_a_recording_in_av1_on_its_encoder() {
    let computer = Computer::with(Some(Card::default()));
    let run = computer.record(RecordingContainer::ClassicMp4);
    let live = Live::new();
    live.start(&computer.outputs);
    assert!(wait_until(Duration::from_secs(30), || live.sent() > 5));
    assert_eq!(run.note().as_deref(), Some(AV1_BESIDE_STREAM));
    assert_eq!(run.ended(), None);
    run.stop().unwrap();
    assert!(computer.outputs.is_streaming());
    computer.outputs.stop_stream().unwrap();
}

/// One encoder for the stream and the file costs less than two, whichever
/// codec the second is in.
#[test]
fn a_recording_started_while_live_takes_the_usual_codec() {
    let computer = Computer::with(Some(Card::default()));
    let live = Live::new();
    live.start(&computer.outputs);
    computer
        .record(RecordingContainer::ClassicMp4)
        .stop()
        .unwrap();
    assert_eq!(computer.started(), (0, 1));
    // WebM takes no H.264: only the card can write it.
    computer.record(RecordingContainer::WebM).stop().unwrap();
    assert_eq!(computer.started(), (1, 1));
    // Chosen, AV1 is recorded beside the stream as before.
    computer
        .preferences
        .save_recording_codec(RecordingCodec::Av1)
        .unwrap();
    computer
        .record(RecordingContainer::ClassicMp4)
        .stop()
        .unwrap();
    assert_eq!(computer.started(), (2, 1));

    computer.outputs.stop_stream().unwrap();
    computer
        .preferences
        .save_recording_codec(RecordingCodec::Automatic)
        .unwrap();
    computer
        .record(RecordingContainer::ClassicMp4)
        .stop()
        .unwrap();
    assert_eq!(computer.started(), (3, 1), "idle again");
}

/// The clips keep the program's encoder at work: the recording joins it.
#[test]
fn a_recording_beside_the_clips_takes_the_usual_codec() {
    let computer = Computer::with(Some(Card::default()));
    computer.outputs.start_clipping().expect("the clips start");
    computer
        .record(RecordingContainer::ClassicMp4)
        .stop()
        .unwrap();
    assert_eq!(computer.started(), (0, 1));
    computer.outputs.stop_clipping();
    computer
        .record(RecordingContainer::ClassicMp4)
        .stop()
        .unwrap();
    assert_eq!(computer.started(), (1, 1));
}

/// Nobody asked for AV1: a card that does not open it is not a problem to
/// tell.
#[test]
fn a_card_that_does_not_open_gives_the_usual_codec_without_a_word() {
    for refuses in [ENCODER_NOT_STARTED, SETTING_REFUSED] {
        let computer = Computer::with(Some(Card {
            refuses: Some(refuses),
            ..Card::default()
        }));
        let run = computer.record(RecordingContainer::ClassicMp4);
        assert_eq!(run.note(), None, "{refuses}");
        run.stop().unwrap();
        assert_eq!(computer.started(), (0, 1), "{refuses}");
    }
    // Any other reason would stop the usual recording too.
    let computer = Computer::with(Some(Card {
        refuses: Some("The disk is full."),
        ..Card::default()
    }));
    let refused = computer
        .recorder
        .launch_in(Path::new("clip"), RecordingContainer::ClassicMp4);
    assert_eq!(
        refused.err(),
        Some(LaunchError::Failed("The disk is full.".into()))
    );
    assert_eq!(computer.started(), (0, 0));
}

#[test]
fn without_such_a_card_or_when_chosen_the_usual_codec_is_recorded() {
    let computer = Computer::with(None);
    let run = computer.record(RecordingContainer::ClassicMp4);
    assert_eq!(run.note(), None);
    run.stop().unwrap();
    assert_eq!(computer.started(), (0, 1));
    assert_ne!(computer.recorder.setup().unwrap(), "AV1 on the card.");

    let computer = Computer::with(Some(Card::default()));
    computer
        .preferences
        .save_recording_codec(RecordingCodec::Usual)
        .unwrap();
    computer
        .record(RecordingContainer::ClassicMp4)
        .stop()
        .unwrap();
    assert_eq!(computer.started(), (0, 1));
    let card = computer.card.as_ref().unwrap();
    assert_eq!(card.asked.load(Ordering::SeqCst), 0);
}

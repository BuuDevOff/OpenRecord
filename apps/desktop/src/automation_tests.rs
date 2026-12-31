//! What the rules do in the app, over its real services and a control that
//! records nothing.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use openrecord_application::in_memory::{InMemoryAudioRoutingRepository, UnavailablePresetCodec};
use openrecord_application::ports::recorder::RecordedFile;
use openrecord_application::ports::streaming::DestinationStatus;
use openrecord_application::services::scene::SceneService;
use openrecord_domain::automation::Switch;
use openrecord_domain::canvas::Size;
use openrecord_domain::ids::{SceneId, SceneItemId};
use openrecord_domain::scene::{ChromaKey, SourceFilter};
use openrecord_domain::source::SourceKind;
use openrecord_domain::studio::StudioCanvas;

use super::*;

/// A Record control that writes nothing.
#[derive(Default)]
struct Control {
    on: AtomicBool,
    starts: AtomicUsize,
}

impl Recorder for Control {
    fn status(&self) -> RecorderStatus {
        if self.on.load(Ordering::SeqCst) {
            RecorderStatus::Recording {
                path: PathBuf::from("a.mp4"),
                recorded: Duration::ZERO,
                note: None,
                paused: false,
            }
        } else {
            RecorderStatus::Ready {
                setup: String::new(),
                last: None,
                problem: None,
            }
        }
    }

    fn start(&self) -> Result<PathBuf, RecorderError> {
        self.starts.fetch_add(1, Ordering::SeqCst);
        self.on.store(true, Ordering::SeqCst);
        Ok(PathBuf::from("a.mp4"))
    }

    fn stop(&self) -> Result<RecordedFile, RecorderError> {
        Err(RecorderError::NoScene)
    }

    fn pause(&self) -> Result<(), RecorderError> {
        Ok(())
    }

    fn resume(&self) -> Result<(), RecorderError> {
        Ok(())
    }
}

#[derive(Default)]
struct Clips(Mutex<Vec<ClipLength>>);

impl ReplaySaver for Clips {
    fn save(&self, length: ClipLength) -> Result<PathBuf, String> {
        self.0.lock().unwrap().push(length);
        Err("The replay is empty.".to_owned())
    }
}

struct Rig {
    actions: AppActions,
    scenes: Arc<SceneService>,
    recorder: Arc<Control>,
    clips: Arc<Clips>,
    game: SceneId,
    chat: SceneId,
    item: SceneItemId,
}

fn rig() -> Rig {
    let scenes = Arc::new(SceneService::in_memory());
    let game = scenes.add_scene(Some("Game")).unwrap();
    let color = SourceKind::Color {
        rgba: 0xff,
        size: Size::new(8, 8),
    };
    let (_, item) = scenes.add_source(game, color, Some("Camera")).unwrap();
    let key = SourceFilter::ChromaKey(ChromaKey::default());
    scenes.add_item_filter(game, item, key).unwrap();
    let chat = scenes.add_scene(Some("Chat")).unwrap();
    scenes.set_active(game).unwrap();
    let routing = AudioRoutingService::open(
        Arc::new(InMemoryAudioRoutingRepository::default()),
        Arc::new(UnavailablePresetCodec),
    )
    .unwrap();
    let (recorder, clips) = (Arc::new(Control::default()), Arc::new(Clips::default()));
    Rig {
        actions: AppActions {
            studio: Arc::new(StudioService::new(Arc::clone(&scenes))),
            routing: Some(Arc::new(routing)),
            recorder: Arc::clone(&recorder) as _,
            clips: Some(Arc::clone(&clips) as _),
        },
        scenes,
        recorder,
        clips,
        game,
        chat,
        item,
    }
}

impl Rig {
    fn scene(&self, id: SceneId) -> SceneRef {
        SceneRef::of(&self.scenes.snapshot(), id).unwrap()
    }

    fn item(&self) -> ItemRef {
        ItemRef::of(&self.scenes.snapshot(), self.game, self.item).unwrap()
    }

    fn filter(&self, place: usize) -> FilterRef {
        FilterRef {
            item: self.item(),
            place,
            kind: "chroma_key".to_owned(),
        }
    }

    fn held(&self) -> SceneItem {
        let scenes = self.scenes.snapshot();
        scenes.item(self.game, self.item).unwrap().clone()
    }

    fn pick(&self, canvases: CanvasTarget) -> Result<(), StepProblem> {
        let scene = self.scene(self.chat);
        self.actions
            .perform(&Command::PickScene { canvases, scene })
    }
}

#[test]
fn a_scene_goes_on_air_and_the_stage_follows_out_of_studio_mode() {
    let rig = rig();
    rig.pick(CanvasTarget::Both).unwrap();
    assert_eq!(rig.scenes.active(), Some(rig.chat));
    let studio = &rig.actions.studio;
    assert_eq!(studio.program(StudioCanvas::Mobile), Some(rig.chat));

    let rig = self::rig();
    rig.actions.studio.enter();
    rig.pick(CanvasTarget::Both).unwrap();
    let studio = &rig.actions.studio;
    assert_eq!(studio.program(StudioCanvas::Pc), Some(rig.chat));
    assert_eq!(studio.preview(StudioCanvas::Pc), Some(rig.game));
    assert_eq!(rig.scenes.active(), Some(rig.game), "the user works there");
}

#[test]
fn a_scene_that_is_gone_is_said_to_be() {
    let rig = rig();
    let scene = rig.scene(rig.chat);
    rig.scenes.remove_scene(rig.chat).unwrap();
    let canvases = CanvasTarget::Both;
    let done = rig.actions.perform(&Command::PickScene { canvases, scene });
    assert_eq!(done, Err(StepProblem::SceneGone));
}

#[test]
fn sources_and_filters_change_without_an_undo_step() {
    let rig = rig();
    let undo = rig.scenes.undo_depth();
    let toggle = |to| Command::ShowItem {
        item: rig.item(),
        to,
    };
    rig.actions.perform(&toggle(Switch::Toggle)).unwrap();
    assert!(!rig.held().visible);
    rig.actions.perform(&toggle(Switch::Toggle)).unwrap();
    assert!(rig.held().visible);
    let off = Command::SwitchFilter {
        filter: rig.filter(0),
        to: Switch::Toggle,
    };
    rig.actions.perform(&off).unwrap();
    assert!(rig.held().disabled_filters.contains(0));
    let settings = SourceFilter::ChromaKey(ChromaKey {
        similarity: 0.9,
        ..ChromaKey::default()
    });
    let set = Command::SetFilter {
        filter: rig.filter(0),
        settings: settings.clone(),
    };
    rig.actions.perform(&set).unwrap();
    assert_eq!(rig.held().filters, [settings]);
    assert_eq!(rig.scenes.undo_depth(), undo);
    let gone = Command::SwitchFilter {
        filter: rig.filter(1),
        to: Switch::On,
    };
    assert_eq!(rig.actions.perform(&gone), Err(StepProblem::FilterGone));
}

#[test]
fn a_fader_is_found_by_its_name_when_its_number_is_gone() {
    let rig = rig();
    let routing = rig.actions.routing.as_ref().unwrap();
    let input = routing.document().inputs[0].clone();
    let sound = SoundRef {
        target: SoundTarget::Input(openrecord_domain::audio_routing::InputId::from_raw(999)),
        name: input.name.clone(),
    };
    let strip = || routing.document().input(input.id).unwrap().strip;
    for (db, gain) in [(-60, 0.0), (0, 1.0), (24, MAX_GAIN)] {
        let volume = Command::SetVolume {
            sound: sound.clone(),
            db,
        };
        rig.actions.perform(&volume).unwrap();
        assert!((strip().gain - gain).abs() < 1e-3, "{db}: {}", strip().gain);
    }
    let to = Switch::On;
    let mute = Command::Mute { sound, to };
    rig.actions.perform(&mute).unwrap();
    assert!(strip().muted);
    assert!(!routing.can_undo());
    let sound = SoundRef {
        target: SoundTarget::Input(openrecord_domain::audio_routing::InputId::from_raw(999)),
        name: "Another".into(),
    };
    let gone = rig.actions.perform(&Command::Mute { sound, to });
    assert_eq!(gone, Err(StepProblem::SoundGone));
}

#[test]
fn a_recording_that_runs_is_not_started_again() {
    let rig = rig();
    for _ in 0..2 {
        rig.actions.perform(&Command::StartRecording).unwrap();
    }
    assert_eq!(rig.recorder.starts.load(Ordering::SeqCst), 1);
    let refused = rig.actions.perform(&Command::StopRecording);
    assert!(matches!(refused, Err(StepProblem::Refused(_))));
}

#[test]
fn a_clip_of_the_length_asked_for_is_saved() {
    let rig = rig();
    let saved = rig.actions.perform(&Command::SaveClip { length: Some(1) });
    let why = "The replay is empty.".to_owned();
    assert_eq!(saved, Err(StepProblem::Refused(why)));
    assert_eq!(*rig.clips.0.lock().unwrap(), [ClipLength::Short(1)]);
}

/// The channels of a stream, which says so when the test changes one, and
/// how many times they were read.
struct Channels {
    now: Mutex<Vec<DestinationStatus>>,
    reads: AtomicUsize,
    listened: AtomicUsize,
    tell: crossbeam_channel::Sender<DestinationStatus>,
    told: crossbeam_channel::Receiver<DestinationStatus>,
}

fn link(status: LinkStatus) -> DestinationStatus {
    DestinationStatus {
        destination: openrecord_domain::ids::DestinationId::from_raw(1),
        status,
        counters: openrecord_application::ports::streaming::OutputCounters::default(),
        live_for: None,
    }
}

impl Channels {
    fn new(now: Vec<DestinationStatus>) -> Arc<Self> {
        let (tell, told) = crossbeam_channel::bounded(8);
        Arc::new(Self {
            now: Mutex::new(now),
            reads: AtomicUsize::new(0),
            listened: AtomicUsize::new(0),
            tell,
            told,
        })
    }

    /// The first channel is `status` from now on, and the stream says so.
    fn change(&self, status: LinkStatus) {
        let one = link(status);
        self.now.lock().unwrap()[0] = one;
        self.tell.send(one).unwrap();
    }

    fn reads(&self) -> usize {
        self.reads.load(Ordering::SeqCst)
    }
}

impl StreamStatusPort for Channels {
    fn statuses(&self) -> Vec<DestinationStatus> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        self.now.lock().unwrap().clone()
    }

    fn subscribe(&self) -> crossbeam_channel::Receiver<DestinationStatus> {
        self.listened.fetch_add(1, Ordering::SeqCst);
        self.told.clone()
    }
}

#[test]
fn the_rules_see_the_stream_and_its_channels() {
    let channels = Channels::new(vec![link(LinkStatus::Connecting), link(LinkStatus::Idle)]);
    let mut links = Links::new(Arc::clone(&channels) as _);
    let at = Instant::now();
    let ready = LiveStatus::Ready { problem: None };
    let live = LiveStatus::Live { destinations: 2 };
    let recorder = Control::default();
    recorder.on.store(true, Ordering::SeqCst);
    let now = outputs_now(&recorder.status(), &ready, links.follow(false, at));
    assert!(now.recording && !now.paused && !now.live);
    assert_eq!(channels.reads(), 0, "not live: the channels are not read");
    assert_eq!(channels.listened.load(Ordering::SeqCst), 0);
    let now = outputs_now(&recorder.status(), &live, links.follow(true, at));
    assert!(now.live && !now.reconnecting && !now.failed);
    // A channel that drops is seen at the next read of the watch.
    let lost = openrecord_application::ports::streaming::StreamFailure::ConnectionLost;
    channels.change(LinkStatus::Failed { reason: lost });
    let now = outputs_now(&recorder.status(), &live, links.follow(true, at));
    assert!(now.live && now.failed && !now.reconnecting);
    // Off the air, nothing of the last stream is left.
    let now = outputs_now(&recorder.status(), &ready, links.follow(false, at));
    assert!(!now.live && !now.failed);
}

#[test]
fn the_channels_are_read_when_the_stream_tells_and_once_a_second() {
    let channels = Channels::new(vec![link(LinkStatus::Connecting)]);
    let start = Instant::now();
    let ticks = Arc::new(AtomicUsize::new(0));
    let clock = {
        let ticks = Arc::clone(&ticks);
        // Each read of the watch is 100 ms after the one before.
        Box::new(move || {
            let tick = ticks.fetch_add(1, Ordering::SeqCst);
            start + crate::recording::CONDITIONS_POLL * u32::try_from(tick).unwrap()
        })
    };
    let slot = RulesSlot::default();
    let mut told = outputs_told_at(slot, Arc::clone(&channels) as _, clock);
    let recorder = Control::default().status();
    let live = LiveStatus::Live { destinations: 1 };
    // Ten seconds on the air in which no channel changes.
    for _ in 0..100 {
        told(&recorder, &live);
    }
    let reads = channels.reads();
    println!("reads of the channels in 100 reads of the watch, 10 s on the air: {reads}");
    assert_eq!(reads, 10);
    // One that changes is read at the next read of the watch, once.
    let lost = openrecord_application::ports::streaming::StreamFailure::ConnectionLost;
    channels.change(LinkStatus::Failed { reason: lost });
    told(&recorder, &live);
    told(&recorder, &live);
    assert_eq!(channels.reads(), 11);
    // Off the air they are not read at all.
    let off_air = LiveStatus::Ready { problem: None };
    for _ in 0..100 {
        told(&recorder, &off_air);
    }
    assert_eq!(channels.reads(), 11);
    // The stream was listened to once, and is again at the next one.
    assert_eq!(channels.listened.load(Ordering::SeqCst), 1);
    told(&recorder, &live);
    assert_eq!(channels.listened.load(Ordering::SeqCst), 2);
    assert_eq!(channels.reads(), 12);
}

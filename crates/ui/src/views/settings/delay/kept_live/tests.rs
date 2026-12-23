//! The sources kept live on the Instant Delay page: the question names
//! every input, and the choice is saved only once it is answered, in
//! GPUI's test window over in-memory ports, nothing on screen.

use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

use gpui::{
    px, size, Entity, KeyDownEvent, KeyUpEvent, Keystroke, TestAppContext, VisualTestContext,
    WeakEntity, Window,
};
use openrecord_application::in_memory::{
    InMemoryAudioRoutingRepository, InMemoryDestinationRepository, InMemoryPreferencesStore,
    UnavailablePresetCodec,
};
use openrecord_application::ports::audio_routing::AudioRoutingRepository;
use openrecord_application::ports::destinations::DestinationRepository;
use openrecord_application::ports::preferences::{
    DelayPolicyPreferences, DelayProfile, PreferencesStore,
};
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_application::services::delay_live_audio::{KeptLive, LiveChoice};
use openrecord_application::ApplicationError;
use openrecord_domain::audio_routing::{
    AudioRoutingState, InputId, InputKind, MixRef, NodeRef, RoutingCommand, TapPoint,
};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_domain::stream::{Destination, Protocol};

use super::{heard_live, ANSWER, ASK_AGAIN, CHANNEL, INPUT};
use crate::locale::{Language, Locale};
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::settings::{SettingsCategory, SettingsView};

fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
}

struct Page {
    cx: VisualTestContext,
    view: Entity<SettingsView>,
    preferences: Arc<InMemoryPreferencesStore>,
    routing: Arc<AudioRoutingService>,
    mic: InputId,
}

/// The page over the default routing with a microphone, two channels and
/// `profile`.
fn open(profile: DelayProfile) -> Page {
    open_over(profile, Arc::new(InMemoryAudioRoutingRepository::default()))
}

/// [`open`], the routing kept in `repository`.
fn open_over(profile: DelayProfile, repository: Arc<dyn AudioRoutingRepository>) -> Page {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    preferences
        .save_delay_policy(DelayPolicyPreferences {
            profile,
            ..DelayPolicyPreferences::DEFAULT
        })
        .unwrap();
    let routing =
        Arc::new(AudioRoutingService::open(repository, Arc::new(UnavailablePresetCodec)).unwrap());
    let add = routing
        .draft()
        .add_input_command("Headset", InputKind::DefaultCapture);
    routing.edit(&add).unwrap();
    let mic = routing.document().inputs.last().unwrap().id;
    let destinations = Arc::new(InMemoryDestinationRepository::default());
    for (id, name) in [(1, "nova_plays"), (2, "friends")] {
        destinations
            .upsert(Destination {
                id: DestinationId::from_raw(id),
                platform: PlatformId::new("custom"),
                channel: name.into(),
                protocol: Protocol::Rtmp,
                ingest_url: Some("rtmp://127.0.0.1/live".into()),
                enabled: true,
            })
            .unwrap();
    }
    let mut app = TestAppContext::single();
    let mut services = UiServices {
        preferences: Arc::clone(&preferences) as Arc<dyn PreferencesStore>,
        destinations: destinations as Arc<dyn DestinationRepository>,
        ..UiServices::in_memory()
    };
    services.audio.routing = Some(Arc::clone(&routing));
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    app.set_global(Locale::from_system_tags(["en-US"]));
    let window = app.open_window(size(px(1280.0), px(900.0)), |_, cx| {
        SettingsView::new(WeakEntity::new_invalid(), cx)
    });
    let view = window.root(&mut app).expect("the window's root");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    view.update(&mut cx, |view, cx| {
        view.select(SettingsCategory::InstantDelay, cx);
    });
    for _ in 0..3 {
        frame(&mut cx);
    }
    Page {
        cx,
        view,
        preferences,
        routing,
        mic,
    }
}

impl Page {
    fn has(&self, kind: &str, id: u64) -> bool {
        self.view
            .read_with(&self.cx, |view, _| view.focus.existing(kind, id).is_some())
    }

    /// Give the control the focus and press Enter.
    fn press(&mut self, kind: &str, id: u64) {
        let focus = self
            .view
            .read_with(&self.cx, |view, _| view.focus.existing(kind, id))
            .unwrap_or_else(|| panic!("{kind} {id} is not drawn"));
        self.cx.update(|window, cx| window.focus(&focus, cx));
        frame(&mut self.cx);
        let keystroke = Keystroke::parse("enter").unwrap();
        self.cx.simulate_event(KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        });
        self.cx.simulate_event(KeyUpEvent { keystroke });
        frame(&mut self.cx);
        frame(&mut self.cx);
    }

    fn asking(&self) -> bool {
        self.view
            .read_with(&self.cx, |view, _| view.delay.live.is_asking())
    }

    /// Whether the saved choice keeps the microphone live for a delayed
    /// `channel`, as Go Live resolves it.
    fn live_on(&self, channel: u64) -> bool {
        let Some(saved) = self.preferences.delay_live().unwrap() else {
            return false;
        };
        let channel = DestinationId::from_raw(channel);
        let mut document = self.routing.document();
        document.routes.streaming = Some(MixRef::Bus(document.master().unwrap().id));
        let command = document.connect_command(
            NodeRef::Input(self.mic),
            NodeRef::Bus(document.master().unwrap().id),
            TapPoint::PostFader,
        );
        command.apply(&mut document).unwrap();
        LiveChoice::resolve_saved(
            &saved,
            &document,
            DelayProfile::Balanced,
            &[(channel, StreamDelay::MAX)],
        )
        .is_ok_and(|plan| plan.live_inputs().contains(&self.mic))
    }
}

#[test]
fn a_source_is_kept_live_only_once_the_warning_is_answered() {
    let mut page = open(DelayProfile::Balanced);
    let mic = page.mic.get();
    page.press(INPUT, mic);
    assert!(page.asking());
    assert_eq!(page.preferences.delay_live().unwrap(), None, "not yet");
    // The safe answer comes first.
    page.press(ANSWER, 0);
    assert!(!page.asking());
    assert_eq!(page.preferences.delay_live().unwrap(), None);

    page.press(INPUT, mic);
    page.press(ANSWER, 1);
    let saved = page.preferences.delay_live().unwrap().expect("saved");
    assert_eq!(
        saved
            .warned
            .iter()
            .map(|input| input.name.as_str())
            .collect::<Vec<_>>(),
        ["Headset"]
    );
    assert!(page.live_on(1) && page.live_on(2));

    // One channel fewer is less heard live: no question.
    page.press(CHANNEL, 2);
    assert!(!page.asking());
    assert!(page.live_on(1) && !page.live_on(2));

    // The input is called something else since: asked again, and nothing
    // is live meanwhile.
    let mut renamed = page
        .routing
        .document()
        .inputs
        .into_iter()
        .find(|input| input.id == page.mic)
        .unwrap();
    renamed.name = "Team voice".into();
    page.routing
        .edit(&RoutingCommand::UpdateInput(Box::new(renamed)))
        .unwrap();
    frame(&mut page.cx);
    page.view.update(&mut page.cx, |_, cx| cx.notify());
    frame(&mut page.cx);
    assert!(!page.live_on(1));
    page.press(ASK_AGAIN, 0);
    page.press(ANSWER, 1);
    assert!(page.live_on(1));

    page.press(INPUT, mic);
    assert!(!page.asking(), "taking a source away is never asked");
    assert!(!page.live_on(1));
}

#[test]
fn the_competitive_profile_offers_no_source_to_keep_live() {
    let page = open(DelayProfile::Competitive);
    assert!(!page.has(INPUT, page.mic.get()));
}

#[test]
fn the_question_names_the_microphones_first() {
    use openrecord_application::ports::preferences::DelayLivePreferences;

    let page = open(DelayProfile::Balanced);
    let document = page.routing.document();
    let choice = DelayLivePreferences {
        kept: document
            .inputs
            .iter()
            .map(|input| KeptLive::Input(input.id))
            .collect(),
        ..DelayLivePreferences::default()
    };
    let desktop = document.inputs[0].name.clone();
    assert_eq!(
        heard_live(&choice, &document, Language::English),
        ["Headset (microphone)".to_owned(), desktop]
    );
}

/// A routing store whose saves wait, once the test gave it a gate: each
/// says that it waits, then waits for a message.
#[derive(Default)]
struct SlowStore {
    kept: InMemoryAudioRoutingRepository,
    gate: Mutex<Option<(mpsc::Sender<()>, mpsc::Receiver<()>)>>,
}

impl AudioRoutingRepository for SlowStore {
    fn load(&self) -> Result<AudioRoutingState, ApplicationError> {
        self.kept.load()
    }

    fn save(&self, state: &AudioRoutingState) -> Result<(), ApplicationError> {
        if let Some((waiting, gate)) = self.gate.lock().unwrap().take() {
            waiting.send(()).unwrap();
            let _ = gate.recv();
        }
        self.kept.save(state)
    }
}

#[test]
fn the_page_draws_and_asks_while_the_routing_is_held() {
    let (say, drawn) = mpsc::channel();
    let (release, gate) = mpsc::channel();
    // The page lives on a thread of its own, so that one that waits fails
    // the test rather than hangs it.
    let page = std::thread::spawn(move || {
        let store = Arc::new(SlowStore::default());
        let mut page = open_over(DelayProfile::Balanced, Arc::clone(&store) as _);
        let (waiting, waits) = mpsc::channel();
        *store.gate.lock().unwrap() = Some((waiting, gate));
        let routing = Arc::clone(&page.routing);
        let edit = std::thread::spawn(move || {
            let add = routing
                .draft()
                .add_input_command("Guest", InputKind::DefaultCapture);
            routing.edit(&add).unwrap();
        });
        waits.recv().unwrap();
        // The edit holds the routing. Nothing here runs the background
        // executor, which shares this thread in a test.
        let mic = page.mic;
        page.view.update(&mut page.cx, |view, cx| {
            view.toggle_kept_live(KeptLive::Input(mic), cx);
        });
        page.cx.update(|window, cx| window.draw(cx).clear(cx));
        say.send(page.asking()).unwrap();
        edit.join().unwrap();
        // The input added is offered once the edit is through.
        let guest = page.routing.document().inputs.last().unwrap().id.get();
        page.view.update(&mut page.cx, |_, cx| cx.notify());
        for _ in 0..3 {
            frame(&mut page.cx);
        }
        assert!(page.has(INPUT, guest));
    });
    let asking = drawn.recv_timeout(Duration::from_secs(60));
    drop(release);
    assert_eq!(asking, Ok(true), "the page waited for the routing");
    page.join().unwrap();
}

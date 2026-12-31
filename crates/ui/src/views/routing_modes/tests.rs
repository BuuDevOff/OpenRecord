//! Simple and Advanced modes in a headless window (ADR-0040, ADR-0153):
//! the views over an in-memory audio routing and in-memory preferences,
//! drawn into memory, nothing on screen, no audio device.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gpui::{px, size, Entity, Modifiers, TestAppContext, VisualTestContext, Window};
use openrecord_application::errors::ApplicationError;
use openrecord_application::in_memory::{
    InMemoryAudioRoutingRepository, InMemoryPreferencesStore, UnavailablePresetCodec,
};
use openrecord_application::ports::preferences::{
    AppearancePreferences, AudioRoutingMode, DiskSpaceLimits, PreferencesStore,
};
use openrecord_application::ports::virtual_camera::CameraName;
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_domain::audio_routing::{
    default_document, AudioRoutingState, InputKind, NodeRef, Point, RoutingCommand,
    RoutingDocument, Strip, TapPoint,
};
use openrecord_domain::naming::FileNameTemplate;

use super::simple::{gain_of, volume_of, Control, SimpleList, SourceGroup};
use super::{RoutingModesView, SimpleRoutingView};
use crate::services::{AudioServices, UiServices};
use crate::test_keys;
use crate::theme::{Appearance, Percent, ThemeSettings};

/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);

/// The default routing plus a microphone, an application and a media
/// file, with what Simple mode cannot show: a muted pre-fader connection
/// at half gain, a source reaching a track through a bus only, a fader
/// above 0 dB and one off the slider's steps, pan, solo, trim and
/// positions in the node editor.
fn rich() -> RoutingDocument {
    let mut document = default_document();
    for (name, kind) in [
        ("Microphone", InputKind::DefaultCapture),
        (
            "Game",
            InputKind::Application {
                executable: "game.exe".to_owned(),
            },
        ),
        (
            "Intro",
            InputKind::MediaFile {
                path: "intro.wav".to_owned(),
                looping: true,
            },
        ),
    ] {
        let add = document.add_input_command(name, kind);
        add.apply(&mut document).expect("an input");
    }
    let mic = document.inputs[1].id;
    let game = document.inputs[2].id;
    let second = document.tracks[1].id;
    let master = document.master().expect("a master bus").id;

    let send = document.connect_command(
        NodeRef::Input(mic),
        NodeRef::Track(second),
        TapPoint::PreFader,
    );
    send.apply(&mut document).expect("a pre-fader send");
    let mut connection = document.connections.last().expect("the send").clone();
    connection.gain = 0.5;
    connection.muted = true;
    RoutingCommand::UpdateConnection(Box::new(connection))
        .apply(&mut document)
        .expect("a muted send");
    let to_master = document.connect_command(
        NodeRef::Input(game),
        NodeRef::Bus(master),
        TapPoint::PostFader,
    );
    to_master.apply(&mut document).expect("the game on Master");

    let mut microphone = document.inputs[1].clone();
    microphone.trim = 0.8;
    microphone.strip = Strip {
        gain: 1.7,
        muted: false,
        solo: true,
        pan: -0.3,
    };
    RoutingCommand::UpdateInput(Box::new(microphone))
        .apply(&mut document)
        .expect("the microphone's strip");
    RoutingCommand::SetStrip {
        node: NodeRef::Input(game),
        strip: Strip {
            gain: 0.123,
            muted: true,
            solo: false,
            pan: 0.4,
        },
    }
    .apply(&mut document)
    .expect("the game's strip");
    RoutingCommand::MoveNode {
        node: NodeRef::Input(mic),
        position: Point { x: 120.5, y: -40.0 },
    }
    .apply(&mut document)
    .expect("a position");
    document
}

struct Rig {
    cx: VisualTestContext,
    view: Entity<RoutingModesView>,
    routing: Arc<AudioRoutingService>,
}

fn routing_over(document: RoutingDocument) -> Arc<AudioRoutingService> {
    let repository = Arc::new(InMemoryAudioRoutingRepository::with(AudioRoutingState {
        document,
        presets: Vec::new(),
        effect_presets: Vec::new(),
    }));
    Arc::new(
        AudioRoutingService::open(repository, Arc::new(UnavailablePresetCodec))
            .expect("the routing opens"),
    )
}

fn open_with(routing: &Arc<AudioRoutingService>, preferences: Arc<dyn PreferencesStore>) -> Rig {
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        audio: AudioServices {
            routing: Some(Arc::clone(routing)),
            ..AudioServices::unavailable("")
        },
        preferences,
        ..UiServices::in_memory()
    });
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1280.0), px(900.0)), |_, cx| {
        RoutingModesView::new(cx)
    });
    let view = window
        .root(&mut app)
        .expect("the window's root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    frames(&mut cx, 3);
    Rig {
        cx,
        view,
        routing: Arc::clone(routing),
    }
}

fn open(document: RoutingDocument) -> Rig {
    open_with(
        &routing_over(document),
        Arc::new(InMemoryPreferencesStore::default()),
    )
}

fn frames(cx: &mut VisualTestContext, count: u32) {
    for _ in 0..count {
        cx.executor().advance_clock(FRAME);
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
        cx.run_until_parked();
    }
}

fn press(cx: &mut VisualTestContext, key: &'static str) {
    test_keys::press(cx, key);
    frames(cx, 2);
}

fn set_mode(rig: &mut Rig, mode: AudioRoutingMode) {
    rig.view
        .update(&mut rig.cx, |view, cx| view.set_mode(mode, cx));
    frames(&mut rig.cx, 2);
}

fn mode(rig: &Rig) -> AudioRoutingMode {
    rig.view.read_with(&rig.cx, |view, _| view.mode())
}

fn simple(rig: &Rig) -> Entity<SimpleRoutingView> {
    rig.view
        .read_with(&rig.cx, |view, _| view.simple().cloned())
        .expect("Simple mode was shown")
}

fn list(rig: &Rig) -> SimpleList {
    simple(rig).read_with(&rig.cx, |view, _| view.list.clone())
}

fn click(rig: &mut Rig, selector: &'static str) {
    let bounds = rig
        .cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"));
    rig.cx.simulate_click(bounds.center(), Modifiers::none());
    frames(&mut rig.cx, 2);
}

fn connected(routing: &AudioRoutingService, from: NodeRef, to: NodeRef) -> bool {
    routing
        .document()
        .connections
        .iter()
        .any(|c| c.from == from && c.to == to)
}

#[test]
fn the_list_shows_microphones_desktop_audio_and_applications_and_counts_the_rest() {
    let document = rich();
    let list = SimpleList::from_document(&document);
    let names: Vec<&str> = list.rows.iter().map(|row| row.name.as_ref()).collect();
    assert_eq!(names, ["Microphone", "Desktop Audio", "Game"]);
    let groups: Vec<SourceGroup> = list.rows.iter().map(|row| row.group).collect();
    assert_eq!(
        groups,
        [
            SourceGroup::Microphones,
            SourceGroup::DesktopAudio,
            SourceGroup::Applications
        ]
    );
    assert_eq!(list.hidden, 1, "the media file is left to Advanced mode");
    assert_eq!(list.tracks.len(), document.tracks.len());

    // The microphone's pre-fader send to Track 2 is a direct connection:
    // ticked and editable, muted or not.
    let mic = &list.rows[0];
    assert!(mic.reach[1].direct && mic.reach[1].editable());
    assert!(!mic.reach[0].ticked());
    // Desktop Audio reaches Track 1 through Master only: ticked, greyed,
    // with the bus named.
    let desktop = &list.rows[1];
    assert!(desktop.reach[0].ticked() && !desktop.reach[0].editable());
    assert_eq!(desktop.reach[0].via.as_deref(), Some("Master"));
    // The game reaches Track 1 through Master too.
    assert_eq!(list.rows[2].reach[0].via.as_deref(), Some("Master"));
    assert!((list.rows[2].gain - 0.123).abs() < f32::EPSILON);
    assert!(list.rows[2].muted);
}

#[test]
fn a_routing_of_one_track_lists_its_sources_without_a_track_box() {
    let document = openrecord_domain::audio_routing::single_track_document();
    assert_eq!(document.tracks.len(), 1);
    let list = SimpleList::from_document(&document);
    assert!(!list.rows.is_empty(), "the sources are listed");
    assert!(list.tracks.is_empty());
    assert!(list.rows.iter().all(|row| row.reach.is_empty()));
}

#[test]
fn the_volume_is_linear_in_decibels_and_reads_back_every_step() {
    assert_eq!(gain_of(Percent::new(0)).to_bits(), 0.0_f32.to_bits());
    assert_eq!(gain_of(Percent::new(100)).to_bits(), 1.0_f32.to_bits());
    assert_eq!(volume_of(0.0), Percent::new(0));
    assert_eq!(volume_of(1.0), Percent::new(100));
    // Above 0 dB, as the mixer allows, shows at the top.
    assert_eq!(volume_of(1.7), Percent::new(100));
    // 1 % is the floor, -60 dB.
    assert!((20.0 * gain_of(Percent::new(1)).log10() + 60.0).abs() < 1e-3);
    for percent in 0..=100 {
        let volume = Percent::new(percent);
        assert_eq!(volume_of(gain_of(volume)), volume, "{percent} %");
    }
    let mut last = -1.0;
    for percent in 0..=100 {
        let gain = gain_of(Percent::new(percent));
        assert!(gain > last, "{percent} %");
        last = gain;
    }
}

#[test]
fn the_view_opens_in_advanced_mode_until_the_user_chooses() {
    let mut rig = open(rich());
    assert_eq!(mode(&rig), AudioRoutingMode::Advanced);
    assert!(rig.cx.debug_bounds("matrix-grid").is_some());
    assert!(rig.cx.debug_bounds("simple-source-0").is_none());
}

#[test]
fn switching_modes_back_and_forth_changes_nothing_in_the_routing() {
    let document = rich();
    let mut rig = open(document.clone());
    assert!(
        rig.routing.issues().is_empty(),
        "{:?}",
        rig.routing.issues()
    );
    let applied = rig.routing.document();
    let draft = rig.routing.draft();
    assert_eq!(draft, document);
    for _ in 0..5 {
        set_mode(&mut rig, AudioRoutingMode::Simple);
        assert!(rig.cx.debug_bounds("simple-source-2").is_some());
        assert!(rig.cx.debug_bounds("matrix-grid").is_none());
        set_mode(&mut rig, AudioRoutingMode::Advanced);
        assert!(rig.cx.debug_bounds("matrix-grid").is_some());
        assert!(rig.cx.debug_bounds("simple-source-0").is_none());
    }
    // Through the switch's keys too.
    let focus = rig
        .view
        .read_with(&rig.cx, |view, _| view.focus_handle().clone());
    rig.cx.update(|window, cx| window.focus(&focus, cx));
    press(&mut rig.cx, "left");
    assert_eq!(mode(&rig), AudioRoutingMode::Simple);
    press(&mut rig.cx, "right");
    assert_eq!(mode(&rig), AudioRoutingMode::Advanced);

    assert_eq!(rig.routing.draft(), draft);
    assert_eq!(rig.routing.document(), applied);
    assert!(!rig.routing.can_undo(), "switching made an undo step");
}

#[test]
fn a_box_ticked_in_simple_mode_is_the_matrix_crosspoint_and_undoes_there() {
    let mut rig = open(rich());
    let document = rig.routing.document();
    let desktop = NodeRef::Input(document.inputs[0].id);
    let third = NodeRef::Track(document.tracks[2].id);
    set_mode(&mut rig, AudioRoutingMode::Simple);

    // Row 1 is Desktop Audio, column 2 Track 3.
    click(&mut rig, "simple-track-1-2");
    assert!(connected(&rig.routing, desktop, third));
    assert!(list(&rig).rows[1].reach[2].direct);

    // The matrix shows it on: a click on the crosspoint (row 0, column 2)
    // turns it off.
    set_mode(&mut rig, AudioRoutingMode::Advanced);
    click(&mut rig, "matrix-cell-0-2");
    assert!(!connected(&rig.routing, desktop, third));

    // Ctrl+Z in the matrix undoes the matrix's change, then the one made
    // in Simple mode.
    let matrix = rig
        .view
        .read_with(&rig.cx, |view, _| view.matrix().cloned())
        .expect("the matrix");
    let focus = matrix.read_with(&rig.cx, |matrix, _| matrix.focus_handle().clone());
    rig.cx.update(|window, cx| window.focus(&focus, cx));
    press(&mut rig.cx, "secondary-z");
    assert!(connected(&rig.routing, desktop, third));
    press(&mut rig.cx, "secondary-z");
    assert!(!connected(&rig.routing, desktop, third));

    // Simple mode reads the routing again when shown.
    set_mode(&mut rig, AudioRoutingMode::Simple);
    assert!(!list(&rig).rows[1].reach[2].direct);
}

#[test]
fn a_crosspoint_turned_on_in_the_matrix_shows_ticked_in_simple_mode() {
    let mut rig = open(rich());
    let document = rig.routing.document();
    let game = NodeRef::Input(document.inputs[2].id);
    let last = NodeRef::Track(document.tracks[5].id);
    // Show Simple mode once, so the switch back has a list to refresh.
    set_mode(&mut rig, AudioRoutingMode::Simple);
    assert!(!list(&rig).rows[2].reach[5].ticked());
    set_mode(&mut rig, AudioRoutingMode::Advanced);
    click(&mut rig, "matrix-cell-2-5");
    assert!(connected(&rig.routing, game, last));
    set_mode(&mut rig, AudioRoutingMode::Simple);
    let row = &list(&rig).rows[2];
    assert!(row.reach[5].direct && row.reach[5].editable());
}

#[test]
fn a_greyed_box_does_not_flip() {
    let mut rig = open(rich());
    set_mode(&mut rig, AudioRoutingMode::Simple);
    let before = rig.routing.document();
    // Desktop Audio reaches Track 1 through Master.
    click(&mut rig, "simple-track-1-0");
    assert_eq!(rig.routing.document(), before);
    assert!(!rig.routing.can_undo());
}

#[test]
fn volume_and_mute_in_simple_mode_are_the_source_strip() {
    let mut rig = open(rich());
    let mic = rig.routing.document().inputs[1].id;
    set_mode(&mut rig, AudioRoutingMode::Simple);

    // The microphone sits above 0 dB: it shows at 100 %, and Left takes
    // it to 99 % with its pan, solo and trim kept.
    let simple = simple(&rig);
    let focus = simple.update(&mut rig.cx, |view, cx| {
        view.focus_of(mic, Control::Volume, cx)
    });
    rig.cx.update(|window, cx| window.focus(&focus, cx));
    press(&mut rig.cx, "left");
    let input = rig.routing.document().inputs[1].clone();
    assert_eq!(
        input.strip.gain.to_bits(),
        gain_of(Percent::new(99)).to_bits()
    );
    assert!(input.strip.solo);
    assert!((input.strip.pan + 0.3).abs() < f32::EPSILON);
    assert!((input.trim - 0.8).abs() < f32::EPSILON);
    // Two more steps join the same undo step.
    press(&mut rig.cx, "left");
    press(&mut rig.cx, "left");
    assert_eq!(
        rig.routing.document().inputs[1].strip.gain.to_bits(),
        gain_of(Percent::new(97)).to_bits()
    );

    click(&mut rig, "simple-mute-0");
    assert!(rig.routing.document().inputs[1].strip.muted);

    // Undo the mute, then the volume steps as one.
    rig.routing.undo().expect("the mute undoes");
    assert!(!rig.routing.document().inputs[1].strip.muted);
    rig.routing.undo().expect("the volume undoes");
    assert_eq!(
        rig.routing.document().inputs[1].strip.gain.to_bits(),
        1.7_f32.to_bits()
    );
    assert!(!rig.routing.can_undo());
}

#[test]
fn space_on_a_box_ticks_it() {
    let mut rig = open(rich());
    let document = rig.routing.document();
    let mic = document.inputs[1].id;
    let fourth = document.tracks[3].id;
    set_mode(&mut rig, AudioRoutingMode::Simple);
    let simple = simple(&rig);
    let focus = simple.update(&mut rig.cx, |view, cx| {
        view.focus_of(mic, Control::Track(fourth), cx)
    });
    rig.cx.update(|window, cx| window.focus(&focus, cx));
    press(&mut rig.cx, "space");
    assert!(connected(
        &rig.routing,
        NodeRef::Input(mic),
        NodeRef::Track(fourth)
    ));
    press(&mut rig.cx, "enter");
    assert!(!connected(
        &rig.routing,
        NodeRef::Input(mic),
        NodeRef::Track(fourth)
    ));
}

#[test]
fn the_chosen_mode_is_kept_for_the_next_view() {
    let routing = routing_over(rich());
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let mut rig = open_with(&routing, preferences.clone());
    set_mode(&mut rig, AudioRoutingMode::Simple);
    assert_eq!(
        preferences.audio_routing_mode().expect("a mode"),
        Some(AudioRoutingMode::Simple)
    );
    assert_eq!(
        rig.view
            .read_with(&rig.cx, |view, _| view.problem().cloned()),
        None
    );

    let mut again = open_with(&routing, preferences.clone());
    assert_eq!(mode(&again), AudioRoutingMode::Simple);
    assert!(again.cx.debug_bounds("simple-source-0").is_some());
    set_mode(&mut again, AudioRoutingMode::Advanced);
    assert_eq!(
        preferences.audio_routing_mode().expect("a mode"),
        Some(AudioRoutingMode::Advanced)
    );
}

/// Preferences that keep everything but the routing mode.
#[derive(Default)]
pub(crate) struct NoRoutingMode(InMemoryPreferencesStore);

impl PreferencesStore for NoRoutingMode {
    fn appearance(&self) -> Result<Option<AppearancePreferences>, ApplicationError> {
        self.0.appearance()
    }
    fn save_appearance(&self, appearance: AppearancePreferences) -> Result<(), ApplicationError> {
        self.0.save_appearance(appearance)
    }
    fn checks_for_updates(&self) -> Result<bool, ApplicationError> {
        self.0.checks_for_updates()
    }
    fn save_checks_for_updates(&self, on: bool) -> Result<(), ApplicationError> {
        self.0.save_checks_for_updates(on)
    }
    fn recordings_folder(&self) -> Result<Option<PathBuf>, ApplicationError> {
        self.0.recordings_folder()
    }
    fn save_recordings_folder(&self, folder: Option<&Path>) -> Result<(), ApplicationError> {
        self.0.save_recordings_folder(folder)
    }
    fn file_name_template(&self) -> Result<Option<FileNameTemplate>, ApplicationError> {
        self.0.file_name_template()
    }
    fn save_file_name_template(
        &self,
        template: Option<&FileNameTemplate>,
    ) -> Result<(), ApplicationError> {
        self.0.save_file_name_template(template)
    }
    fn camera_name(&self) -> Result<Option<CameraName>, ApplicationError> {
        self.0.camera_name()
    }
    fn save_camera_name(&self, name: &CameraName) -> Result<(), ApplicationError> {
        self.0.save_camera_name(name)
    }
    fn disk_space_limits(&self) -> Result<Option<DiskSpaceLimits>, ApplicationError> {
        self.0.disk_space_limits()
    }
    fn save_disk_space_limits(
        &self,
        limits: Option<DiskSpaceLimits>,
    ) -> Result<(), ApplicationError> {
        self.0.save_disk_space_limits(limits)
    }
}

#[test]
fn a_store_that_cannot_keep_the_mode_still_switches_and_says_so() {
    let routing = routing_over(rich());
    let mut rig = open_with(&routing, Arc::new(NoRoutingMode::default()));
    set_mode(&mut rig, AudioRoutingMode::Simple);
    assert_eq!(mode(&rig), AudioRoutingMode::Simple);
    assert!(rig.cx.debug_bounds("simple-source-0").is_some());
    let problem = rig
        .view
        .read_with(&rig.cx, |view, _| view.problem().cloned());
    assert_eq!(
        problem.as_deref(),
        Some(crate::locale::text(
            super::NOT_SAVED,
            crate::locale::Language::English
        ))
    );
}

#[test]
fn the_last_of_two_quick_switches_is_the_mode_kept() {
    // The test executor picks the background task to run from its seed:
    // over these, the older save comes last too.
    for seed in 0..12 {
        let preferences = Arc::new(InMemoryPreferencesStore::default());
        let mut app = TestAppContext::build(gpui::TestDispatcher::new(seed), None);
        app.set_global(UiServices {
            preferences: Arc::clone(&preferences) as Arc<dyn PreferencesStore>,
            ..UiServices::in_memory()
        });
        app.set_global(Appearance {
            settings: ThemeSettings::default(),
        });
        let view = gpui::AppContext::new(&mut app, RoutingModesView::new);
        view.update(&mut app, |view, cx| {
            view.set_mode(AudioRoutingMode::Simple, cx);
            view.set_mode(AudioRoutingMode::Advanced, cx);
        });
        app.run_until_parked();
        assert_eq!(
            preferences.audio_routing_mode().expect("readable"),
            Some(AudioRoutingMode::Advanced),
            "seed {seed}"
        );
    }
}

#[test]
fn without_a_routing_both_modes_say_so() {
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        audio: AudioServices::unavailable("Audio is not available in this test."),
        ..UiServices::in_memory()
    });
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(800.0), px(600.0)), |_, cx| {
        RoutingModesView::new(cx)
    });
    let view = window.root(&mut app).expect("the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    frames(&mut cx, 2);
    view.update(&mut cx, |view, cx| {
        view.set_mode(AudioRoutingMode::Simple, cx);
    });
    frames(&mut cx, 2);
    assert!(cx.debug_bounds("simple-source-0").is_none());
    let simple = view
        .read_with(&cx, |view, _| view.simple().cloned())
        .expect("the list");
    simple.read_with(&cx, |view, _| {
        assert!(view.routing.is_none());
        assert!(!view.loaded);
    });
}

#[test]
fn the_audio_settings_page_shows_the_saved_mode() {
    use crate::views::settings::SettingsCategory;
    use crate::views::SettingsView;

    for (saved, shown, hidden) in [
        (None, "matrix-grid", "simple-source-0"),
        (
            Some(AudioRoutingMode::Simple),
            "simple-source-0",
            "matrix-grid",
        ),
        (
            Some(AudioRoutingMode::Advanced),
            "matrix-grid",
            "simple-source-0",
        ),
    ] {
        let routing = routing_over(rich());
        let preferences = Arc::new(InMemoryPreferencesStore::default());
        if let Some(mode) = saved {
            preferences.save_audio_routing_mode(mode).expect("a mode");
        }
        let mut app = TestAppContext::single();
        app.set_global(UiServices {
            audio: AudioServices {
                routing: Some(Arc::clone(&routing)),
                ..AudioServices::unavailable("")
            },
            preferences,
            ..UiServices::in_memory()
        });
        app.set_global(Appearance {
            settings: ThemeSettings::default(),
        });
        let window = app.open_window(size(px(1280.0), px(2400.0)), |_, cx| {
            let mut view = SettingsView::new(gpui::WeakEntity::new_invalid(), cx);
            view.select(SettingsCategory::Audio, cx);
            view
        });
        let mut cx = VisualTestContext::from_window(window.into(), &app);
        frames(&mut cx, 4);
        assert!(cx.debug_bounds(shown).is_some(), "{saved:?}: {shown}");
        assert!(cx.debug_bounds(hidden).is_none(), "{saved:?}: {hidden}");
        assert!(!routing.can_undo(), "{saved:?}");
    }
}

#[test]
fn the_volume_shown_again_rewrites_nothing_and_an_undone_change_starts_a_new_step() {
    let mut rig = open(rich());
    let game = rig.routing.document().inputs[2].id;
    set_mode(&mut rig, AudioRoutingMode::Simple);
    let simple = simple(&rig);

    // The game's fader sits between two steps: the volume it shows, set
    // again, sends nothing.
    let shown = volume_of(0.123);
    simple.update(&mut rig.cx, |view, cx| view.set_volume(game, shown, cx));
    frames(&mut rig.cx, 2);
    assert!(!rig.routing.can_undo());
    assert_eq!(
        rig.routing.document().inputs[2].strip.gain.to_bits(),
        0.123_f32.to_bits()
    );

    // A change, undone, then another: the second is a step of its own.
    let louder = shown.stepped(10);
    simple.update(&mut rig.cx, |view, cx| view.set_volume(game, louder, cx));
    frames(&mut rig.cx, 2);
    rig.routing.undo().expect("the change undoes");
    simple.update(&mut rig.cx, SimpleRoutingView::reload);
    frames(&mut rig.cx, 2);
    simple.update(&mut rig.cx, |view, cx| view.set_volume(game, louder, cx));
    frames(&mut rig.cx, 2);
    assert_eq!(
        rig.routing.document().inputs[2].strip.gain.to_bits(),
        gain_of(louder).to_bits()
    );
    rig.routing.undo().expect("the second change undoes");
    assert_eq!(
        rig.routing.document().inputs[2].strip.gain.to_bits(),
        0.123_f32.to_bits()
    );
}

#[test]
fn a_change_on_its_way_when_the_mode_switches_is_still_made() {
    let mut rig = open(rich());
    let document = rig.routing.document();
    let mic = document.inputs[1].id;
    let fifth = document.tracks[4].id;
    set_mode(&mut rig, AudioRoutingMode::Simple);
    let simple = simple(&rig);
    let view = rig.view.clone();
    rig.cx.update(|_, cx| {
        simple.update(cx, |simple, cx| simple.toggle_track(mic, fifth, cx));
        view.update(cx, |view, cx| {
            view.set_mode(AudioRoutingMode::Advanced, cx);
        });
    });
    frames(&mut rig.cx, 3);
    assert!(rig.cx.debug_bounds("matrix-grid").is_some());
    assert!(connected(
        &rig.routing,
        NodeRef::Input(mic),
        NodeRef::Track(fifth)
    ));
}

#[test]
fn in_french_the_switch_the_groups_and_a_failed_save_are_said_in_french() {
    use crate::locale::{text, Language, LanguageChoice, Locale};

    assert_eq!(
        super::mode_name(AudioRoutingMode::Advanced, Language::French),
        "Avancé"
    );
    assert_eq!(
        super::mode_name(AudioRoutingMode::Advanced, Language::English),
        "Advanced"
    );
    assert_eq!(
        SourceGroup::DesktopAudio.title(Language::French),
        "Audio du bureau"
    );
    assert_eq!(
        SourceGroup::DesktopAudio.title(Language::English),
        "Desktop audio"
    );

    let routing = routing_over(rich());
    let mut rig = open_with(&routing, Arc::new(NoRoutingMode::default()));
    rig.cx.update(|_, cx| {
        cx.set_global(Locale::default().with_choice(LanguageChoice::Fixed(Language::French)));
    });
    set_mode(&mut rig, AudioRoutingMode::Simple);
    frames(&mut rig.cx, 2);
    assert!(rig.cx.debug_bounds("simple-source-0").is_some());
    let problem = rig
        .view
        .read_with(&rig.cx, |view, _| view.problem().cloned());
    assert_eq!(
        problem.as_deref(),
        Some(text(super::NOT_SAVED, Language::French))
    );
    assert!(problem.is_some_and(|problem| problem.starts_with("Le mode reste en usage")));
}

//! The Output section of the Recording page (ADR-0149): the recording
//! format, the replay buffer and the automatic conversion, read from and
//! saved to the preferences port. The rules are checked as plain values;
//! the section runs in GPUI's test window (ADR-0040) over in-memory
//! ports, nothing on screen, and is used from the keyboard alone: Tab to
//! each control, the arrow keys, typing and Enter. No pointer event is
//! sent and no handler is called directly.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{
    px, size, Entity, FocusHandle, Focusable, KeyDownEvent, KeyUpEvent, Keystroke, TestAppContext,
    VisualTestContext, WeakEntity, Window,
};
use openrecord_application::errors::ApplicationError;
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::clips::NoClips;
use openrecord_application::ports::muxing::Container;
use openrecord_application::ports::preferences::{
    AppearancePreferences, DiskSpaceLimits, PreferencesStore, ReplayPreferences,
};
use openrecord_application::ports::recorder::{RecordingCodec, RecordingContainer};
use openrecord_application::ports::virtual_camera::CameraName;
use openrecord_application::services::remux::AutoRemux;
use openrecord_domain::naming::FileNameTemplate;

use super::output::{
    parse_replay, remux_label, OutputChoice, OutputChoices, OutputNotice, OutputSection,
    ReplayField, ReplayProblem, CLIPS_FOCUS, CONTAINER_FOCUS, REMUX_CHOICES, REMUX_FOCUS,
    REPLAY_DEFAULTS, REPLAY_SAVE,
};
use crate::locale::{starts_a_sentence, text, Key, Language, Locale};
use crate::media::MediaServices;
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::settings::{SettingsCategory, SettingsView};

/// More Tab presses than the page has stops.
const MOST_STOPS: usize = 120;

fn problem(field: ReplayField, message: Key) -> Result<ReplayPreferences, ReplayProblem> {
    Err(ReplayProblem { field, message })
}

#[test]
fn typed_replay_values_give_the_preferences_to_save() {
    assert_eq!(parse_replay("15", "64"), Ok(ReplayPreferences::DEFAULT));
    assert_eq!(
        parse_replay(" 1200 ", "4096"),
        Ok(ReplayPreferences {
            seconds: 1200,
            max_mib: 4096,
        })
    );
    assert_eq!(
        parse_replay("1", "1"),
        Ok(ReplayPreferences {
            seconds: 1,
            max_mib: 1,
        })
    );
}

#[test]
fn replay_values_that_cannot_be_used_say_why_in_their_field() {
    use ReplayField::{Memory, Seconds};
    assert_eq!(
        parse_replay("", "64"),
        problem(Seconds, Key::ReplayNotANumber)
    );
    assert_eq!(
        parse_replay("1.5", "64"),
        problem(Seconds, Key::ReplayNotANumber)
    );
    assert_eq!(
        parse_replay("-3", "64"),
        problem(Seconds, Key::ReplayNotANumber)
    );
    assert_eq!(
        parse_replay("0", "64"),
        problem(Seconds, Key::ReplaySecondsOutOfRange)
    );
    assert_eq!(
        parse_replay("1201", "64"),
        problem(Seconds, Key::ReplaySecondsOutOfRange)
    );
    assert_eq!(
        parse_replay("99999999999", "64"),
        problem(Seconds, Key::ReplaySecondsOutOfRange)
    );
    assert_eq!(
        parse_replay("15", "64 MB"),
        problem(Memory, Key::ReplayNotANumber)
    );
    assert_eq!(
        parse_replay("15", "0"),
        problem(Memory, Key::ReplayMemoryOutOfRange)
    );
    assert_eq!(
        parse_replay("15", "4097"),
        problem(Memory, Key::ReplayMemoryOutOfRange)
    );
    // The length is checked first.
    assert_eq!(
        parse_replay("0", "0"),
        problem(Seconds, Key::ReplaySecondsOutOfRange)
    );
    for typed in [("1", "1"), ("1200", "4096"), ("30", "256")] {
        let replay = parse_replay(typed.0, typed.1).unwrap();
        assert!(replay.is_valid(), "{typed:?}");
    }
}

#[test]
fn a_save_shows_the_choice_at_once_and_keeps_it_only_when_it_was_saved() {
    let mut section = OutputSection::default();
    // Nothing to save over until the choices are read.
    assert!(!section.begin_save(OutputChoice::Remux(AutoRemux::To(Container::Mp4))));
    section.finish_save(OutputChoice::Remux(AutoRemux::Off), Ok(()));
    assert_eq!(section.shown(), None);

    let mut section = loaded(OutputChoices::default());
    let mkv = OutputChoice::Container(RecordingContainer::Matroska);
    // A choice equal to the saved one saves nothing.
    assert!(!section.begin_save(OutputChoice::Container(RecordingContainer::FragmentedMp4)));
    assert!(section.begin_save(mkv));
    assert_eq!(
        section.shown().map(|shown| shown.container),
        Some(RecordingContainer::Matroska)
    );
    // One save at a time.
    assert!(!section.begin_save(OutputChoice::Remux(AutoRemux::To(Container::Mp4))));
    section.finish_save(mkv, Err("the disk is full".into()));
    assert_eq!(
        section.shown().map(|shown| shown.container),
        Some(RecordingContainer::FragmentedMp4)
    );
    assert_eq!(
        section
            .notice()
            .map(|notice| notice.text(Language::English)),
        Some("Could not save the choice: the disk is full.".into())
    );
    assert_eq!(
        section.notice().map(|notice| notice.text(Language::French)),
        Some("Impossible d’enregistrer le choix\u{a0}: le disque est plein.".into())
    );

    assert!(section.begin_save(mkv));
    assert_eq!(section.notice(), None);
    section.finish_save(mkv, Ok(()));
    assert_eq!(
        section.shown().map(|shown| shown.container),
        Some(RecordingContainer::Matroska)
    );
    assert_eq!(section.notice(), Some(&OutputNotice::Saved));
}

/// A section whose choices were read as `choices`.
fn loaded(choices: OutputChoices) -> OutputSection {
    let mut section = OutputSection::default();
    section.set_read(choices);
    section
}

#[test]
fn the_conversion_choices_are_off_then_classic_mp4_in_both_languages() {
    assert_eq!(
        REMUX_CHOICES,
        [AutoRemux::Off, AutoRemux::To(Container::Mp4)]
    );
    let labels = |language| {
        REMUX_CHOICES
            .iter()
            .map(|choice| remux_label(*choice, language))
            .collect::<Vec<_>>()
    };
    assert_eq!(labels(Language::English), ["Off", "Classic MP4"]);
    assert_eq!(labels(Language::French), ["Non", "MP4 classique"]);
}

#[test]
fn the_section_says_true_short_sentences() {
    for language in Language::ALL {
        for key in [
            Key::OutputReading,
            Key::OutputContainerHelp,
            Key::OutputWebmHelp,
            Key::OutputSaved,
            Key::ReplaySecondsHelp,
            Key::ReplayMemoryHelp,
            Key::ReplayNotANumber,
            Key::ReplaySecondsOutOfRange,
            Key::ReplayMemoryOutOfRange,
            Key::RemuxHelp,
            Key::RemuxNotVp9,
            Key::OutputCodecVp9Help,
            Key::OutputCodecNoVp9,
        ] {
            let line = text(key, language);
            assert!(starts_a_sentence(line), "{line}");
            assert!(line.ends_with('.') || line.ends_with('…'), "{line}");
        }
    }
    // The bounds the sentences give are the port's.
    let seconds = text(Key::ReplaySecondsOutOfRange, Language::English);
    assert!(seconds.contains(&ReplayPreferences::MAX_SECONDS.to_string()));
    let memory = text(Key::ReplayMemoryOutOfRange, Language::English);
    assert!(memory.contains(&ReplayPreferences::MAX_MIB.to_string()));
    assert!(memory.contains(&ReplayPreferences::MIN_MIB.to_string()));
}

/// Preferences that keep everything but the output choices, which they
/// refuse to save: the port's defaults.
#[derive(Default)]
struct NoOutputChoices(InMemoryPreferencesStore);

impl PreferencesStore for NoOutputChoices {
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

/// Let the background executor run, draw a frame, and let what the frame
/// started run too.
pub(super) fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
}

/// The Settings tab on its Recording page, in English, over
/// `preferences`.
fn open(preferences: Arc<dyn PreferencesStore>) -> (VisualTestContext, Entity<SettingsView>) {
    open_with(UiServices {
        preferences,
        ..UiServices::in_memory()
    })
}

/// [`open`] over `services`.
pub(super) fn open_with(services: UiServices) -> (VisualTestContext, Entity<SettingsView>) {
    let mut app = TestAppContext::single();
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    app.set_global(Locale::from_system_tags(["en-US"]));
    let window = app.open_window(size(px(1280.0), px(900.0)), |_, cx| {
        SettingsView::new(WeakEntity::new_invalid(), cx)
    });
    let view = window
        .root(&mut app)
        .expect("the window's root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    view.update(&mut cx, |view, cx| {
        view.select(SettingsCategory::Recording, cx);
    });
    frame(&mut cx);
    // The keyboard starts on the category rail, as after a click on it.
    let rail = view.read_with(&cx, |view, _| view.rail_focus.clone());
    cx.update(|window, cx| window.focus(&rail, cx));
    frame(&mut cx);
    (cx, view)
}

/// Press and release `key`, as a keyboard does, then draw.
pub(super) fn press(cx: &mut VisualTestContext, key: &'static str) {
    let keystroke = Keystroke::parse(key).expect("a key name");
    cx.simulate_event(KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(KeyUpEvent { keystroke });
    frame(cx);
}

fn focused(cx: &mut VisualTestContext) -> Option<FocusHandle> {
    cx.update(|window, cx| window.focused(cx))
}

/// Press Tab until `target` has the focus; fails if it never does.
pub(super) fn tab_to(cx: &mut VisualTestContext, target: &FocusHandle, what: &str) {
    for _ in 0..=MOST_STOPS {
        if focused(cx).as_ref() == Some(target) {
            return;
        }
        press(cx, "tab");
    }
    panic!("Tab never reached {what} in {MOST_STOPS} presses");
}

/// The handle of the page control `kind`, once drawn.
pub(super) fn control(
    view: &Entity<SettingsView>,
    cx: &VisualTestContext,
    kind: &str,
) -> FocusHandle {
    view.read_with(cx, |view, _| view.focus.existing(kind, 0))
        .unwrap_or_else(|| panic!("{kind} is not drawn"))
}

/// The replay fields' handles: the length, then the memory.
fn replay_inputs(view: &Entity<SettingsView>, cx: &mut VisualTestContext) -> [FocusHandle; 2] {
    cx.update(|_, cx| {
        let inputs = view
            .read(cx)
            .recording
            .output
            .inputs()
            .expect("the replay fields are made")
            .map(Entity::clone);
        inputs.map(|input| input.read(cx).focus_handle(cx))
    })
}

/// The replay fields' text: the length, then the memory.
fn replay_text(view: &Entity<SettingsView>, cx: &mut VisualTestContext) -> [String; 2] {
    cx.update(|_, cx| {
        let inputs = view
            .read(cx)
            .recording
            .output
            .inputs()
            .expect("the replay fields are made")
            .map(Entity::clone);
        inputs.map(|input| input.read(cx).text().to_owned())
    })
}

/// Whether each replay field is marked invalid: the length, then the
/// memory.
fn replay_states(view: &Entity<SettingsView>, cx: &mut VisualTestContext) -> [bool; 2] {
    cx.update(|_, cx| {
        let inputs = view
            .read(cx)
            .recording
            .output
            .inputs()
            .expect("the replay fields are made")
            .map(Entity::clone);
        inputs.map(|input| format!("{:?}", input.read(cx)).contains("state: Invalid"))
    })
}

/// Empty the focused field and type `typed` into it.
fn retype(cx: &mut VisualTestContext, typed: &str) {
    press(cx, "end");
    for _ in 0..20 {
        press(cx, "backspace");
    }
    cx.simulate_input(typed);
    frame(cx);
}

fn shown(view: &Entity<SettingsView>, cx: &mut VisualTestContext) -> Option<OutputChoices> {
    view.read_with(cx, |view, _| view.recording.output.shown())
}

fn notice(view: &Entity<SettingsView>, cx: &mut VisualTestContext) -> Option<OutputNotice> {
    view.read_with(cx, |view, _| view.recording.output.notice().cloned())
}

#[test]
fn the_section_opens_with_the_saved_choices() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let replay = ReplayPreferences {
        seconds: 45,
        max_mib: 256,
    };
    preferences
        .save_recording_container(Some(RecordingContainer::Matroska))
        .unwrap();
    preferences.save_replay_preferences(Some(replay)).unwrap();
    preferences
        .save_auto_remux(AutoRemux::To(Container::Mp4))
        .unwrap();
    let (mut cx, view) = open(preferences);
    assert_eq!(
        shown(&view, &mut cx),
        Some(OutputChoices {
            container: RecordingContainer::Matroska,
            codec: RecordingCodec::Automatic,
            replay,
            clips: false,
            remux: AutoRemux::To(Container::Mp4),
        })
    );
    assert_eq!(replay_text(&view, &mut cx), ["45", "256"]);
}

#[test]
fn every_output_choice_is_made_and_saved_from_the_keyboard() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let (mut cx, view) = open(Arc::clone(&preferences) as Arc<dyn PreferencesStore>);
    assert_eq!(shown(&view, &mut cx), Some(OutputChoices::default()));
    assert_eq!(replay_text(&view, &mut cx), ["15", "64"]);

    // The format: Tab to it, then the arrow keys. Each pick is saved.
    let format = control(&view, &cx, CONTAINER_FOCUS);
    tab_to(&mut cx, &format, "the recording format");
    for (key, wanted) in [
        ("right", RecordingContainer::ClassicMp4),
        ("right", RecordingContainer::Mov),
        ("right", RecordingContainer::Matroska),
        ("right", RecordingContainer::WebM),
        ("home", RecordingContainer::FragmentedMp4),
        ("end", RecordingContainer::WebM),
    ] {
        press(&mut cx, key);
        assert_eq!(
            shown(&view, &mut cx).map(|shown| shown.container),
            Some(wanted),
            "after {key}"
        );
        let saved = preferences.recording_container().unwrap();
        // The default is kept as no choice.
        let expected = (wanted != RecordingContainer::FragmentedMp4).then_some(wanted);
        assert_eq!(saved, expected, "after {key}");
    }
    assert_eq!(notice(&view, &mut cx), Some(OutputNotice::Saved));

    // The replay length: a value out of range is refused in its field and
    // Save is not offered; a good one is saved with Enter.
    let [seconds, memory] = replay_inputs(&view, &mut cx);
    tab_to(&mut cx, &seconds, "the replay length");
    retype(&mut cx, "0");
    assert_eq!(replay_text(&view, &mut cx), ["0", "64"]);
    assert_eq!(replay_states(&view, &mut cx), [true, false]);
    press(&mut cx, "enter");
    assert_eq!(preferences.replay_preferences().unwrap(), None);
    retype(&mut cx, "30");
    press(&mut cx, "enter");
    let thirty = ReplayPreferences {
        seconds: 30,
        max_mib: 64,
    };
    assert_eq!(preferences.replay_preferences().unwrap(), Some(thirty));

    // The memory, then Save, reached with Tab.
    tab_to(&mut cx, &memory, "the replay memory");
    retype(&mut cx, "512");
    let save = control(&view, &cx, REPLAY_SAVE);
    tab_to(&mut cx, &save, "Save");
    press(&mut cx, "enter");
    assert_eq!(
        preferences.replay_preferences().unwrap(),
        Some(ReplayPreferences {
            seconds: 30,
            max_mib: 512,
        })
    );
    // Save is gone once nothing is left to save: the keyboard is back on
    // the length field rather than nowhere.
    assert_eq!(
        focused(&mut cx),
        Some(replay_inputs(&view, &mut cx)[0].clone())
    );

    // Use defaults puts both back, in the fields and in the preferences.
    let defaults = control(&view, &cx, REPLAY_DEFAULTS);
    tab_to(&mut cx, &defaults, "Use defaults");
    press(&mut cx, "enter");
    assert_eq!(preferences.replay_preferences().unwrap(), None);
    assert_eq!(replay_text(&view, &mut cx), ["15", "64"]);
    assert_eq!(
        focused(&mut cx),
        Some(replay_inputs(&view, &mut cx)[0].clone())
    );

    // The conversion: off, then classic MP4, then off again.
    let remux = control(&view, &cx, REMUX_FOCUS);
    tab_to(&mut cx, &remux, "the conversion");
    press(&mut cx, "right");
    assert_eq!(
        preferences.auto_remux().unwrap(),
        AutoRemux::To(Container::Mp4)
    );
    press(&mut cx, "left");
    assert_eq!(preferences.auto_remux().unwrap(), AutoRemux::Off);
}

#[test]
fn a_store_that_cannot_keep_the_choices_says_so_and_keeps_the_old_one() {
    let (mut cx, view) = open(Arc::new(NoOutputChoices::default()));
    assert_eq!(shown(&view, &mut cx), Some(OutputChoices::default()));
    let format = control(&view, &cx, CONTAINER_FOCUS);
    tab_to(&mut cx, &format, "the recording format");
    press(&mut cx, "right");
    assert_eq!(
        shown(&view, &mut cx).map(|shown| shown.container),
        Some(RecordingContainer::FragmentedMp4)
    );
    let said = notice(&view, &mut cx).map(|notice| notice.text(Language::English));
    assert!(
        said.as_deref()
            .is_some_and(|said| said.starts_with("Could not save the choice: ")),
        "{said:?}"
    );
}

#[test]
fn clips_kept_ready_also_turn_their_shortcut_on_in_the_background() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    // A build that keeps none does not offer it.
    let (cx, view) = open(Arc::clone(&preferences) as _);
    assert!(view.read_with(&cx, |view, _| view.focus.existing(CLIPS_FOCUS, 0).is_none()));

    let (mut cx, view) = open_with(UiServices {
        preferences: Arc::clone(&preferences) as _,
        media: MediaServices {
            clips: Some(Arc::new(NoClips)),
            // Every build that keeps clips saves them.
            replay: Some(
                crate::views::production::media_fakes::FakeReplay::answering(Ok("clip.mkv".into())),
            ),
            ..MediaServices::none()
        },
        ..UiServices::in_memory()
    });
    assert!(!preferences.clipping().unwrap(), "off until chosen");
    let clips = control(&view, &cx, CLIPS_FOCUS);
    tab_to(&mut cx, &clips, "the clips");
    press(&mut cx, "right");
    assert!(preferences.clipping().unwrap());
    assert!(preferences
        .background_hotkeys()
        .unwrap()
        .contains("production::SaveClip"));

    // Off again, the shortcut stays as the user may want it for a recording.
    press(&mut cx, "left");
    assert!(!preferences.clipping().unwrap());
    assert!(preferences
        .background_hotkeys()
        .unwrap()
        .contains("production::SaveClip"));
}

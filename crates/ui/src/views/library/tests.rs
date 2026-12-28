//! The Library tab in a headless window: its three lists, the search, the
//! player and the photo viewer over fakes, the video under the pointer, its
//! deletions, and all of it from the keyboard. Nothing is read from the disk and nothing is heard.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use gpui::{px, size, Entity, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent};
use gpui::{TestAppContext, VisualTestContext};
use openrecord_application::ports::clip_book::ClipBook;
use openrecord_application::ports::clip_player::{
    ClipPhase, ClipPlayer, ClipSoundState, ClipState,
};
use openrecord_application::ports::muxing::Container;
use openrecord_application::ports::program::PreviewFrame;
use openrecord_application::ports::recording_library::{LibraryEntry, LibraryKind, LibraryState};
use openrecord_application::ports::remux::edit::TallFrame;
use openrecord_application::ports::remux::RemuxError;
use openrecord_application::services::picture_fit::Fitted;
use openrecord_application::services::remux::RemuxFailure;
use openrecord_application::stand_ins::InMemoryClipBook;

use super::photo::Zoom;
use super::LibraryTab;
use crate::locale::{choose, Language, LanguageChoice};
use crate::media::{MediaServices, PictureReader, RecordingFiles};
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::production::library::glance::{LONGEST, REST};
use crate::views::production::media_fakes::{
    entry, file, frames, press, FakeFiles, FakeFolder, FakeLister, FakeOpener, FakeRemux, FRAME,
};

/// What was asked of the fakes, in order.
type Log = Arc<Mutex<Vec<String>>>;

fn name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// A player of a ten-minute file, always at a new picture. A fragmented
/// one does not say how long it is.
struct FakePlayer {
    log: Log,
    state: Mutex<ClipState>,
    /// What opening a file comes to.
    opens: ClipPhase,
}

impl FakePlayer {
    fn say(&self, what: String) {
        self.log.lock().unwrap().push(what);
    }
}

impl ClipPlayer for FakePlayer {
    fn open(&self, path: &Path, _: (u32, u32)) {
        self.say(format!("open {}", name(path)));
        *self.state.lock().unwrap() = ClipState {
            phase: self.opens.clone(),
            duration: (!name(path).starts_with("Fragmented")).then_some(Duration::from_secs(600)),
            pixels: (1920, 1080),
            sound: ClipSoundState::Heard,
            ..ClipState::default()
        };
    }

    fn play(&self) {
        self.say("play".to_owned());
        self.state.lock().unwrap().playing = self.opens == ClipPhase::Ready;
    }

    fn pause(&self) {
        self.say("pause".to_owned());
        self.state.lock().unwrap().playing = false;
    }

    fn seek(&self, at: Duration) {
        self.say(format!("seek {}", at.as_secs()));
        self.state.lock().unwrap().position = at;
    }

    fn set_volume(&self, percent: u8) {
        self.say(format!("volume {percent}"));
    }

    fn set_room(&self, _: (u32, u32)) {}

    fn close(&self) {
        self.say("close".to_owned());
        *self.state.lock().unwrap() = ClipState::default();
    }

    fn wait_closed(&self) {
        self.say("wait closed".to_owned());
    }

    fn state(&self) -> ClipState {
        self.state.lock().unwrap().clone()
    }

    fn picture(&self) -> Option<Arc<PreviewFrame>> {
        (self.state.lock().unwrap().phase == ClipPhase::Ready).then(|| {
            Arc::new(PreviewFrame {
                width: 64,
                height: 36,
                bgra: Arc::from(vec![128; 64 * 36 * 4]),
                sequence: 1,
            })
        })
    }
}

/// Pictures of the size asked for, twice as wide as high.
struct FakePictures {
    log: Log,
    /// The size of a screenshot in its file.
    pixels: (u32, u32),
    /// The size of the first picture of a video.
    first: (u32, u32),
}

impl PictureReader for FakePictures {
    fn photo(&self, path: &Path, room: (u32, u32)) -> Result<Fitted, String> {
        self.log
            .lock()
            .unwrap()
            .push(format!("photo {} {}", name(path), room.0));
        let width = self.pixels.0.min(room.0).min(room.1 * 2);
        Ok(picture(width.max(2), width.max(2) / 2))
    }

    fn first_picture(&self, path: &Path, _: (u32, u32)) -> Result<Fitted, String> {
        self.log
            .lock()
            .unwrap()
            .push(format!("thumbnail {}", name(path)));
        Ok(picture(self.first.0, self.first.1))
    }
}

fn picture(width: u32, height: u32) -> Fitted {
    Fitted {
        width,
        height,
        bgra: vec![90; (width * height * 4) as usize].into(),
    }
}

/// Deletes from the list, and says when it did.
struct LoggedFiles {
    log: Log,
    inner: Arc<FakeFiles>,
}

impl RecordingFiles for LoggedFiles {
    fn trash_unsupported(&self) -> bool {
        false
    }

    fn delete(&self, path: &Path) -> Result<(), String> {
        self.log
            .lock()
            .unwrap()
            .push(format!("delete {}", name(path)));
        self.inner.delete(path)
    }
}

struct Opened {
    cx: VisualTestContext,
    tab: Entity<LibraryTab>,
    log: Log,
    /// What was asked of the player under the pointer.
    glances: Log,
    videos: Arc<FakeLister>,
    book: Arc<InMemoryClipBook>,
    remux: Arc<FakeRemux>,
}

fn video(name: &str) -> LibraryEntry {
    entry(name, LibraryState::Complete, Container::FMp4)
}

fn shot(name: &str) -> LibraryEntry {
    let mut shot = entry(name, LibraryState::Complete, Container::Mp4);
    shot.container = None;
    shot.duration = None;
    shot.pixels = Some((400, 200));
    shot
}

/// Two recordings, one of another program, one replay.
fn videos() -> Vec<LibraryEntry> {
    let mut foreign = video("Holiday.mp4");
    foreign.made_here = false;
    vec![
        video("One.mp4"),
        video("Two.mp4"),
        foreign,
        video("Replay 2026-12-22 14-03-05.mp4"),
    ]
}

/// `entries`, each a minute older than the one before it: the tab lists
/// the newest first.
fn newest_first(mut entries: Vec<LibraryEntry>) -> Vec<LibraryEntry> {
    let now = SystemTime::now();
    let ages = (1..).map(|minutes| Duration::from_secs(minutes * 60));
    for (entry, age) in entries.iter_mut().zip(ages) {
        entry.modified = Some(now - age);
    }
    entries
}

fn open_with(entries: Vec<LibraryEntry>, opens: ClipPhase) -> Opened {
    open_sized(entries, opens, (4, 2))
}

/// `first` is the size of the thumbnails read.
fn open_sized(entries: Vec<LibraryEntry>, opens: ClipPhase, first: (u32, u32)) -> Opened {
    let log = Log::default();
    let glances = Log::default();
    let videos = FakeLister::with(newest_first(entries));
    let book = Arc::new(InMemoryClipBook::default());
    let remux = Arc::new(FakeRemux::default());
    let shots = newest_first(vec![shot("Shot.png"), shot("Other.png")]);
    let media = MediaServices {
        library: Some(Arc::clone(&videos) as _),
        screenshots: Some(FakeLister::with(shots) as _),
        player: Some(Arc::new(FakePlayer {
            log: Arc::clone(&log),
            state: Mutex::default(),
            opens: opens.clone(),
        }) as _),
        glance: Some(Arc::new(FakePlayer {
            log: Arc::clone(&glances),
            state: Mutex::default(),
            opens,
        }) as _),
        pictures: Some(Arc::new(FakePictures {
            log: Arc::clone(&log),
            pixels: (400, 200),
            first,
        }) as _),
        files: Some(Arc::new(LoggedFiles {
            log: Arc::clone(&log),
            inner: FakeFiles::over(&videos),
        }) as _),
        opener: Arc::new(FakeOpener::default()) as _,
        book: Some(Arc::clone(&book) as _),
        remux: Some(Arc::clone(&remux) as _),
        ..MediaServices::none()
    };
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        media,
        recordings_folder: Arc::new(FakeFolder),
        ..UiServices::in_memory()
    });
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1440.0), px(900.0)), LibraryTab::new);
    let tab = window.root(&mut app).expect("the root is the tab");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.update(|window, _| window.activate_window());
    tab.update(&mut cx, LibraryTab::shown);
    frames(&mut cx, 4);
    Opened {
        cx,
        tab,
        log,
        glances,
        videos,
        book,
        remux,
    }
}

fn opened() -> Opened {
    open_with(videos(), ClipPhase::Ready)
}

impl Opened {
    /// The parts saved.
    fn cuts(&self) -> Vec<(Duration, Duration)> {
        self.remux.cuts.lock().unwrap().clone()
    }

    /// What was asked since the last call, thumbnails left out.
    fn asked(&self) -> Vec<String> {
        let mut said = std::mem::take(&mut *self.log.lock().unwrap());
        said.retain(|said| !said.starts_with("thumbnail"));
        said
    }

    fn click(&mut self, selector: &'static str) {
        let bounds = self
            .cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is drawn"));
        self.cx.simulate_click(bounds.center(), Modifiers::none());
        frames(&mut self.cx, 3);
    }

    /// What was asked of the player under the pointer since the last call.
    fn glanced(&self) -> Vec<String> {
        std::mem::take(&mut *self.glances.lock().unwrap())
    }

    fn is_drawn(&mut self, selector: &'static str) -> bool {
        self.cx.debug_bounds(selector).is_some()
    }

    /// Move the pointer to the middle of `selector`.
    fn point_at(&mut self, selector: &'static str) {
        let at = self.cx.debug_bounds(selector).unwrap().center();
        self.cx.simulate_mouse_move(at, None, Modifiers::none());
        frames(&mut self.cx, 2);
    }

    /// Let `time` pass, a frame at a time.
    fn wait(&mut self, time: Duration) {
        let count = time.as_millis().div_ceil(FRAME.as_millis());
        frames(&mut self.cx, u32::try_from(count).unwrap());
    }

    /// A double click where `selector` is before the first press.
    fn double_click(&mut self, selector: &'static str) {
        let position = self.cx.debug_bounds(selector).unwrap().center();
        for click_count in [1, 2] {
            self.cx.simulate_event(MouseDownEvent {
                position,
                modifiers: Modifiers::none(),
                button: MouseButton::Left,
                click_count,
                first_mouse: false,
            });
            self.cx.simulate_event(MouseUpEvent {
                position,
                modifiers: Modifiers::none(),
                button: MouseButton::Left,
                click_count,
            });
            frames(&mut self.cx, 3);
        }
    }

    fn names(&self) -> Vec<String> {
        self.tab.read_with(&self.cx, |tab, cx| {
            let list = tab.list.read(cx);
            list.listed()
        })
    }

    fn show(&mut self, kind: LibraryKind) {
        self.tab
            .update(&mut self.cx, |tab, cx| tab.show_kind(kind, cx));
        frames(&mut self.cx, 4);
    }

    fn state(&self) -> ClipState {
        self.tab
            .read_with(&self.cx, |tab, cx| tab.clip.read(cx).state().clone())
    }
}

#[test]
fn each_list_has_its_own_files_and_none_of_another_program() {
    let mut opened = opened();
    assert_eq!(opened.names(), ["One.mp4", "Two.mp4"]);
    assert!(!opened.is_drawn("library-panel"));
    assert!(opened.cx.debug_bounds("library-filter").is_some());
    opened.show(LibraryKind::Replay);
    assert_eq!(opened.names(), ["Replay 2026-12-22 14-03-05.mp4"]);
    opened.show(LibraryKind::Screenshot);
    assert_eq!(opened.names(), ["Shot.png", "Other.png"]);
    assert!(
        opened.cx.debug_bounds("library-filter").is_none(),
        "screenshots have no states to filter by"
    );
    opened.show(LibraryKind::Recording);
    assert_eq!(opened.names(), ["One.mp4", "Two.mp4"]);
}

#[test]
fn a_click_shows_a_video_paused_and_a_double_click_plays_it() {
    let mut opened = opened();
    assert_eq!(opened.asked(), [""; 0], "nothing is opened unasked");
    opened.click("library-line-0");
    assert_eq!(opened.asked(), ["volume 100", "open One.mp4"]);
    assert!(opened.cx.debug_bounds("library-picture").is_some());
    assert!(!opened.state().playing);

    opened.double_click("library-line-1");
    assert_eq!(opened.asked(), ["volume 100", "open Two.mp4", "play"]);
    assert!(opened.state().playing);
    opened.click("library-play");
    assert_eq!(opened.asked(), ["pause"]);
}

#[test]
fn leaving_the_tab_closes_the_file_and_coming_back_opens_it_where_it_was() {
    let mut opened = opened();
    opened.click("library-line-0");
    opened.click("library-play");
    opened.tab.update(&mut opened.cx, |tab, cx| {
        let clip = tab.clip.clone();
        let window = tab.window;
        cx.defer(move |cx| {
            window
                .update(cx, |_, window, cx| {
                    clip.update(cx, |clip, cx| {
                        clip.seek(Duration::from_secs(90), window, cx);
                    });
                })
                .unwrap();
        });
    });
    frames(&mut opened.cx, 3);
    opened.asked();
    opened.tab.update(&mut opened.cx, LibraryTab::leave);
    frames(&mut opened.cx, 3);
    assert_eq!(opened.asked(), ["close"]);
    opened.tab.update(&mut opened.cx, LibraryTab::shown);
    frames(&mut opened.cx, 3);
    assert_eq!(opened.asked(), ["volume 100", "open One.mp4", "seek 90"]);
    assert!(!opened.state().playing, "it does not play by itself");
}

#[test]
fn a_deletion_waits_until_nothing_holds_the_file() {
    let mut opened = opened();
    opened.click("library-line-0");
    opened.click("library-play");
    opened.asked();
    opened.click("library-delete-0");
    assert_eq!(opened.asked(), [""; 0], "it asks first");
    opened.click("library-confirm-delete");
    assert_eq!(
        opened.asked(),
        ["close", "wait closed", "delete One.mp4", "close"],
        "closed before the deletion, then nothing is chosen"
    );
    assert_eq!(opened.names(), ["Two.mp4"]);
    assert!(!opened.is_drawn("library-panel"));
}

#[test]
fn a_file_that_does_not_say_its_length_has_the_one_of_the_list() {
    let mut fragmented = video("Fragmented.mp4");
    fragmented.duration = Some(Duration::from_secs(90));
    let mut opened = open_with(vec![fragmented], ClipPhase::Ready);
    opened.click("library-line-0");
    assert_eq!(opened.state().phase, ClipPhase::Ready);
    assert_eq!(opened.state().duration, None);
    let length = opened
        .tab
        .read_with(&opened.cx, |tab, cx| tab.clip.read(cx).length());
    assert_eq!(length, Duration::from_secs(90));
}

#[test]
fn a_file_being_recorded_is_listed_but_not_opened() {
    let mut recording = video("Now.mp4");
    recording.state = LibraryState::Recording;
    let mut opened = open_with(vec![recording], ClipPhase::Ready);
    opened.click("library-line-0");
    assert!(opened.cx.debug_bounds("library-play-later").is_some());
    let log = opened.log.lock().unwrap().clone();
    assert!(
        !log.iter().any(|said| said.contains("Now.mp4")),
        "not even for a thumbnail: {log:?}"
    );
}

#[test]
fn a_file_that_cannot_be_played_says_why_in_the_users_language() {
    let mut opened = open_with(
        videos(),
        ClipPhase::Failed("The video could not be opened.".to_owned()),
    );
    opened.cx.update(|_, cx| {
        choose(LanguageChoice::Fixed(Language::French), cx);
    });
    opened.click("library-line-0");
    assert!(opened.cx.debug_bounds("library-player-says").is_some());
    assert!(opened.cx.debug_bounds("library-picture").is_none());
    opened.asked();
    opened.click("library-play");
    assert_eq!(
        opened.asked(),
        ["volume 100", "open One.mp4", "play"],
        "Play tries again"
    );
}

#[test]
fn a_screenshot_is_read_for_its_place_and_whole_once_zoomed() {
    let mut opened = opened();
    opened.show(LibraryKind::Screenshot);
    opened.log.lock().unwrap().clear();
    opened.click("library-line-0");
    assert!(opened.cx.debug_bounds("library-photo").is_some());
    let photo = opened.tab.read_with(&opened.cx, |tab, _| tab.photo.clone());
    assert_eq!(
        photo.read_with(&opened.cx, |photo, _| photo.shown_size()),
        Some((400, 200))
    );
    let reads = opened.asked();
    assert_eq!(reads.len(), 1, "{reads:?}");

    opened.cx.update(|window, cx| {
        let stage = photo.read(cx).stage.clone();
        window.focus(&stage, cx);
    });
    press(&mut opened.cx, "=");
    press(&mut opened.cx, "=");
    photo.read_with(&opened.cx, |photo, _| assert_eq!(photo.zoom, Zoom::Two));
    let drawn = opened.cx.debug_bounds("library-photo").unwrap();
    let scale = opened.cx.update(|window, _| window.scale_factor());
    assert!((f32::from(drawn.size.width) * scale - 800.0).abs() < 1.0);
    assert_eq!(opened.asked(), [""; 0], "it was read whole already");
    press(&mut opened.cx, "0");
    photo.read_with(&opened.cx, |photo, _| assert_eq!(photo.zoom, Zoom::Fit));
}

#[test]
fn a_double_click_plays_the_file_even_where_the_panel_opens() {
    let many = (0..40).map(|at| video(&format!("{at:02}.mp4"))).collect();
    let mut opened = open_with(many, ClipPhase::Ready);
    // On the right, where the panel comes with the first click.
    opened.double_click("library-line-9");
    assert_eq!(opened.asked(), ["volume 100", "open 09.mp4", "play"]);
    assert!(opened.state().playing);
}

#[test]
fn the_panel_is_there_only_with_a_file_chosen() {
    let many = (0..40).map(|at| video(&format!("{at:02}.mp4"))).collect();
    let mut opened = open_with(many, ClipPhase::Ready);
    let width = |opened: &mut Opened| opened.cx.debug_bounds("library-list").unwrap().size.width;
    let whole = width(&mut opened);
    opened.click("library-line-10");
    assert!(opened.is_drawn("library-panel"));
    assert!(width(&mut opened) < whole * 0.5);
    let list = opened.cx.debug_bounds("library-list").unwrap();
    let card = opened.cx.debug_bounds("library-line-10").unwrap();
    assert!(
        list.contains(&card.center()),
        "the card chosen stays in view"
    );
    opened.asked();
    opened.click("library-close");
    assert!(!opened.is_drawn("library-panel"));
    assert_eq!(opened.asked(), ["close"]);
    assert_eq!(width(&mut opened), whole);

    // The focus is back in the grid: the keyboard goes on from there.
    press(&mut opened.cx, "end");
    assert_eq!(opened.asked(), ["volume 100", "open 39.mp4"]);
    press(&mut opened.cx, "escape");
    assert!(!opened.is_drawn("library-panel"));
    assert_eq!(opened.asked(), ["close"]);
}

#[test]
fn the_search_narrows_the_grid_and_escape_empties_it() {
    let mut opened = opened();
    opened.click("library-line-0");
    opened.asked();
    opened.click("library-search");
    opened.cx.simulate_input("two");
    frames(&mut opened.cx, 3);
    assert_eq!(opened.names(), ["Two.mp4"]);
    assert_eq!(opened.asked(), ["close"], "the file shown was not found");
    opened.cx.simulate_input(" x");
    frames(&mut opened.cx, 3);
    assert_eq!(opened.names(), [""; 0]);
    assert!(opened.is_drawn("library-placeholder"));
    press(&mut opened.cx, "escape");
    assert_eq!(opened.names(), ["One.mp4", "Two.mp4"]);
}

#[test]
fn a_video_plays_on_its_card_once_the_pointer_rests_there() {
    let mut opened = opened();
    opened.point_at("library-line-0");
    opened.wait(REST / 2);
    opened.point_at("library-line-1");
    opened.wait(REST / 2);
    assert_eq!(opened.glanced(), ["close"], "crossing a card opens nothing");
    opened.wait(REST);
    assert_eq!(opened.glanced(), ["open Two.mp4", "play"]);
    assert!(opened.is_drawn("library-glance"));
    assert_eq!(opened.asked(), [""; 0], "the player is left alone");
    opened.point_at("library-count");
    assert_eq!(opened.glanced(), ["close"]);
    assert!(!opened.is_drawn("library-glance"));

    // Forgotten there, it ends by itself.
    opened.point_at("library-line-0");
    opened.wait(LONGEST + REST * 2);
    assert_eq!(opened.glanced(), ["open One.mp4", "play", "close"]);
}

#[test]
fn what_plays_under_the_pointer_lets_its_file_go() {
    let playing = || {
        let mut opened = opened();
        opened.point_at("library-line-0");
        opened.wait(REST * 2);
        assert_eq!(opened.glanced(), ["open One.mp4", "play"]);
        opened
    };
    let mut opened = playing();
    opened.click("library-line-0");
    assert_eq!(opened.glanced(), ["close"], "it is open beside the grid");
    opened.point_at("library-count");
    opened.point_at("library-line-0");
    opened.wait(REST * 2);
    assert_eq!(opened.glanced(), [""; 0]);

    let mut opened = playing();
    opened.tab.update(&mut opened.cx, LibraryTab::leave);
    frames(&mut opened.cx, 2);
    assert_eq!(opened.glanced(), ["close"]);

    let mut opened = playing();
    opened.show(LibraryKind::Screenshot);
    assert_eq!(opened.glanced(), ["close"]);
    opened.point_at("library-line-1");
    opened.wait(REST * 2);
    assert_eq!(opened.glanced(), [""; 0], "a screenshot does not play");
}

#[test]
fn a_deletion_waits_for_what_plays_under_the_pointer_too() {
    let mut opened = opened();
    opened.click("library-line-0");
    opened.click("library-delete-0");
    opened.point_at("library-line-1");
    opened.wait(REST * 2);
    assert_eq!(opened.glanced(), ["open Two.mp4", "play"]);
    let list = opened.tab.read_with(&opened.cx, |tab, _| tab.list.clone());
    opened.cx.update(|window, cx| {
        list.update(cx, |list, cx| list.confirm_delete(window, cx));
    });
    frames(&mut opened.cx, 3);
    assert_eq!(opened.glanced(), ["close", "wait closed"]);
    assert_eq!(opened.names(), ["Two.mp4"]);
}

#[test]
fn a_file_being_recorded_does_not_play_under_the_pointer() {
    let mut recording = video("Now.mp4");
    recording.state = LibraryState::Recording;
    let mut opened = open_with(vec![recording], ClipPhase::Ready);
    opened.point_at("library-line-0");
    opened.wait(REST * 2);
    assert_eq!(opened.glanced(), [""; 0]);
}

#[test]
fn only_the_cards_in_view_get_a_thumbnail_and_the_memory_is_bounded() {
    let many = (0..300).map(|at| video(&format!("{at:03}.mp4"))).collect();
    // Half a megabyte each.
    let mut opened = open_sized(many, ClipPhase::Ready, (480, 270));
    frames(&mut opened.cx, 60);
    let shown = |opened: &Opened| {
        opened
            .tab
            .read_with(&opened.cx, |tab, cx| tab.list.read(cx).thumbnails_shown())
    };
    let first = shown(&opened);
    assert!((5..50).contains(&first), "{first} thumbnails");
    let list = opened.tab.read_with(&opened.cx, |tab, _| tab.list.clone());
    for index in (0..300).step_by(10) {
        list.update(&mut opened.cx, |list, cx| list.choose(index, cx));
        frames(&mut opened.cx, 20);
    }
    let kept = shown(&opened);
    assert!((30..=48).contains(&kept), "{kept} thumbnails kept");
    opened.tab.update(&mut opened.cx, LibraryTab::leave);
    assert_eq!(shown(&opened), 0, "none once the tab is left");
}

#[test]
fn the_keyboard_alone_chooses_plays_and_moves_in_a_video() {
    let mut opened = opened();
    let list = opened.tab.read_with(&opened.cx, |tab, _| tab.list.clone());
    let focus = list.read_with(&opened.cx, |list, _| list.list_focus().unwrap());
    opened.cx.update(|window, cx| window.focus(&focus, cx));
    press(&mut opened.cx, "right");
    press(&mut opened.cx, "right");
    press(&mut opened.cx, "enter");
    assert_eq!(
        opened.asked(),
        [
            "volume 100",
            "open One.mp4",
            "volume 100",
            "open Two.mp4",
            "play"
        ]
    );
    let (kinds, stage) = opened.tab.read_with(&opened.cx, |tab, cx| {
        (tab.kinds.clone(), tab.clip.read(cx).stage.clone())
    });
    // From the kinds to the picture with Tab alone.
    opened.cx.update(|window, cx| window.focus(&kinds, cx));
    let reached = (0..40).any(|_| {
        press(&mut opened.cx, "tab");
        opened.cx.update(|window, _| stage.is_focused(window))
    });
    assert!(reached, "Tab reaches the picture");
    press(&mut opened.cx, "right");
    press(&mut opened.cx, "space");
    assert_eq!(opened.asked(), ["seek 5", "pause"]);
    press(&mut opened.cx, "end");
    assert_eq!(opened.asked(), ["seek 600"]);
}

#[test]
fn a_new_reading_keeps_the_file_chosen_unless_it_is_gone() {
    let mut opened = opened();
    opened.click("library-line-1");
    opened.asked();
    let mut new = video("New.mp4");
    new.modified = Some(SystemTime::now());
    opened.videos.entries.lock().unwrap().insert(0, new);
    opened.tab.update(&mut opened.cx, LibraryTab::shown);
    frames(&mut opened.cx, 4);
    let chosen = |opened: &Opened| -> Option<PathBuf> {
        opened.tab.read_with(&opened.cx, |tab, cx| {
            tab.list.read(cx).chosen().map(|file| file.path)
        })
    };
    assert_eq!(chosen(&opened), Some(file("Two.mp4")));
    assert_eq!(opened.asked(), [""; 0], "the player is left alone");
    opened.videos.remove(&file("Two.mp4"));
    opened.tab.update(&mut opened.cx, LibraryTab::shown);
    frames(&mut opened.cx, 4);
    assert_eq!(chosen(&opened), None);
    assert_eq!(opened.asked(), ["close"]);
}

#[test]
fn a_clip_is_marked_from_its_panel_and_forgotten_with_its_file() {
    let names = [
        "Replay 2026-12-22 14-03-05 Ori.mp4",
        "Replay 2026-12-22 14-02-05.mp4",
    ];
    let mut opened = open_with(names.map(video).to_vec(), ClipPhase::Ready);
    // Only the clips have favourites and games.
    opened.show(LibraryKind::Recording);
    assert!(!opened.is_drawn("library-shelf"));
    opened.show(LibraryKind::Replay);
    assert!(opened.is_drawn("library-shelf"));
    assert!(!opened.is_drawn("library-star-0"));

    opened.click("library-line-0");
    opened.click("library-favourite-0");
    assert!(opened.is_drawn("library-star-0"));
    assert!(!opened.is_drawn("library-star-1"));
    let clips = opened.book.clips();
    assert_eq!(clips.len(), 1);
    assert!(clips[0].favourite && clips[0].path.ends_with(names[0]));

    opened.click("library-favourite-0");
    assert!(!opened.is_drawn("library-star-0"));
    assert_eq!(opened.book.clips().len(), 0);

    opened.click("library-favourite-0");
    opened.click("library-delete-0");
    opened.click("library-confirm-delete");
    assert_eq!(opened.names(), [names[1]]);
    assert_eq!(
        opened.book.clips().len(),
        0,
        "nothing marks what comes next"
    );
}

#[test]
fn a_part_is_saved_between_the_two_places_chosen() {
    let mut opened = opened();
    assert!(!opened.is_drawn("library-trim-save"));
    opened.click("library-line-0");
    opened.click("library-trim-save");
    assert_eq!(opened.cuts().len(), 0, "nothing is chosen yet");

    // From where the player is to the end, then to an end chosen.
    let seek = |opened: &mut Opened, seconds| {
        let clip = opened.tab.read_with(&opened.cx, |tab, _| tab.clip.clone());
        opened.cx.update(|window, cx| {
            clip.update(cx, |clip, cx| {
                clip.seek(Duration::from_secs(seconds), window, cx);
            });
        });
        frames(&mut opened.cx, 2);
    };
    seek(&mut opened, 40);
    opened.click("library-trim-start");
    opened.click("library-trim-save");
    seek(&mut opened, 70);
    opened.click("library-trim-end");
    opened.click("library-trim-save");
    let part = |from, to| (Duration::from_secs(from), Duration::from_secs(to));
    assert_eq!(opened.cuts(), [part(40, 600), part(40, 70)]);
    assert!(opened.is_drawn("library-message"));

    // An end before the start is no part, and another file starts anew.
    seek(&mut opened, 10);
    opened.click("library-trim-end");
    opened.click("library-trim-save");
    opened.click("library-line-1");
    opened.click("library-trim-save");
    assert_eq!(opened.cuts().len(), 2);

    opened.show(LibraryKind::Screenshot);
    opened.click("library-line-0");
    assert!(
        !opened.is_drawn("library-trim-save"),
        "a photo has no parts"
    );
}

/// Choose the part from 40 seconds to the end of the first file.
fn a_part_chosen(opened: &mut Opened) -> (Duration, Duration) {
    opened.click("library-line-0");
    let clip = opened.tab.read_with(&opened.cx, |tab, _| tab.clip.clone());
    opened.cx.update(|window, cx| {
        clip.update(cx, |clip, cx| {
            clip.seek(Duration::from_secs(40), window, cx);
        });
    });
    frames(&mut opened.cx, 2);
    opened.click("library-trim-start");
    (Duration::from_secs(40), Duration::from_secs(600))
}

#[test]
fn an_exact_part_that_cannot_be_is_offered_from_a_keyframe() {
    let mut opened = opened();
    opened.click("library-line-0");
    opened.click("library-trim-exact");
    assert_eq!(opened.remux.exact.lock().unwrap().len(), 0, "no part yet");
    let part = a_part_chosen(&mut opened);
    opened.click("library-trim-exact");
    assert_eq!(*opened.remux.exact.lock().unwrap(), [part]);
    assert!(opened.is_drawn("library-message"));
    assert!(!opened.is_drawn("library-trim-offer"));

    // The keyframe cut is there for the keyboard too, once.
    *opened.remux.refuses.lock().unwrap() = Some(RemuxFailure::Remux(RemuxError::Differs));
    opened.click("library-trim-exact");
    assert!(opened.is_drawn("library-trim-offer"));
    opened.click("library-trim-end");
    assert!(!opened.is_drawn("library-trim-offer"), "of another part");
    opened.click("library-line-1");
    let part = a_part_chosen(&mut opened);
    opened.click("library-trim-exact");
    assert_eq!(opened.cuts().len(), 0, "nothing is written unasked");
    let offer = opened
        .tab
        .read_with(&opened.cx, |tab, _| tab.trim.offer_stop.clone());
    opened.cx.update(|window, cx| window.focus(&offer, cx));
    press(&mut opened.cx, "enter");
    assert_eq!(opened.cuts(), [part]);
    assert!(!opened.is_drawn("library-trim-offer"));

    // A failure a keyframe does not help with offers nothing.
    *opened.remux.refuses.lock().unwrap() = Some(RemuxFailure::Remux(RemuxError::Full));
    opened.click("library-trim-exact");
    assert!(!opened.is_drawn("library-trim-offer"));
}

#[test]
fn a_system_that_encodes_no_picture_again_keeps_the_keyframe_cut() {
    let mut opened = opened();
    opened.remux.no_edits.store(true, Ordering::SeqCst);
    let part = a_part_chosen(&mut opened);
    opened.click("library-trim-exact");
    assert_eq!(opened.remux.exact.lock().unwrap().len(), 0);
    opened.click("library-trim-save");
    assert_eq!(opened.cuts(), [part]);
}

#[test]
fn a_vertical_version_is_framed_over_the_picture_and_saved() {
    let mut opened = opened();
    opened.click("library-line-0");
    opened.click("library-tall-open");
    assert!(opened.is_drawn("library-tall-frame"));
    let place = |opened: &mut Opened, id| opened.cx.debug_bounds(id).expect("it is drawn");
    let frame = place(&mut opened, "library-tall-frame");
    let shape = f32::from(frame.size.width) / f32::from(frame.size.height);
    assert!((shape - 9.0 / 16.0).abs() < 0.01, "{shape}");
    let picture = place(&mut opened, "library-tall");
    let middle = |place: gpui::Bounds<gpui::Pixels>| f32::from(place.center().x);
    assert!((middle(frame) - middle(picture)).abs() < 1.0);

    // The frame has the focus: the keyboard moves it, then saves.
    press(&mut opened.cx, "end");
    let right = place(&mut opened, "library-tall-frame");
    assert!(f32::from((right.right() - picture.right()).abs()) < 1.0);
    press(&mut opened.cx, "left");
    opened.asked();
    opened.click("library-tall-save");
    assert_eq!(
        *opened.remux.tall.lock().unwrap(),
        [(
            (Duration::ZERO, Duration::from_secs(601)),
            TallFrame::new(980)
        )],
        "the whole video when no part is chosen"
    );
    assert!(!opened.is_drawn("library-tall-frame"));
    assert!(opened.is_drawn("library-message"));

    // Of the part chosen; a press moves the frame and does not play.
    let part = a_part_chosen(&mut opened);
    opened.click("library-tall-open");
    opened.asked();
    opened.click("library-tall");
    assert_eq!(opened.asked(), [""; 0]);
    opened.click("library-tall-save");
    let last = opened.remux.tall.lock().unwrap().last().copied();
    assert_eq!(last, Some((part, TallFrame::MIDDLE)));

    // Escape takes the frame away, and only then closes the file.
    opened.click("library-tall-open");
    press(&mut opened.cx, "escape");
    assert!(!opened.is_drawn("library-tall-frame"));
    assert!(opened.is_drawn("library-panel"));
    // The first one hides the tooltip of the button that has the focus.
    press(&mut opened.cx, "escape");
    press(&mut opened.cx, "escape");
    assert!(!opened.is_drawn("library-panel"));
    assert_eq!(opened.remux.tall.lock().unwrap().len(), 2);
}

#[test]
fn no_vertical_version_is_framed_where_nothing_encodes_it() {
    let mut opened = opened();
    opened.remux.no_edits.store(true, Ordering::SeqCst);
    opened.click("library-line-0");
    opened.click("library-tall-open");
    assert!(!opened.is_drawn("library-tall-frame"));
}

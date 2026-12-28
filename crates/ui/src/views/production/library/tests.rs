//! The recordings library in a headless window (ADR-0040): opened by its
//! shortcut and its button, listed through a fake lister, every action
//! through a fake port, disabled actions without their port, and the
//! whole of it from the keyboard.

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;

use gpui::{AppContext as _, Entity, Modifiers, VisualTestContext};
use openrecord_application::ports::muxing::Container;
use openrecord_application::ports::recorder::Recorder;
use openrecord_application::ports::recording_library::LibraryState;

use super::model::{
    Allowed, Listing, ReadAnswer, CONVERT_UNAVAILABLE, DELETE_UNAVAILABLE, STEMS_UNAVAILABLE,
    UNAVAILABLE,
};
use super::LibraryView;
use crate::locale::{text, Language, Reason};
use crate::media::MediaServices;
use crate::native::notifications::{NotificationTone, Notifications};
use crate::views::production::actions::LIBRARY;
use crate::views::production::media_fakes::{
    entry, file, folder, frames, open, press, FakeFiles, FakeLister, FakeOpener, FakeRecorder,
    FakeRemux, FakeStems, Opened,
};
use crate::views::production::surfaces::Drawer;
use crate::views::production::ProductionView;
use openrecord_application::ports::recording_library::{Library, LibraryError};
use openrecord_application::ports::recordings_folder::FolderSource;
use openrecord_application::ports::remux::stems::StemError;
use openrecord_application::ports::remux::RemuxError;
use openrecord_application::services::remux::stems::StemFailure;
use openrecord_application::services::remux::RemuxFailure;

/// Two recordings: a finished fragmented MP4, then a Matroska a minute
/// older, listed in that order (newest first).
fn two() -> Arc<FakeLister> {
    let mut older = entry("Older.mkv", LibraryState::Complete, Container::Mkv);
    older.modified = older
        .modified
        .map(|at| at - std::time::Duration::from_secs(60));
    FakeLister::with(vec![
        entry("Clip.mp4", LibraryState::Complete, Container::FMp4),
        older,
    ])
}

struct Ports {
    lister: Arc<FakeLister>,
    opener: Arc<FakeOpener>,
    remux: Arc<FakeRemux>,
    stems: Arc<FakeStems>,
    files: Arc<FakeFiles>,
}

/// Every port of the library over `lister`.
fn all(lister: Arc<FakeLister>) -> (MediaServices, Ports) {
    let opener = Arc::new(FakeOpener::default());
    let remux = Arc::new(FakeRemux::default());
    let stems = Arc::new(FakeStems::default());
    let files = FakeFiles::over(&lister);
    let media = MediaServices {
        library: Some(Arc::clone(&lister) as _),
        remux: Some(Arc::clone(&remux) as _),
        stems: Some(Arc::clone(&stems) as _),
        files: Some(Arc::clone(&files) as _),
        opener: Arc::clone(&opener) as _,
        ..MediaServices::none()
    };
    (
        media,
        Ports {
            lister,
            opener,
            remux,
            stems,
            files,
        },
    )
}

fn library(view: &Entity<ProductionView>, cx: &mut VisualTestContext) -> Entity<LibraryView> {
    view.read_with(cx, |view, _| view.library.clone())
}

fn is_open(view: &Entity<ProductionView>, cx: &mut VisualTestContext) -> bool {
    view.read_with(cx, |view, _| view.surfaces.is_open(Drawer::Library))
}

/// Open the library with its shortcut.
fn open_library(view: &Entity<ProductionView>, cx: &mut VisualTestContext) {
    crate::test_keys::press(cx, LIBRARY.keys);
    frames(cx, 3);
    assert!(is_open(view, cx), "the shortcut opens the library");
}

fn message(library: &Entity<LibraryView>, cx: &mut VisualTestContext) -> Option<String> {
    library.read_with(cx, |library, _| {
        library
            .model
            .message(Language::English)
            .map(|message| message.to_string())
    })
}

/// Whether the focus is on the handle `pick` chooses.
fn focused(
    library: &Entity<LibraryView>,
    cx: &mut VisualTestContext,
    pick: impl Fn(&LibraryView) -> &gpui::FocusHandle,
) -> bool {
    cx.update(|window, cx| library.read_with(cx, |library, _| pick(library).is_focused(window)))
}

fn focus(
    library: &Entity<LibraryView>,
    cx: &mut VisualTestContext,
    pick: impl Fn(&LibraryView) -> &gpui::FocusHandle,
) {
    cx.update(|window, cx| {
        let handle = library.read_with(cx, |library, _| pick(library).clone());
        handle.focus(window, cx);
    });
    frames(cx, 1);
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"));
    cx.simulate_click(bounds.center(), Modifiers::none());
    frames(cx, 2);
}

#[test]
fn the_shortcut_opens_the_list_and_escape_closes_it() {
    let recorder = FakeRecorder::recording(file("Now.mp4"));
    let (media, ports) = all(two());
    let Opened { mut cx, view } = open(media, Some(recorder as Arc<dyn Recorder>));
    assert!(
        ports.lister.lists().is_empty(),
        "nothing is read while closed"
    );
    open_library(&view, &mut cx);
    assert!(cx.debug_bounds("library-drawer").is_some());
    // The folder is listed once, with the file being recorded.
    assert_eq!(
        ports.lister.lists(),
        vec![(folder(), vec![file("Now.mp4")])]
    );
    let library = library(&view, &mut cx);
    let rows = library.read_with(&cx, |library, _| library.model.rows.clone());
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].name.as_ref(), "Clip.mp4");
    assert_eq!(
        rows[0].details.as_ref(),
        "2 h ago · 2 min 05 s · 412 MB · Fragmented MP4"
    );
    assert_eq!(
        rows[1].details.as_ref(),
        "2 h ago · 2 min 05 s · 412 MB · Matroska"
    );
    assert!(cx.debug_bounds("library-row-0").is_some());
    assert!(cx.debug_bounds("library-row-1").is_some());
    // Convert is offered for the fragmented MP4 and for the Matroska, whose
    // H.264 and Opus an MP4 holds.
    assert!(cx.debug_bounds("library-convert-0").is_some());
    assert!(cx.debug_bounds("library-convert-1").is_some());

    cx.simulate_keystrokes("escape");
    frames(&mut cx, 2);
    assert!(!is_open(&view, &mut cx), "Escape closes the library");
    // The shortcut opens it again and reads the folder anew.
    open_library(&view, &mut cx);
    assert_eq!(ports.lister.lists().len(), 2);
}

#[test]
fn the_bar_button_opens_and_closes_the_library() {
    let (media, ports) = all(two());
    let Opened { mut cx, view } = open(media, None);
    click(&mut cx, "library-toggle");
    assert!(is_open(&view, &mut cx));
    assert_eq!(ports.lister.lists().len(), 1);
    click(&mut cx, "library-toggle");
    assert!(!is_open(&view, &mut cx));
}

#[test]
fn without_a_lister_the_library_says_why_and_opens_nothing() {
    let opener = Arc::new(FakeOpener::default());
    let media = MediaServices {
        opener: Arc::clone(&opener) as _,
        ..MediaServices::none()
    };
    let Opened { mut cx, view } = open(media, None);
    open_library(&view, &mut cx);
    let library = library(&view, &mut cx);
    let placeholder = library.read_with(&cx, |library, _| {
        library.model.placeholder(Language::English)
    });
    assert_eq!(
        placeholder.as_deref(),
        Some(text(UNAVAILABLE, Language::English))
    );
    assert!(cx.debug_bounds("library-placeholder").is_some());
    // Open folder has no folder to open.
    click(&mut cx, "library-open-folder");
    assert_eq!(opener.folders(), Vec::<PathBuf>::new());
}

#[test]
fn open_folder_and_show_in_folder_go_through_the_opener() {
    let (media, ports) = all(two());
    let Opened { mut cx, view } = open(media, None);
    open_library(&view, &mut cx);
    click(&mut cx, "library-open-folder");
    assert_eq!(ports.opener.folders(), vec![folder()]);
    click(&mut cx, "library-show-1");
    assert_eq!(ports.opener.files(), vec![file("Older.mkv")]);
}

#[test]
fn show_in_folder_says_when_the_file_is_gone_and_reads_again() {
    let (media, ports) = all(two());
    let Opened { mut cx, view } = open(media, None);
    open_library(&view, &mut cx);
    ports
        .opener
        .gone
        .lock()
        .expect("the files gone")
        .push(file("Older.mkv"));
    click(&mut cx, "library-show-1");
    assert_eq!(ports.opener.files(), Vec::<PathBuf>::new());
    let library = library(&view, &mut cx);
    assert_eq!(
        message(&library, &mut cx).as_deref(),
        Some("Older.mkv is no longer in its folder.")
    );
    assert_eq!(ports.lister.lists().len(), 2, "read again");
}

#[test]
fn sort_and_show_change_the_rows_without_reading_the_folder_again() {
    let mut copy = entry(
        "Clip.recovered.mp4",
        LibraryState::RepairedCopy,
        Container::FMp4,
    );
    copy.modified = copy
        .modified
        .map(|at| at - std::time::Duration::from_secs(600));
    let lister = two();
    lister.entries.lock().expect("the entries").push(copy);
    let (media, ports) = all(lister);
    let Opened { mut cx, view } = open(media, None);
    open_library(&view, &mut cx);
    let library = library(&view, &mut cx);
    let names = |library: &Entity<LibraryView>, cx: &mut VisualTestContext| -> Vec<String> {
        library.read_with(cx, |library, _| {
            library
                .model
                .rows
                .iter()
                .map(|row| row.name.to_string())
                .collect()
        })
    };
    assert_eq!(
        names(&library, &mut cx),
        ["Clip.mp4", "Older.mkv", "Clip.recovered.mp4"]
    );
    click(&mut cx, "library-order");
    assert_eq!(
        names(&library, &mut cx),
        ["Clip.recovered.mp4", "Older.mkv", "Clip.mp4"],
        "oldest first"
    );
    click(&mut cx, "library-filter");
    assert_eq!(
        names(&library, &mut cx),
        ["Older.mkv", "Clip.mp4"],
        "finished only"
    );
    click(&mut cx, "library-filter");
    assert_eq!(names(&library, &mut cx), ["Clip.recovered.mp4"]);
    click(&mut cx, "library-filter");
    assert_eq!(names(&library, &mut cx), Vec::<String>::new());
    let placeholder = library.read_with(&cx, |library, _| {
        library.model.placeholder(Language::English)
    });
    assert_eq!(
        placeholder.as_deref(),
        Some("No recording here matches the filter.")
    );
    assert_eq!(ports.lister.lists().len(), 1, "the folder was read once");
}

#[test]
fn convert_copies_the_recording_and_reads_the_folder_again() {
    let (media, ports) = all(two());
    let Opened { mut cx, view } = open(media, None);
    open_library(&view, &mut cx);
    click(&mut cx, "library-convert-0");
    assert_eq!(
        ports.remux.calls(),
        vec![(file("Clip.mp4"), Container::Mp4)]
    );
    let library = library(&view, &mut cx);
    assert_eq!(
        message(&library, &mut cx).as_deref(),
        Some("Converted to Clip.remuxed.mp4.")
    );
    assert_eq!(ports.lister.lists().len(), 2, "read again after the copy");
    assert!(library.read_with(&cx, |library, _| library.model.busy.is_none()));
}

#[test]
fn copy_name_puts_the_folder_s_name_on_the_clipboard() {
    let (media, _ports) = all(two());
    let Opened { mut cx, view } = open(media, None);
    open_library(&view, &mut cx);
    click(&mut cx, "library-copy-folder");
    let held = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(
        held.as_deref(),
        Some("Open Record"),
        "the name, not the path"
    );
}

#[test]
fn a_conversion_is_kept_in_the_notification_centre() {
    let (media, _ports) = all(two());
    let Opened { mut cx, view } = open(media, None);
    let centre = cx.update(|_, cx| cx.new(|cx| Notifications::new(None, cx)));
    open_library(&view, &mut cx);
    click(&mut cx, "library-convert-0");
    let titles: Vec<String> = centre.read_with(&cx, |centre, _| {
        centre
            .centre()
            .all()
            .map(|posted| posted.notification.title.to_string())
            .collect()
    });
    assert_eq!(titles, ["Converted to Clip.remuxed.mp4."]);
    // Told outside the window too, in words that name no file (ADR-0247).
    let outside: Vec<_> = centre.read_with(&cx, |centre, _| {
        centre
            .centre()
            .all()
            .map(|posted| posted.notification.outside)
            .collect()
    });
    assert_eq!(
        outside,
        [Some(crate::native::BackgroundEvent::RemuxFinished)]
    );
}

#[test]
fn a_cancelled_conversion_is_not_notified_and_a_failed_one_is_with_its_reason() {
    let cancelled = super::conversion_said(
        &file("Clip.mp4"),
        &Err(RemuxFailure::Remux(RemuxError::Cancelled)),
        Language::English,
    );
    assert_eq!(cancelled.1, None);
    let failed = super::conversion_said(
        &file("Clip.mp4"),
        &Err(RemuxFailure::Remux(RemuxError::Full)),
        Language::English,
    );
    let notification = failed.1.expect("a notification");
    assert_eq!(notification.tone, NotificationTone::Failure);
    assert_eq!(notification.outside, None, "only a finished remux");
    assert_eq!(notification.title.as_ref(), failed.0.say(Language::English));
    assert_eq!(
        notification.details.as_deref(),
        Some(RemuxError::Full.to_string().as_str())
    );
    assert_eq!(
        super::folder_name(&folder()).as_deref(),
        Some("Open Record")
    );
    assert_eq!(super::folder_name(std::path::Path::new("")), None);
}

#[test]
fn convert_and_delete_without_their_ports_are_disabled_and_say_why() {
    let lister = two();
    let opener = Arc::new(FakeOpener::default());
    let media = MediaServices {
        library: Some(Arc::clone(&lister) as _),
        opener: Arc::clone(&opener) as _,
        ..MediaServices::none()
    };
    let Opened { mut cx, view } = open(media, None);
    open_library(&view, &mut cx);
    let library = library(&view, &mut cx);
    let (convert, stems, delete) = library.read_with(&cx, |library, _| {
        let row = &library.model.rows[0];
        (
            library.model.convert(),
            library.model.stems(),
            library.model.delete(row),
        )
    });
    assert_eq!(convert, Allowed::No(CONVERT_UNAVAILABLE));
    assert_eq!(stems, Allowed::No(STEMS_UNAVAILABLE));
    assert_eq!(delete, Allowed::No(DELETE_UNAVAILABLE));
    // Drawn, and a press does nothing.
    click(&mut cx, "library-convert-0");
    click(&mut cx, "library-stems-0");
    click(&mut cx, "library-delete-0");
    assert!(cx.debug_bounds("library-keep").is_none(), "no question");
    assert_eq!(message(&library, &mut cx), None);
    // Show in folder still works.
    click(&mut cx, "library-show-0");
    assert_eq!(opener.files(), vec![file("Clip.mp4")]);
}

#[test]
fn the_file_being_recorded_cannot_be_deleted() {
    let lister = FakeLister::with(vec![entry(
        "Now.mp4",
        LibraryState::Recording,
        Container::FMp4,
    )]);
    let (media, ports) = all(lister);
    let Opened { mut cx, view } = open(media, None);
    open_library(&view, &mut cx);
    click(&mut cx, "library-delete-0");
    assert!(cx.debug_bounds("library-keep").is_none(), "no question");
    assert_eq!(ports.files.deleted(), Vec::<PathBuf>::new());
    assert!(
        cx.debug_bounds("library-convert-0").is_none(),
        "not finished"
    );
}

#[test]
fn delete_asks_first_and_escape_or_keep_keeps_the_file() {
    let (media, ports) = all(two());
    let Opened { mut cx, view } = open(media, None);
    open_library(&view, &mut cx);
    let library = library(&view, &mut cx);

    // From the keyboard: Delete asks, the question takes the focus to Keep.
    focus(&library, &mut cx, |library| &library.stops.rows[0].delete);
    press(&mut cx, "enter");
    assert!(cx.debug_bounds("library-keep").is_some(), "the question");
    assert!(focused(&library, &mut cx, |library| &library.stops.keep));
    // Escape drops the question, not the dock, and the focus goes back.
    press(&mut cx, "escape");
    assert!(cx.debug_bounds("library-keep").is_none());
    assert!(is_open(&view, &mut cx));
    assert!(focused(&library, &mut cx, |library| &library.stops.rows[0].delete));
    // Keep does the same.
    press(&mut cx, "enter");
    press(&mut cx, "enter");
    assert!(cx.debug_bounds("library-keep").is_none());
    assert_eq!(ports.files.deleted(), Vec::<PathBuf>::new());
    assert_eq!(ports.lister.lists().len(), 1, "nothing changed on disk");
}

#[test]
fn delete_after_the_question_removes_the_file_and_lists_again() {
    let (media, ports) = all(two());
    let Opened { mut cx, view } = open(media, None);
    open_library(&view, &mut cx);
    let library = library(&view, &mut cx);
    focus(&library, &mut cx, |library| &library.stops.rows[0].delete);
    press(&mut cx, "enter");
    // Tab from Keep to the question's Delete, then Enter.
    press(&mut cx, "tab");
    assert!(focused(&library, &mut cx, |library| &library.stops.confirm));
    press(&mut cx, "enter");
    assert_eq!(ports.files.deleted(), vec![file("Clip.mp4")]);
    assert_eq!(
        message(&library, &mut cx).as_deref(),
        Some(concat!(
            "Moved Clip.mp4 to the ",
            openrecord_application::recycle_bin_name!(),
            "."
        ))
    );
    let names: Vec<String> = library.read_with(&cx, |library, _| {
        library
            .model
            .rows
            .iter()
            .map(|row| row.name.to_string())
            .collect()
    });
    assert_eq!(names, vec!["Older.mkv".to_owned()]);
    // The focus waits on Refresh.
    assert!(focused(&library, &mut cx, |library| &library.stops.refresh));
    assert_eq!(
        library.read_with(&cx, |library, _| library.model.listing.clone()),
        Listing::Read
    );
}

#[test]
fn tab_walks_every_control_of_the_library_in_order() {
    let (media, ports) = all(two());
    let Opened { mut cx, view } = open(media, None);
    open_library(&view, &mut cx);
    let library = library(&view, &mut cx);
    focus(&library, &mut cx, |library| &library.stops.refresh);
    let order: [fn(&LibraryView) -> &gpui::FocusHandle; 12] = [
        |library| &library.stops.open_folder,
        |library| &library.stops.copy_folder,
        |library| &library.stops.order,
        |library| &library.stops.filter,
        |library| &library.stops.rows[0].show,
        |library| &library.stops.rows[0].convert,
        |library| &library.stops.rows[0].stems,
        |library| &library.stops.rows[0].delete,
        |library| &library.stops.rows[1].show,
        |library| &library.stops.rows[1].convert,
        |library| &library.stops.rows[1].stems,
        |library| &library.stops.rows[1].delete,
    ];
    for (step, pick) in order.into_iter().enumerate() {
        press(&mut cx, "tab");
        assert!(focused(&library, &mut cx, pick), "Tab stop {step}");
    }
    // Enter on Refresh reads the folder again.
    focus(&library, &mut cx, |library| &library.stops.refresh);
    press(&mut cx, "enter");
    assert_eq!(ports.lister.lists().len(), 2);
}

#[test]
fn refresh_reads_the_folder_again() {
    let (media, ports) = all(two());
    let Opened { mut cx, view } = open(media, None);
    open_library(&view, &mut cx);
    click(&mut cx, "library-refresh");
    assert_eq!(ports.lister.lists().len(), 2);
}

#[test]
fn reads_asked_for_while_one_runs_become_one_read_after_it() {
    let (media, ports) = all(two());
    let Opened { mut cx, view } = open(media, None);
    open_library(&view, &mut cx);
    assert_eq!(ports.lister.lists().len(), 1);
    let library = library(&view, &mut cx);
    // Three in one turn of the UI thread: the dock closed and opened
    // again while the first still reads.
    library.update(&mut cx, |library, cx| {
        for _ in 0..3 {
            library.reload(cx);
        }
    });
    frames(&mut cx, 2);
    assert_eq!(
        ports.lister.lists().len(),
        3,
        "the first, then one for the others"
    );
    library.read_with(&cx, |library, _| {
        assert_eq!(library.model.listing, Listing::Read);
        assert_eq!(library.model.rows.len(), 2);
    });
}

#[test]
fn the_page_drawn_again_does_not_draw_the_library_again() {
    let (media, _ports) = all(two());
    let Opened { mut cx, view } = open(media, None);
    open_library(&view, &mut cx);
    let library = library(&view, &mut cx);
    let draws = |cx: &VisualTestContext| library.read_with(cx, |library, _| library.draws);
    let before = draws(&cx);
    assert!(before > 0);
    // As the meters do, up to 30 times a second.
    for _ in 0..5 {
        view.update(&mut cx, |_, cx| cx.notify());
        frames(&mut cx, 1);
    }
    assert_eq!(draws(&cx), before, "drawn from its cache");
    assert!(cx.debug_bounds("library-row-1").is_some(), "still shown");
    library.update(&mut cx, |_, cx| cx.notify());
    frames(&mut cx, 1);
    assert_eq!(draws(&cx), before + 1, "drawn again once it changed");
}

#[test]
fn cancel_stops_the_conversion_and_says_so() {
    let (media, ports) = all(two());
    let Opened { mut cx, view } = open(media, None);
    open_library(&view, &mut cx);
    let library = library(&view, &mut cx);
    // The press and the cancel in one turn of the UI thread, before the
    // background executor runs the copy.
    library.update(&mut cx, |library, cx| {
        library.convert(file("Clip.mp4"), cx);
        assert!(library.model.is_converting(&file("Clip.mp4")));
        library.cancel_step(cx);
    });
    frames(&mut cx, 2);
    assert_eq!(ports.remux.calls().len(), 1);
    assert_eq!(
        message(&library, &mut cx).as_deref(),
        Some("The conversion was cancelled; nothing was left behind.")
    );
    assert!(library.read_with(&cx, |library, _| library.model.busy.is_none()));
}

#[test]
fn cancel_is_offered_while_a_conversion_runs() {
    let (media, _ports) = all(two());
    let Opened { mut cx, view } = open(media, None);
    open_library(&view, &mut cx);
    let library = library(&view, &mut cx);
    // Marked as converting without a copy behind it, to draw the row.
    library.update(&mut cx, |library, cx| {
        assert!(library.model.begin_convert(&file("Clip.mp4")));
        cx.notify();
    });
    frames(&mut cx, 2);
    assert!(cx.debug_bounds("library-cancel-0").is_some());
    assert!(cx.debug_bounds("library-convert-0").is_none());
    assert!(cx.debug_bounds("library-progress-0").is_some(), "said so");
}

#[test]
fn export_stems_writes_through_the_port_and_reads_the_folder_again() {
    let (media, ports) = all(two());
    let Opened { mut cx, view } = open(media, None);
    open_library(&view, &mut cx);
    // Offered on both finished recordings with sound.
    assert!(cx.debug_bounds("library-stems-0").is_some());
    assert!(cx.debug_bounds("library-stems-1").is_some());
    click(&mut cx, "library-stems-1");
    assert_eq!(ports.stems.calls(), vec![file("Older.mkv")]);
    assert_eq!(*ports.stems.steps.lock().unwrap(), [50, 100]);
    let library = library(&view, &mut cx);
    assert_eq!(
        message(&library, &mut cx).as_deref(),
        Some(
            "Exported 2 stems to Older stems. Skipped Old: Open Record cannot decode FLAC \
             tracks yet."
        )
    );
    assert_eq!(ports.lister.lists().len(), 2, "read again after the export");
    library.read_with(&cx, |library, _| {
        assert!(library.model.busy.is_none());
        assert_eq!(library.model.progress, None);
        assert!(library.stem_percent.is_none());
    });
}

#[test]
fn a_recording_without_sound_offers_no_stems() {
    let mut silent = entry("Silent.mp4", LibraryState::Complete, Container::FMp4);
    silent.audio_tracks = 0;
    let (media, _ports) = all(FakeLister::with(vec![silent]));
    let Opened { mut cx, view } = open(media, None);
    open_library(&view, &mut cx);
    assert!(cx.debug_bounds("library-row-0").is_some());
    assert!(cx.debug_bounds("library-stems-0").is_none());
}

#[test]
fn cancel_stops_the_stem_export_and_says_so() {
    let (media, ports) = all(two());
    let Opened { mut cx, view } = open(media, None);
    open_library(&view, &mut cx);
    let library = library(&view, &mut cx);
    library.update(&mut cx, |library, cx| {
        library.export_stems(file("Clip.mp4"), cx);
        assert!(library.model.is_exporting_stems(&file("Clip.mp4")));
        library.cancel_step(cx);
    });
    frames(&mut cx, 2);
    assert_eq!(ports.stems.calls(), vec![file("Clip.mp4")]);
    assert_eq!(
        message(&library, &mut cx).as_deref(),
        Some("The export was cancelled; nothing was left behind.")
    );
    assert!(library.read_with(&cx, |library, _| library.model.busy.is_none()));
}

#[test]
fn the_progress_and_cancel_show_while_stems_are_exported() {
    use std::sync::atomic::{AtomicU8, Ordering};

    let (media, _ports) = all(two());
    let Opened { mut cx, view } = open(media, None);
    open_library(&view, &mut cx);
    let library = library(&view, &mut cx);
    // Marked as exporting without an export behind it, with the
    // progress the export would write.
    let percent = Arc::new(AtomicU8::new(0));
    library.update(&mut cx, |library, cx| {
        assert!(library.model.begin_stems(&file("Clip.mp4")));
        library.watch_stems(Arc::clone(&percent), cx);
        cx.notify();
    });
    frames(&mut cx, 2);
    assert!(cx.debug_bounds("library-stems-cancel-0").is_some());
    assert!(cx.debug_bounds("library-stems-0").is_none());
    assert!(cx.debug_bounds("library-progress-0").is_some());
    // Nothing else starts meanwhile.
    assert!(library.read_with(&cx, |library, _| {
        library.model.convert() != Allowed::Yes && library.model.stems() != Allowed::Yes
    }));

    percent.store(42, Ordering::Relaxed);
    cx.executor().advance_clock(super::PROGRESS_POLL);
    frames(&mut cx, 2);
    assert_eq!(
        library.read_with(&cx, |library, _| library.model.progress),
        Some(42),
        "read on the next poll"
    );
    // Once the export ends, the polling stops with it.
    library.update(&mut cx, |library, cx| {
        library.stem_percent = None;
        library.model.finish(super::model::Outcome::StemsCancelled);
        cx.notify();
    });
    percent.store(80, Ordering::Relaxed);
    cx.executor().advance_clock(super::PROGRESS_POLL);
    frames(&mut cx, 2);
    assert_eq!(
        library.read_with(&cx, |library, _| library.model.progress),
        None
    );
    assert!(cx.debug_bounds("library-progress-0").is_none());
}

#[test]
fn only_a_matroska_recording_a_classic_mp4_can_hold_is_converted_from_its_row() {
    let matroska = entry("Clip.mkv", LibraryState::Complete, Container::Mkv);
    let mut vp9 = entry("Vp9.webm", LibraryState::Complete, Container::WebM);
    vp9.codecs = vec!["vp09".to_owned(), "Opus".to_owned()];
    vp9.modified = None;
    let (media, ports) = all(FakeLister::with(vec![matroska, vp9]));
    let Opened { mut cx, view } = open(media, None);
    open_library(&view, &mut cx);
    assert!(cx.debug_bounds("library-row-1").is_some());
    assert!(cx.debug_bounds("library-convert-1").is_none(), "VP9");
    click(&mut cx, "library-convert-0");
    assert_eq!(
        ports.remux.calls(),
        vec![(file("Clip.mkv"), Container::Mp4)]
    );
}

#[test]
fn the_end_of_a_stem_export_is_kept_in_the_notification_centre() {
    let (media, _ports) = all(two());
    let Opened { mut cx, view } = open(media, None);
    let centre = cx.update(|_, cx| cx.new(|cx| Notifications::new(None, cx)));
    open_library(&view, &mut cx);
    click(&mut cx, "library-stems-1");
    let told: Vec<_> = centre.read_with(&cx, |centre, _| {
        centre
            .centre()
            .all()
            .map(|posted| {
                let told = &posted.notification;
                (told.tone, told.title.to_string())
            })
            .collect()
    });
    assert_eq!(
        told,
        [(
            NotificationTone::Warning,
            "Exported 2 stems to Older stems. Skipped Old: Open Record cannot decode FLAC \
             tracks yet."
                .to_owned()
        )]
    );
    // A failure is told with its reason, a cancelled export is not.
    let failed = super::stems_said(
        &file("Clip.mp4"),
        &Err(StemFailure::Stems(StemError::Full)),
        Language::French,
    );
    let failed = failed.1.expect("a notification");
    assert_eq!(failed.tone, NotificationTone::Failure);
    assert_eq!(
        failed.details.as_deref(),
        Some(StemError::Full.to_string().as_str())
    );
    let cancelled = super::stems_said(
        &file("Clip.mp4"),
        &Err(StemFailure::Stems(StemError::Cancelled)),
        Language::English,
    );
    assert_eq!(cancelled.1, None);
}

#[test]
fn a_folder_that_is_not_there_is_said_unless_no_recording_made_it_yet() {
    let read = |source, failed: &LibraryError| super::not_listed(folder(), source, failed);
    // Before the first recording: an empty library, not a failure.
    assert_eq!(
        read(FolderSource::Default, &LibraryError::Missing),
        ReadAnswer::Listed(Library {
            folder: folder(),
            ..Library::default()
        })
    );
    // A folder the user chose was there: it is said, in both languages.
    let ReadAnswer::Problem(said) = read(FolderSource::Chosen, &LibraryError::Missing) else {
        panic!("a problem");
    };
    let french = Reason::from(said.clone()).said_in(Language::French);
    assert!(
        french.starts_with("Le dossier des enregistrements n’est plus là"),
        "{french}"
    );
    for failed in [LibraryError::Unreachable, LibraryError::Denied] {
        let ReadAnswer::Problem(said) = read(FolderSource::Default, &failed) else {
            panic!("a problem");
        };
        assert_ne!(Reason::from(said.clone()).said_in(Language::French), said);
    }
}

#[test]
fn open_folder_says_when_the_folder_is_not_there() {
    let (media, ports) = all(two());
    let Opened { mut cx, view } = open(media, None);
    open_library(&view, &mut cx);
    ports
        .opener
        .gone
        .lock()
        .expect("the files gone")
        .push(folder());
    click(&mut cx, "library-open-folder");
    assert_eq!(ports.opener.folders(), Vec::<PathBuf>::new());
    let library = library(&view, &mut cx);
    let said = message(&library, &mut cx).expect("a sentence");
    assert!(
        said.starts_with("The recordings folder is not there."),
        "{said}"
    );
}

#[test]
fn the_subfolders_left_out_are_counted_above_the_list() {
    let (media, ports) = all(two());
    let Opened { mut cx, view } = open(media, None);
    open_library(&view, &mut cx);
    assert!(cx.debug_bounds("library-unread").is_none());
    ports.lister.unreadable.store(2, Ordering::SeqCst);
    click(&mut cx, "library-refresh");
    assert!(cx.debug_bounds("library-unread").is_some());
    let library = library(&view, &mut cx);
    let said = library.read_with(&cx, |library, _| library.model.unread(Language::French));
    assert!(said.is_some_and(|said| said.starts_with("2 sous-dossiers")));
}

#[test]
fn the_focus_stays_on_its_file_when_a_newer_one_comes_above() {
    let (media, ports) = all(two());
    let Opened { mut cx, view } = open(media, None);
    open_library(&view, &mut cx);
    let library = library(&view, &mut cx);
    focus(&library, &mut cx, |library| &library.stops.rows[1].delete);
    let mut newer = entry("Newest.mp4", LibraryState::Complete, Container::FMp4);
    newer.modified = Some(std::time::SystemTime::now());
    ports
        .lister
        .entries
        .lock()
        .expect("the entries")
        .insert(0, newer);
    library.update(&mut cx, LibraryView::reload);
    frames(&mut cx, 2);
    assert!(
        focused(&library, &mut cx, |library| &library.stops.rows[2].delete),
        "still on Older.mkv"
    );
    press(&mut cx, "enter");
    let asked = library.read_with(&cx, |library, _| library.model.rows[2].name.to_string());
    assert_eq!(asked, "Older.mkv");
}

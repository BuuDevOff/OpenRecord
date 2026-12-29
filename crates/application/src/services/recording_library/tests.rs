//! The order, the filter and the move to the recycle bin, through the
//! in-memory recycle bin: no file is touched.

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use super::*;
use crate::ports::recovery::UnrecoverableReason;
use crate::ports::startup_recovery::OutputsInProgress;
use crate::stand_ins::InMemoryRecycleBin;

fn entry(name: &str, state: LibraryState) -> LibraryEntry {
    LibraryEntry {
        path: PathBuf::from("videos").join(name),
        name: name.to_owned(),
        container: None,
        bytes: None,
        modified: None,
        duration: None,
        video_tracks: 0,
        audio_tracks: 0,
        codecs: Vec::new(),
        state,
        copy_of: None,
        made_here: true,
        brought: None,
        pixels: None,
    }
}

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
}

fn names(entries: &[&LibraryEntry]) -> Vec<String> {
    entries.iter().map(|entry| entry.name.clone()).collect()
}

/// Five files with what each order looks at, some of it unknown.
fn folder() -> Vec<LibraryEntry> {
    let mut old = entry("b old.mp4", LibraryState::Complete);
    old.modified = Some(at(100));
    old.bytes = Some(5_000);
    old.duration = Some(Duration::from_secs(60));
    let mut new = entry("A new.mkv", LibraryState::Interrupted);
    new.modified = Some(at(300));
    new.bytes = Some(9_000);
    new.duration = Some(Duration::from_secs(10));
    let mut copy = entry("b old.recovered.mp4", LibraryState::RepairedCopy);
    copy.modified = Some(at(200));
    copy.bytes = Some(1_000);
    let live = entry("c live.mp4", LibraryState::Recording);
    let mut bad = entry(
        "a bad.mp4",
        LibraryState::Unreadable(UnrecoverableReason::HeaderIncomplete),
    );
    bad.modified = Some(at(300));
    bad.bytes = Some(10);
    vec![old, new, copy, live, bad]
}

#[test]
fn each_order_puts_the_unknown_last_and_breaks_ties_by_name() {
    let entries = folder();
    let order = |order| names(&arrange(&entries, order, LibraryFilter::All));
    assert_eq!(
        order(LibraryOrder::Newest),
        [
            "a bad.mp4",
            "A new.mkv",
            "b old.recovered.mp4",
            "b old.mp4",
            "c live.mp4"
        ],
        "two files of the same time go by name, case ignored"
    );
    assert_eq!(
        order(LibraryOrder::Oldest),
        [
            "b old.mp4",
            "b old.recovered.mp4",
            "a bad.mp4",
            "A new.mkv",
            "c live.mp4"
        ]
    );
    assert_eq!(
        order(LibraryOrder::Name),
        [
            "a bad.mp4",
            "A new.mkv",
            "b old.mp4",
            "b old.recovered.mp4",
            "c live.mp4"
        ]
    );
    assert_eq!(
        order(LibraryOrder::Largest),
        [
            "A new.mkv",
            "b old.mp4",
            "b old.recovered.mp4",
            "a bad.mp4",
            "c live.mp4"
        ]
    );
    assert_eq!(
        order(LibraryOrder::Longest),
        [
            "b old.mp4",
            "A new.mkv",
            "a bad.mp4",
            "b old.recovered.mp4",
            "c live.mp4"
        ]
    );
}

#[test]
fn names_differing_only_in_case_keep_one_order() {
    let entries = vec![
        entry("clip.mp4", LibraryState::Complete),
        entry("Clip.mp4", LibraryState::Complete),
    ];
    let first = names(&arrange(&entries, LibraryOrder::Name, LibraryFilter::All));
    let reversed: Vec<_> = entries.iter().rev().cloned().collect();
    let second = names(&arrange(&reversed, LibraryOrder::Name, LibraryFilter::All));
    assert_eq!(first, ["Clip.mp4", "clip.mp4"]);
    assert_eq!(first, second, "the order does not depend on the input's");
}

#[test]
fn each_filter_shows_its_states_only() {
    let entries = folder();
    let shown = |filter| names(&arrange(&entries, LibraryOrder::Name, filter));
    assert_eq!(shown(LibraryFilter::All).len(), 5);
    assert_eq!(shown(LibraryFilter::Finished), ["b old.mp4"]);
    assert_eq!(
        shown(LibraryFilter::RepairedCopies),
        ["b old.recovered.mp4"]
    );
    assert_eq!(
        shown(LibraryFilter::NeedsAttention),
        ["a bad.mp4", "A new.mkv"]
    );
    assert_eq!(shown(LibraryFilter::InProgress), ["c live.mp4"]);
    assert!(LibraryFilter::NeedsAttention.admits(LibraryState::NewerVersion));
}

#[test]
fn the_controls_cycle_through_every_order_and_filter() {
    let mut order = LibraryOrder::default();
    let mut seen = Vec::new();
    for _ in 0..LibraryOrder::ALL.len() {
        seen.push(order);
        order = order.next();
    }
    assert_eq!(seen, LibraryOrder::ALL);
    assert_eq!(order, LibraryOrder::Newest);

    let mut filter = LibraryFilter::default();
    let mut seen = Vec::new();
    for _ in 0..LibraryFilter::ALL.len() {
        seen.push(filter);
        filter = filter.next();
    }
    assert_eq!(seen, LibraryFilter::ALL);
    assert_eq!(filter, LibraryFilter::All);
}

/// The files being written, as the test sets them.
struct Writing(Vec<PathBuf>);

impl ActiveOutputs for Writing {
    fn in_progress(&self) -> OutputsInProgress {
        OutputsInProgress {
            generation: 1,
            files: self.0.clone(),
        }
    }
}

fn trash(bin: &Arc<InMemoryRecycleBin>, writing: Vec<PathBuf>) -> RecordingTrash {
    RecordingTrash::new(Arc::clone(bin) as _, Arc::new(Writing(writing)))
        .with_companions(&["orjournal", "ordismissed"])
}

#[test]
fn a_recording_goes_to_the_bin_with_its_journal_and_marker_in_one_operation() {
    let bin = Arc::new(InMemoryRecycleBin::new());
    let clip = PathBuf::from("videos").join("clip.mp4");
    trash(&bin, Vec::new()).recycle(&clip).unwrap();
    assert_eq!(
        bin.recycled(),
        [vec![
            clip.clone(),
            PathBuf::from("videos").join("clip.mp4.orjournal"),
            PathBuf::from("videos").join("clip.mp4.ordismissed"),
        ]]
    );
    let alone = RecordingTrash::new(Arc::clone(&bin) as _, Arc::new(Writing(Vec::new())));
    assert_eq!(alone.files_of(&clip), [clip]);
}

#[test]
fn a_recording_being_written_never_reaches_the_bin() {
    let bin = Arc::new(InMemoryRecycleBin::new());
    let clip = PathBuf::from("videos").join("clip.mp4");
    let failure = trash(&bin, vec![clip.clone()]).recycle(&clip).unwrap_err();
    assert_eq!(failure, TrashFailure::StillRecording);
    assert_eq!(
        failure.to_string(),
        "This recording is still being written."
    );
    assert_eq!(bin.recycled(), Vec::<Vec<PathBuf>>::new());
}

#[test]
fn the_bin_refusal_is_passed_on_and_names_the_system_or_no_file() {
    let bin = Arc::new(InMemoryRecycleBin::new());
    bin.set(Err(RecycleError::Refused));
    let clip = PathBuf::from("videos").join("secret name.mp4");
    let failure = trash(&bin, Vec::new()).recycle(&clip).unwrap_err();
    assert_eq!(failure, TrashFailure::Bin(RecycleError::Refused));
    assert!(!failure.to_string().contains("secret"), "{failure}");

    let none = Arc::new(InMemoryRecycleBin::unsupported("macOS"));
    let refused = trash(&none, Vec::new());
    assert_eq!(refused.unsupported_on(), Some("macOS"));
    assert_eq!(
        refused.recycle(&clip).unwrap_err().to_string(),
        "Moving files to the trash is not available on macOS yet."
    );
}

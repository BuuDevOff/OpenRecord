//! One track to start with, and the tracks of a stored routing kept
//! (ADR-0471).
//!
//! `fixtures/tracks/six-tracks-v15.json` is an `audio-routing.json` of
//! the day before ADR-0471, written by the code of that day (commit
//! `d192d425`, format version 15) through `JsonAudioRoutingRepository`:
//! the six-track document every profile started with, plus a microphone
//! sent to Track 2 and a second playback device, "Game", sent to Track 3.
//! It is never edited.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use openrecord_application::ports::audio_routing::AudioRoutingRepository;
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_domain::audio_routing::{
    default_document, AudioRoutingState, DeviceRef, InputKind, NodeRef, RoutingDocument, TapPoint,
};
use openrecord_storage::{JsonAudioPresetCodec, JsonAudioRoutingRepository, AUDIO_ROUTING_FILE};

const SIX_TRACKS: &[u8] = include_bytes!("fixtures/tracks/six-tracks-v15.json");

static NEXT: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "openrecord-tracks-kept-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn names(dir: &TempDir) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(&dir.0)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn game() -> InputKind {
    InputKind::Loopback(DeviceRef {
        endpoint_id: "game".into(),
        name_hint: Some("Game".into()),
        stable_id: None,
    })
}

/// What the file holds, built again by today's code the way it was built
/// the day it was written.
fn six_tracks() -> RoutingDocument {
    let mut document = default_document();
    let mut added = Vec::new();
    for (name, kind) in [("Microphone", InputKind::DefaultCapture), ("Game", game())] {
        let add = document.add_input_command(name, kind);
        add.apply(&mut document).unwrap();
        added.push(document.inputs.last().unwrap().id);
    }
    for (input, track) in added.into_iter().zip([1, 2]) {
        let connect = document.connect_command(
            NodeRef::Input(input),
            NodeRef::Track(document.tracks[track].id),
            TapPoint::PostFader,
        );
        connect.apply(&mut document).unwrap();
    }
    document
}

/// The tracks each input reaches, by name.
fn reached(document: &RoutingDocument) -> Vec<(String, Vec<String>)> {
    let matrix = document.matrix();
    document
        .inputs
        .iter()
        .map(|input| {
            let tracks = document
                .tracks
                .iter()
                .filter(|track| {
                    matrix
                        .cell(input.id, track.id)
                        .is_some_and(openrecord_domain::audio_routing::MatrixCell::reaches)
                })
                .map(|track| track.name.clone())
                .collect();
            (input.name.clone(), tracks)
        })
        .collect()
}

#[test]
fn a_routing_stored_with_six_tracks_keeps_every_track_and_is_not_rewritten() {
    let dir = TempDir::new();
    let path = dir.0.join(AUDIO_ROUTING_FILE);
    fs::write(&path, SIX_TRACKS).unwrap();

    let opened = JsonAudioRoutingRepository::open(&path).unwrap();
    assert_eq!(opened.set_aside, None);
    let repository = Arc::new(opened.repository);
    let state = repository.load().unwrap();

    // Exactly the routing that was stored: nothing moved onto one track.
    assert_eq!(state.document, six_tracks());
    let names_of_tracks: Vec<&str> = state
        .document
        .tracks
        .iter()
        .map(|t| t.name.as_str())
        .collect();
    assert_eq!(
        names_of_tracks,
        ["Track 1", "Track 2", "Track 3", "Track 4", "Track 5", "Track 6"]
    );
    assert_eq!(state.document.routes.recording.len(), 6);
    let on = |tracks: &[&str]| tracks.iter().map(|t| (*t).to_owned()).collect::<Vec<_>>();
    assert_eq!(
        reached(&state.document),
        [
            ("Desktop Audio".to_owned(), on(&["Track 1"])),
            ("Microphone".to_owned(), on(&["Track 2"])),
            ("Game".to_owned(), on(&["Track 3"])),
        ]
    );

    // The service opens it as it is, and neither opening rewrites the
    // file.
    let routing = AudioRoutingService::open(
        Arc::clone(&repository) as Arc<dyn AudioRoutingRepository>,
        Arc::new(JsonAudioPresetCodec),
    )
    .unwrap();
    assert_eq!(routing.draft(), state.document);
    assert_eq!(
        fs::read(&path).unwrap(),
        SIX_TRACKS,
        "opening writes nothing"
    );
    assert_eq!(names(&dir), [AUDIO_ROUTING_FILE]);

    // A source added later joins Master, as before, and the six tracks
    // stay.
    let add = routing.add_input(
        "Music",
        InputKind::Loopback(DeviceRef {
            endpoint_id: "music".into(),
            name_hint: Some("Music".into()),
            stable_id: None,
        }),
    );
    add.unwrap();
    let after = routing.draft();
    assert_eq!(after.tracks, state.document.tracks);
    assert_eq!(after.routes, state.document.routes);
    assert_eq!(
        reached(&after).last().unwrap(),
        &("Music".to_owned(), on(&["Track 1"]))
    );
    drop(routing);
    drop(repository);
    let again = JsonAudioRoutingRepository::open(&path).unwrap().repository;
    assert_eq!(again.load().unwrap().document.tracks.len(), 6);
}

#[test]
fn a_profile_without_a_stored_routing_starts_with_one_track_that_takes_every_source() {
    let dir = TempDir::new();
    let path = dir.0.join(AUDIO_ROUTING_FILE);
    let repository = Arc::new(JsonAudioRoutingRepository::open(&path).unwrap().repository);
    assert_eq!(repository.load().unwrap(), AudioRoutingState::first_run());
    let routing = AudioRoutingService::open(
        Arc::clone(&repository) as Arc<dyn AudioRoutingRepository>,
        Arc::new(JsonAudioPresetCodec),
    )
    .unwrap();
    assert_eq!(routing.draft().tracks.len(), 1);
    assert!(names(&dir).is_empty(), "nothing is written before a change");

    // A microphone and a second playback device (a headset, a game):
    // each new source lands on the one track.
    routing
        .add_input("Microphone", InputKind::DefaultCapture)
        .unwrap();
    routing.add_input("Game", game()).unwrap();
    let document = routing.draft();
    assert_eq!(document.tracks.len(), 1);
    assert_eq!(document.routes.recording.len(), 1);
    let on_the_track = vec!["Track 1".to_owned()];
    assert_eq!(
        reached(&document),
        [
            ("Desktop Audio".to_owned(), on_the_track.clone()),
            ("Microphone".to_owned(), on_the_track.clone()),
            ("Game".to_owned(), on_the_track),
        ]
    );

    // Stored as one track, and one track again at the next start.
    drop(routing);
    drop(repository);
    let again = JsonAudioRoutingRepository::open(&path).unwrap().repository;
    assert_eq!(again.load().unwrap().document, document);
}

#[test]
fn a_track_added_by_hand_stays_after_a_restart() {
    let dir = TempDir::new();
    let path = dir.0.join(AUDIO_ROUTING_FILE);
    let repository = Arc::new(JsonAudioRoutingRepository::open(&path).unwrap().repository);
    let routing = AudioRoutingService::open(
        Arc::clone(&repository) as Arc<dyn AudioRoutingRepository>,
        Arc::new(JsonAudioPresetCodec),
    )
    .unwrap();
    routing
        .edit_with(|draft| Some(draft.add_track_command("Voice")))
        .unwrap();
    drop(routing);
    drop(repository);
    let again = JsonAudioRoutingRepository::open(&path).unwrap().repository;
    let document = again.load().unwrap().document;
    let tracks: Vec<&str> = document.tracks.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(tracks, ["Track 1", "Voice"]);
    // Not recorded until it is wired to the recording.
    assert_eq!(document.routes.recording.len(), 1);
}

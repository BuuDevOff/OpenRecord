//! One track by default, and a second one wired by hand (ADR-0471),
//! through the app's own launcher: the routing is the one a profile
//! without a stored routing opens, its sources are added as the app adds
//! them, and the second track is added and wired with the commands the
//! patchbay sends. The files are read back: how many audio tracks they
//! hold, and which tone is on which.
//!
//! The tones are synthetic, fed to fake devices; no real device is
//! opened.

use openrecord_domain::audio_routing::node_editor::{edit, wire_command, Sink};

use super::*;

type Routing = openrecord_application::services::audio_routing::AudioRoutingService;

/// The routing of a profile whose folder holds no routing file, with the
/// second render endpoint added as a source, the way the app adds one.
fn first_run_routing(dir: &Path) -> Arc<Routing> {
    let path = dir.join(AUDIO_ROUTING_FILE);
    assert!(!path.exists(), "nothing is stored yet");
    let routing = crate::open_audio_routing(&path, &mut openrecord_ui::UiServices::in_memory())
        .expect("a profile without a routing opens");
    let game = InputKind::Loopback(DeviceRef {
        endpoint_id: SECOND.0.into(),
        name_hint: None,
        stable_id: None,
    });
    routing
        .add_input("Game", game)
        .expect("the source is added");
    routing
}

/// Record three seconds of `routing` and read the file back.
fn recorded(routing: Arc<Routing>, scratch: &Scratch) -> fmp4::Movie {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let backend = devices();
    let feeder = Feeder::start(backend.clone(), Arc::clone(&clock));
    let audio = Arc::new(
        AppAudio::start(
            engine_parts(&backend, &clock),
            Some(routing),
            AudioEncoders::platform(),
        )
        .with_hold_blocks(30_000),
    );
    let recorder = recorder(
        AvLauncher::new(PatternVideo, Some(Arc::clone(&audio)), Arc::clone(&clock)),
        &scratch.0,
    );
    wait_for_streams(&backend, 2);
    std::thread::sleep(Duration::from_millis(200));
    let (file, note) = record(&recorder, RECORD_FOR);
    assert_eq!(note, None, "a recording with sound has nothing to say");
    assert_eq!(
        crate::stop_media_on_exit(&recorder, &audio, Duration::from_secs(10)),
        (false, true)
    );
    drop(feeder);
    assert!(file.complete, "{file:?}");
    let data = std::fs::read(&file.path).unwrap();
    let movie = fmp4::read(&data).expect("a readable file");
    println!("{}", fmp4::describe(&movie));
    movie
}

/// The level of the three tones on each audio track of `movie`, printed
/// and returned as (speakers, game, microphone).
fn tones(movie: &fmp4::Movie) -> Vec<(f64, f64, f64)> {
    let mut levels = Vec::new();
    for (index, track) in movie.tracks[1..].iter().enumerate() {
        assert_eq!(&track.handler, b"soun");
        let seconds = track.samples.len() * 1024 / usize::try_from(RATE).unwrap();
        assert!(seconds >= 1, "over a second of sound");
        let samples = decode(track, usize::try_from(RATE).unwrap());
        let at = |freq| goertzel_amplitude(&samples, freq, RATE);
        let found = (at(SPEAKERS.1), at(SECOND.1), at(MICROPHONE.1));
        println!(
            "audio track {} of {} \"{}\": {} Hz at {:.3}, {} Hz at {:.3}, {} Hz at {:.4}",
            index + 1,
            movie.tracks.len() - 1,
            track.name,
            SPEAKERS.1,
            found.0,
            SECOND.1,
            found.1,
            MICROPHONE.1,
            found.2,
        );
        levels.push(found);
    }
    levels
}

#[test]
fn a_new_profile_records_every_source_on_its_one_track() {
    if !mf_available() {
        return;
    }
    let scratch = Scratch::new("one-track");
    let routing = first_run_routing(&scratch.0);
    let document = routing.document();
    assert_eq!(document.tracks.len(), 1);
    assert_eq!(document.routes.recording.len(), 1);
    let movie = recorded(routing, &scratch);
    assert_eq!(movie.tracks.len(), 2, "the picture and one audio track");
    let [(speakers, game, microphone)] = tones(&movie)[..] else {
        panic!("one audio track");
    };
    // Both sources are on it, each at its own level.
    assert!(speakers > TONE_LEVEL * 0.8, "Desktop Audio: {speakers}");
    assert!(game > TONE_LEVEL * 0.8, "the second source: {game}");
    assert!(microphone < 0.01, "no microphone was added");
}

#[test]
fn a_track_wired_to_the_recording_by_hand_is_a_track_of_its_own_in_the_file() {
    if !mf_available() {
        return;
    }
    let scratch = Scratch::new("second-track");
    let routing = first_run_routing(&scratch.0);
    // What the patchbay sends: a track is added, the game goes to it in
    // place of Master, and the track is wired to Recording.
    routing
        .edit_with(|draft| Some(draft.add_track_command("Track 2")))
        .expect("a track is added");
    let draft = routing.draft();
    let game = NodeRef::Input(draft.inputs.last().unwrap().id);
    let second = NodeRef::Track(draft.tracks[1].id);
    assert_eq!(draft.routes.recording.len(), 1, "added, not yet recorded");
    let to_master: Vec<_> = draft
        .connections
        .iter()
        .filter(|link| link.from == game)
        .map(|link| link.id)
        .collect();
    assert_eq!(to_master.len(), 1, "a new source goes to Master");
    routing
        .edit_with(|draft| edit::delete_command(draft, &[], &to_master))
        .expect("the link to Master goes");
    routing
        .edit_with(|draft| edit::connect_command(draft, game, second).ok())
        .expect("the game goes to Track 2");
    routing
        .edit_with(|draft| wire_command(draft, second, Sink::Recording).ok())
        .expect("Track 2 is wired to Recording");
    assert_eq!(routing.document().routes.recording.len(), 2);

    let movie = recorded(routing, &scratch);
    assert_eq!(movie.tracks.len(), 3, "the picture and two audio tracks");
    let names: Vec<&str> = movie.tracks[1..].iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["Track 1", "Track 2"], "in the routing's order");
    let levels = tones(&movie);
    let (speakers, game, _) = levels[0];
    assert!(
        speakers > TONE_LEVEL * 0.8 && game < 0.01,
        "Track 1: {levels:?}"
    );
    let (speakers, game, _) = levels[1];
    assert!(
        game > TONE_LEVEL * 0.8 && speakers < 0.01,
        "Track 2: {levels:?}"
    );
}

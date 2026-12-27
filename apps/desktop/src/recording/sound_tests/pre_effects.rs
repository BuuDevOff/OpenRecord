//! Tracks and the streamed mix that read a strip before its effects
//! (ADR-0352), through the app's own launcher and engine: the routing is
//! edited while the engine runs, with the commands of the patchbay, and
//! the file holds what each link reads.
//!
//! Both sources of the saved routing carry a compressor that takes their
//! tone down to near nothing. Desktop Audio reaches the Master bus, which
//! Go Live streams and Track 1 records, through a link before its effects;
//! the second source reaches Track 2 after them and Track 3 before them.

use openrecord_application::ports::audio_engine::TapId;
use openrecord_domain::audio_routing::node_editor::{duplicate_links_command, links_tap_command};
use openrecord_domain::audio_routing::RoutingCommand;
use openrecord_domain::audio_routing::{CompressorSettings, Connection, Effect, EffectSlot};

use super::*;

#[test]
fn tracks_and_the_streamed_mix_read_a_strip_before_its_effects() {
    if !mf_available() {
        return;
    }
    let scratch = Scratch::new("pre-effects");
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let backend = devices();
    let feeder = Feeder::start(backend.clone(), Arc::clone(&clock));
    let routing = saved_routing(&scratch.0);
    let audio = Arc::new(
        AppAudio::start(
            engine_parts(&backend, &clock),
            Some(Arc::clone(&routing)),
            AudioEncoders::platform(),
        )
        .with_hold_blocks(30_000),
    );
    let recorder = recorder(
        AvLauncher::new(PatternVideo, Some(Arc::clone(&audio)), Arc::clone(&clock)),
        &scratch.0,
    );
    wait_for_streams(&backend, 2);

    let document = routing.document();
    let [desktop, second] = [0, 1].map(|at: usize| NodeRef::Input(document.inputs[at].id));
    let squash = Effect::Compressor(CompressorSettings {
        threshold_db: -50.0,
        ratio: 20.0,
        ..CompressorSettings::default()
    });
    for source in [desktop, second] {
        routing
            .add_effect(source, None, EffectSlot::new(squash.clone()))
            .expect("the compressor");
    }
    let link_from = |from: NodeRef| {
        let draft = routing.draft();
        let link = draft.connections.iter().find(|c| c.from == from);
        link.expect("the source feeds something").clone()
    };
    let desktop_link = link_from(desktop).id;
    routing
        .edit_with(|draft| {
            links_tap_command(draft, &[desktop_link], TapPoint::PreEffects).expect("a free point")
        })
        .expect("the link moves");
    // The second source's link duplicated: the copy reads before the
    // effects, and is led to Track 3.
    let second_link = link_from(second).id;
    routing
        .edit_with(|draft| duplicate_links_command(draft, &[second_link]).expect("a free point"))
        .expect("the copy");
    let copy = routing
        .draft()
        .connections
        .last()
        .expect("the copy")
        .clone();
    assert_eq!(copy.tap, TapPoint::PreEffects);
    let third = NodeRef::Track(document.tracks[2].id);
    routing
        .edit(&RoutingCommand::UpdateConnection(Box::new(Connection {
            to: third,
            ..copy
        })))
        .expect("the copy feeds Track 3");
    // What Go Live streams is the Master bus of this same engine.
    let program = audio
        .program_audio(AUDIO_WAIT)
        .expect("the program's sound");
    let master = document.master().expect("a master").id;
    assert_eq!(program.audio.plan.tracks[0].tap, TapId::Bus(master));
    drop(program);
    std::thread::sleep(Duration::from_millis(500));

    let (file, note) = record(&recorder, Duration::from_secs(2));
    assert_eq!(note, None);
    crate::stop_media_on_exit(&recorder, &audio, Duration::from_secs(10));
    drop(feeder);
    assert!(file.complete, "{file:?}");
    let movie = fmp4::read(&std::fs::read(&file.path).unwrap()).expect("a readable file");
    let level = |track: usize, freq: f64| {
        let samples = decode(&movie.tracks[track], RATE as usize);
        goertzel_amplitude(&samples, freq, RATE)
    };
    let levels = [level(1, SPEAKERS.1), level(2, SECOND.1), level(3, SECOND.1)];
    println!("tracks 1 to 3: {levels:.4?}");
    assert!(levels[0] > TONE_LEVEL * 0.8, "Master hears it untouched");
    assert!(levels[1] < TONE_LEVEL * 0.1, "Track 2 after the compressor");
    assert!(levels[2] > TONE_LEVEL * 0.8, "Track 3 before it");
}

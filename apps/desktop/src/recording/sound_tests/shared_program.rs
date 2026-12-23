//! Record with sound on the program Go Live streams from (ADR-0090), as on
//! any computer with an H.264 encoder: the app's own `WindowsProgram` and
//! Record launcher, its scene composed by WARP and encoded by Microsoft's
//! software encoder, over simulated audio devices.

use openrecord_application::services::program_output::ProgramOutputs;

use super::super::program_record::ProgramRecorder;
use super::super::stamp::stamped_muxer;
use super::super::windows::media_foundation_tests::{program_with, wait_for, Never};
use super::*;

/// The file holds the picture and the six recorded tracks, each with what
/// the routing sends to it, from the picture's first frame to its last;
/// not the mix Go Live streams, which the pipeline encodes beside them.
#[test]
fn a_recording_on_the_shared_program_holds_every_routed_track() {
    if !mf_available() {
        return;
    }
    let test = "a_recording_on_the_shared_program_holds_every_routed_track";
    let scratch = Scratch::new("shared");
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let backend = devices();
    let feeder = Feeder::start(backend.clone(), Arc::clone(&clock));
    let audio = AppAudio::start(
        engine_parts(&backend, &clock),
        Some(saved_routing(&scratch.0)),
        AudioEncoders::platform(),
    )
    .with_hold_blocks(30_000);
    let audio = Arc::new(audio);
    let Some(program) = program_with(test, Some(Arc::clone(&audio)), &clock) else {
        return;
    };
    assert!(program.records(), "Record runs on the program");
    wait_for_streams(&backend, 2);
    std::thread::sleep(Duration::from_millis(200));

    // The six recorded tracks first, then the Master mix Go Live streams.
    let shared = audio.shared_audio(AUDIO_WAIT).expect("the shared sound");
    assert_eq!(shared.recorded, 6);
    assert_eq!(shared.streamed, Some(6));
    assert_eq!(shared.audio.plan.tracks.len(), 7);
    drop(shared);

    let outputs = Arc::new(ProgramOutputs::new(
        Arc::clone(&program) as _,
        Arc::new(stamped_muxer()),
    ));
    let recorder = ProgramRecorder::new(program, outputs, Arc::new(Never) as _);
    let path = scratch.0.join("shared.mp4");
    let run = recorder
        .launch(&path)
        .expect("the recording starts on the program");
    wait_for("the recording", || run.recorded() >= RECORD_FOR);
    assert_eq!(run.note(), None, "a recording with sound says nothing");
    let file = run.stop().expect("the recording stops");
    assert!(audio.stop(), "the engine stops");
    drop(feeder);
    assert!(file.complete, "{file:?}");

    let movie = fmp4::read(&std::fs::read(&path).unwrap()).expect("a readable file");
    println!("{}", fmp4::describe(&movie));
    assert_eq!(movie.tracks.len(), 7, "the picture and the recorded tracks");
    let video = &movie.tracks[0];
    assert_eq!((&video.handler, &video.entry), (b"vide", b"avc1"));
    assert_eq!(video.samples.len() as u64, file.frames);
    assert_eq!(video.samples[0].decode_time, 0);
    let ticks: u64 = video.samples.iter().map(|s| u64::from(s.duration)).sum();
    let span = ticks * u64::from(RATE) / u64::from(video.timescale);
    check_routed_tracks(&movie, i64::try_from(span).unwrap());
    // No longer than the picture either, but for the end of the encoder.
    for track in &movie.tracks[1..] {
        let samples: u64 = track.samples.iter().map(|s| u64::from(s.duration)).sum();
        assert!(
            samples <= span + 4 * 1024,
            "{samples} for {span} of picture"
        );
    }
}

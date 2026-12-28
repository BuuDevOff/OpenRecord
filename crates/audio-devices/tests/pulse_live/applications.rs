//! The sound of one application among several.

use std::time::Duration;

use openrecord_application::ports::audio::{AudioDeviceBackend, AudioDeviceError, StreamEnd};
use openrecord_application::ports::capture::CaptureSourceId;

use crate::support::{
    apart, backend_on, breaks, clock, level_of, measure, one_without_a_break, onset, output, pactl,
    print_server, times, wait_until, Module, Player, Recorder, NOISE, RATE,
};

/// The source of `player`, once it is listed.
fn source_of(backend: &impl AudioDeviceBackend, player: &Player) -> CaptureSourceId {
    let mut found = None;
    let part = format!(":{}:", player.id());
    assert!(wait_until(5, || {
        found = backend
            .application_sources()
            .unwrap()
            .into_iter()
            .find(|source| source.id.as_str().contains(&part));
        found.is_some()
    }));
    let source = found.unwrap();
    println!("{source:?}");
    source.id
}

#[test]
#[ignore = "needs a sound server and pactl"]
fn one_application_is_recorded_without_the_others_live() {
    let _sink = Module::sink("or_mixed", RATE);
    let clock = clock();
    let backend = backend_on(clock.clone());
    print_server(&backend);
    one_without_a_break(|| {
        let mut game = Player::start("or-game", "or_mixed", 1_000.0, 0.25, 20);
        let music = Player::start("or-music", "or_mixed", 1_500.0, 0.5, 20);
        let source = source_of(&backend, &game);
        source_of(&backend, &music);
        // The volume of the output does not reach the application's sound.
        pactl(&["set-sink-volume", "or_mixed", "50%"]);
        let running = backend.running_applications().unwrap();
        assert!(running.iter().any(|one| one.executable == "or-music"));

        let (recorder, kept) = Recorder::new(&clock);
        let (whole, everything) = Recorder::new(&clock);
        let monitor = backend
            .open_loopback(&output("or_mixed"))
            .unwrap()
            .start(whole)
            .unwrap();
        let stream = backend
            .open_application(&source)
            .unwrap()
            .start(recorder)
            .unwrap();
        std::thread::sleep(Duration::from_secs(5));
        // The application stops one stream and goes away.
        game.stop();
        let ended = wait_until(5, || stream.has_ended());
        println!("{:?}", stream.metrics());
        monitor.stop();
        assert!(ended, "the application exited");
        let kept = kept.lock().unwrap();
        assert_eq!(kept.end, Some(StreamEnd::DeviceLost));

        let start = onset(&kept.samples, 0.05).unwrap() + 24_000;
        let samples = &kept.samples[start..start + 3 * RATE as usize];
        let breaks = breaks(samples, 1_000.0);
        println!("breaks {breaks:?}");
        if !breaks.is_empty() {
            return false;
        }
        let tone = measure(samples, 1_000.0);
        println!("{tone:?}");
        assert!((tone.hertz - 1_000.0).abs() < 0.01);
        assert!((tone.level - 0.25).abs() < 0.001);
        assert!(tone.error < 0.001, "nothing missing and nothing else heard");
        assert!(level_of(samples, 1_500.0) < 0.001);
        let everything = everything.lock().unwrap();
        let both = &everything.samples[everything.samples.len() - 2 * RATE as usize..];
        println!(
            "in the whole output: {:.3} and {:.3}",
            level_of(both, 1_000.0),
            level_of(both, 1_500.0)
        );
        println!("{:?}", times(&kept.packets[60..]));
        true
    });
}

#[test]
#[ignore = "needs a sound server and pactl"]
fn an_application_is_in_time_with_its_output_live() {
    let _sink = Module::sink("or_timed", RATE);
    let clock = clock();
    let backend = backend_on(clock.clone());
    one_without_a_break(|| {
        let game = Player::start("or-timed", "or_timed", NOISE, 0.5, 20);
        let source = source_of(&backend, &game);
        let (one, application) = Recorder::new(&clock);
        let (all, whole) = Recorder::new(&clock);
        let monitor = backend
            .open_loopback(&output("or_timed"))
            .unwrap()
            .start(all)
            .unwrap();
        let stream = backend
            .open_application(&source)
            .unwrap()
            .start(one)
            .unwrap();
        std::thread::sleep(Duration::from_secs(7));
        stream.stop();
        monitor.stop();
        let (whole, application) = (whole.lock().unwrap(), application.lock().unwrap());
        let start = whole.packets[0].time_ns;
        let measured: Vec<f64> = (2..13)
            .filter_map(|half| apart(&whole, &application, start + half * 500_000_000))
            .collect();
        println!("ms apart, every half second: {measured:.2?}");
        assert!(measured.len() >= 6, "the same sound is in both");
        // On PipeWire a monitor is one cycle later than the stream it plays,
        // 11 ms at the periods asked for here and 21 when the graph has to be
        // slower.
        let mut sorted = measured.clone();
        sorted.sort_by(f64::total_cmp);
        let usual = sorted[sorted.len() / 2];
        assert!(usual.abs() < 25.0);
        // A cycle the server missed moves what is measured right after it.
        let away = measured
            .iter()
            .filter(|ms| (*ms - usual).abs() > 3.0)
            .count();
        away * 4 <= measured.len()
    });
}

#[test]
#[ignore = "needs a sound server and pactl"]
fn an_application_that_plays_nothing_is_not_opened_live() {
    let backend = backend_on(clock());
    for id in ["pulse-process:1:or-nothing", "wasapi-process:include:1:x"] {
        assert_eq!(
            backend
                .open_application(&CaptureSourceId::new(id))
                .unwrap_err(),
            AudioDeviceError::NotFound
        );
    }
}

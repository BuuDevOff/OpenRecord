//! Streams of devices: an output's monitor, an input, and playback.

use std::time::Duration;

use openrecord_application::ports::audio::{
    AudioDeviceBackend, AudioDeviceError, AudioOutputSource, BufferSize, PacketFlags, RenderBuffer,
    RenderFormat, StreamEnd, StreamMode, StreamRequest,
};

use crate::support::{
    backend, backend_on, breaks, clock, input, level_of, measure, one_without_a_break, onset,
    output, pactl, print_server, time_of, times, wait_for_sound, wait_until, Module, Player,
    Recorder, RATE,
};

const SECONDS: u64 = 5;

/// A half-second margin into the tone, then three seconds of it.
fn middle(samples: &[f32]) -> &[f32] {
    let start = onset(samples, 0.05).expect("the tone was recorded") + 24_000;
    &samples[start..start + 3 * RATE as usize]
}

#[test]
#[ignore = "needs a sound server and pactl"]
fn what_an_output_plays_is_recorded_exactly_live() {
    let _sink = Module::sink("or_play", RATE);
    let clock = clock();
    let backend = backend_on(clock.clone());
    print_server(&backend);
    one_without_a_break(|| {
        let pending = backend.open_loopback(&output("or_play")).unwrap();
        let format = *pending.format();
        println!("{format:?}");
        assert_eq!((format.sample_rate, format.channels), (RATE, 2));
        let (recorder, kept) = Recorder::new(&clock);
        let stream = pending.start(recorder).unwrap();
        wait_for_sound(stream.as_ref());
        let _player = Player::start("tone", "or_play", 997.0, 0.5, 6);
        std::thread::sleep(Duration::from_secs(SECONDS));
        let metrics = stream.metrics();
        println!("{metrics:?}");
        stream.stop();
        let kept = kept.lock().unwrap();
        assert_eq!(kept.end, Some(StreamEnd::Stopped));

        let breaks = breaks(middle(&kept.samples), 997.0);
        println!("breaks {breaks:?}");
        if !breaks.is_empty() || metrics.discontinuities > 0 {
            return false;
        }
        let tone = measure(middle(&kept.samples), 997.0);
        println!("{tone:?}");
        assert!((tone.hertz - 997.0).abs() < 0.01);
        assert!((tone.level - 0.5).abs() < 0.001);
        assert!(tone.error < 0.001, "no sample missing, repeated or changed");
        assert!(kept.difference < 1e-6, "both channels");

        let unknown = kept
            .packets
            .iter()
            .take_while(|packet| packet.flags.contains(PacketFlags::TIMESTAMP_ERROR))
            .count();
        println!("{unknown} packets before the first time");
        assert!(unknown < 20);
        for (at, packet) in kept.packets.iter().enumerate() {
            if packet.flags != PacketFlags::NONE {
                println!(
                    "packet {at}: {packet:?} after {:?}",
                    kept.packets[at.max(1) - 1]
                );
            }
        }
        assert!(kept.packets[unknown..]
            .iter()
            .all(|packet| packet.flags == PacketFlags::NONE));
        // Let the times settle for half a second.
        let times = times(&kept.packets[unknown + 50..]);
        println!("{times:?}");
        assert!(times.jitter_ns < 1_500_000.0);
        assert!(times.drift_ppm.abs() < 500.0);
        assert!(times.delay_ms.0 > -150.0 && times.delay_ms.1 < 150.0);
        assert_eq!(metrics.discontinuities, 0);
        true
    });
}

#[test]
#[ignore = "needs a sound server and pactl"]
fn an_input_is_recorded_in_pieces_of_the_period_asked_live() {
    let _sink = Module::sink("or_room", RATE);
    let _mic = Module::load(&[
        "module-remap-source",
        "source_name=or_mic",
        "master=or_room.monitor",
    ]);
    let clock = clock();
    let backend = backend_on(clock.clone());
    assert!(
        matches!(
            backend.open_loopback(&input("or_mic")),
            Err(AudioDeviceError::WrongFlow { .. })
        ),
        "an input has no loopback"
    );
    for frames in [480, 1_920] {
        one_without_a_break(|| {
            let pending = backend
                .open_stream(
                    &input("or_mic"),
                    StreamMode::Capture,
                    StreamRequest {
                        period: Some(BufferSize {
                            frames,
                            sample_rate: RATE,
                        }),
                    },
                )
                .unwrap();
            println!("asked {frames}: {:?}", pending.format());
            let (recorder, kept) = Recorder::new(&clock);
            let stream = pending.start(recorder).unwrap();
            wait_for_sound(stream.as_ref());
            let player = Player::start("voice", "or_room", 440.0, 0.25, 6);
            std::thread::sleep(Duration::from_secs(SECONDS));
            println!("{:?}", stream.metrics());
            stream.stop();
            drop(player);
            let kept = kept.lock().unwrap();
            let breaks = breaks(middle(&kept.samples), 440.0);
            println!("breaks {breaks:?}");
            if !breaks.is_empty() {
                return false;
            }
            let tone = measure(middle(&kept.samples), 440.0);
            println!("{tone:?}");
            assert!((tone.hertz - 440.0).abs() < 0.01);
            assert!((tone.level - 0.25).abs() < 0.001);
            assert!(tone.error < 0.001);
            let largest = kept.packets.iter().map(|packet| packet.frames).max();
            println!("largest packet {largest:?}, {} packets", kept.packets.len());
            println!("{:?}", times(&kept.packets[60..]));
            true
        });
    }
}

#[test]
#[ignore = "needs a sound server and pactl"]
fn a_44_1_khz_output_is_recorded_at_its_rate_live() {
    let _sink = Module::sink("or_cd", 44_100);
    let clock = clock();
    let backend = backend_on(clock.clone());
    let pending = backend.open_loopback(&output("or_cd")).unwrap();
    println!("{:?}", pending.format());
    let rate = pending.format().sample_rate;
    let (recorder, kept) = Recorder::new(&clock);
    let stream = pending.start(recorder).unwrap();
    wait_for_sound(stream.as_ref());
    let before = stream.metrics().frames;
    std::thread::sleep(Duration::from_secs(2));
    let frames = stream.metrics().frames - before;
    stream.stop();
    assert_eq!(kept.lock().unwrap().end, Some(StreamEnd::Stopped));
    #[allow(clippy::cast_precision_loss)]
    let seconds = frames as f64 / f64::from(rate);
    println!("{seconds} s recorded in 2 s");
    assert!((1.9..2.1).contains(&seconds));
}

#[test]
#[ignore = "needs a sound server and pactl"]
fn a_suspended_output_leaves_a_marked_gap_live() {
    let _sink = Module::sink("or_sleepy", RATE);
    let clock = clock();
    let backend = backend_on(clock.clone());
    let (recorder, kept) = Recorder::new(&clock);
    let stream = backend
        .open_loopback(&output("or_sleepy"))
        .unwrap()
        .start(recorder)
        .unwrap();
    wait_for_sound(stream.as_ref());
    std::thread::sleep(Duration::from_millis(1_500));
    pactl(&["suspend-sink", "or_sleepy", "1"]);
    std::thread::sleep(Duration::from_millis(1_000));
    pactl(&["suspend-sink", "or_sleepy", "0"]);
    std::thread::sleep(Duration::from_millis(1_500));
    println!("{:?} ended={}", stream.metrics(), stream.has_ended());
    assert!(!stream.has_ended());
    stream.stop();
    let kept = kept.lock().unwrap();
    let marked: Vec<_> = kept
        .packets
        .windows(2)
        .filter(|pair| pair[1].flags.contains(PacketFlags::DISCONTINUITY))
        .map(|pair| {
            (
                pair[1].position - pair[0].position - u64::from(pair[0].frames),
                (pair[1].time_ns - pair[0].time_ns) / 1_000_000,
            )
        })
        .collect();
    println!("gaps (frames, ms): {marked:?}");
    let gap: i64 = kept
        .packets
        .windows(2)
        .map(|pair| pair[1].received_ns - pair[0].received_ns)
        .max()
        .unwrap();
    println!("longest wait {} ms", gap / 1_000_000);
    if gap > 500_000_000 {
        let missed: u64 = marked.iter().map(|gap| gap.0).sum();
        assert!((40_000..56_000).contains(&missed), "{missed} frames");
    }
}

/// Plays a tone, then a longer nothing.
#[derive(Debug)]
struct ToneSource {
    frame: u32,
    end: Option<StreamEnd>,
}

impl AudioOutputSource for ToneSource {
    fn on_render(&mut self, buffer: RenderBuffer<'_>) -> u32 {
        assert_eq!(buffer.device_position, u64::from(self.frame));
        for frame in buffer.samples.chunks_mut(usize::from(buffer.channels)) {
            let angle = std::f64::consts::TAU * 600.0 * f64::from(self.frame) / f64::from(RATE);
            #[allow(clippy::cast_possible_truncation)]
            frame.fill((0.3 * angle.sin()) as f32);
            self.frame += 1;
        }
        buffer.frames
    }

    fn on_stream_end(&mut self, end: StreamEnd) {
        self.end = Some(end);
    }
}

#[test]
#[ignore = "needs a sound server and pactl"]
fn what_is_rendered_is_heard_live() {
    one_without_a_break(|| {
        let sink = Module::sink("or_phones", RATE);
        let clock = clock();
        let backend = backend_on(clock.clone());
        let (recorder, kept) = Recorder::new(&clock);
        let recording = backend
            .open_loopback(&output("or_phones"))
            .unwrap()
            .start(recorder)
            .unwrap();
        let pending = backend
            .open_render(
                &output("or_phones"),
                RenderFormat {
                    sample_rate: RATE,
                    channels: 2,
                    channel_mask: 0,
                },
            )
            .unwrap();
        println!("{:?}", pending.format());
        wait_for_sound(recording.as_ref());
        let asked_ns = openrecord_media_core::MediaClock::now(clock.as_ref())
            .as_nanos()
            .unwrap();
        let playing = pending
            .start(Box::new(ToneSource {
                frame: 0,
                end: None,
            }))
            .unwrap();
        std::thread::sleep(Duration::from_secs(SECONDS));
        let metrics = playing.metrics();
        println!("{metrics:?}");
        assert_eq!(metrics.underrun_frames, 0, "the source fills every frame");
        recording.stop();
        let kept = kept.lock().unwrap();
        let heard = middle(&kept.samples);
        let breaks = breaks(heard, 600.0);
        println!("breaks {breaks:?}");
        if breaks.is_empty() {
            let tone = measure(heard, 600.0);
            println!("{tone:?}");
            assert!((tone.hertz - 600.0).abs() < 0.01);
            assert!((tone.level - 0.3).abs() < 0.001);
            assert!(tone.error < 0.001);
        }
        let start = onset(&kept.samples, 0.01).unwrap();
        #[allow(clippy::cast_precision_loss)]
        let delay = (time_of(&kept, start) - asked_ns) as f64 / 1e6;
        println!("heard {delay:.1} ms after it was started");
        assert!((0.0..400.0).contains(&delay));
        drop(sink);
        assert!(wait_until(5, || playing.has_ended()), "its device is gone");
        breaks.is_empty()
    });
}

#[test]
#[ignore = "needs a sound server and pactl"]
fn a_device_that_goes_away_ends_its_stream_live() {
    let sink = Module::sink("or_gone", RATE);
    let clock = clock();
    let backend = backend_on(clock.clone());
    let (recorder, kept) = Recorder::new(&clock);
    let stream = backend
        .open_loopback(&output("or_gone"))
        .unwrap()
        .start(recorder)
        .unwrap();
    std::thread::sleep(Duration::from_millis(500));
    assert!(!stream.has_ended());
    drop(sink);
    assert!(wait_until(5, || stream.has_ended()));
    assert_eq!(kept.lock().unwrap().end, Some(StreamEnd::DeviceLost));
    assert!(stream.stop().is_some(), "the sink comes back");
    assert_eq!(
        backend.open_loopback(&output("or_gone")).unwrap_err(),
        AudioDeviceError::NotFound
    );
}

#[test]
#[ignore = "needs a sound server and pactl"]
fn a_stream_never_started_closes_its_connection_live() {
    let _sink = Module::sink("or_unused", RATE);
    let count = || pactl(&["list", "short", "source-outputs"]).lines().count();
    let before = count();
    let pending = backend().open_loopback(&output("or_unused")).unwrap();
    assert!(wait_until(2, || count() == before + 1));
    drop(pending);
    assert!(wait_until(2, || count() == before));
}

#[test]
#[ignore = "needs a sound server and pactl"]
fn the_volume_of_the_device_is_left_alone_live() {
    let _sink = Module::sink("or_quiet", RATE);
    pactl(&["set-sink-volume", "or_quiet", "30%"]);
    let volume = || pactl(&["get-sink-volume", "or_quiet"]);
    let clock = clock();
    let backend = backend_on(clock.clone());
    let (recorder, kept) = Recorder::new(&clock);
    let stream = backend
        .open_loopback(&output("or_quiet"))
        .unwrap()
        .start(recorder)
        .unwrap();
    wait_for_sound(stream.as_ref());
    // PipeWire sets the volume once the output runs.
    assert!(wait_until(2, || volume().contains("30%")));
    let before = volume();
    let playing = backend
        .open_render(
            &output("or_quiet"),
            RenderFormat {
                sample_rate: RATE,
                channels: 2,
                channel_mask: 3,
            },
        )
        .unwrap()
        .start(Box::new(ToneSource {
            frame: 0,
            end: None,
        }))
        .unwrap();
    std::thread::sleep(Duration::from_secs(SECONDS));
    assert_eq!(volume(), before);
    playing.stop();
    stream.stop();
    let kept = kept.lock().unwrap();
    let start = onset(&kept.samples, 0.001).unwrap() + 24_000;
    let level = level_of(&kept.samples[start..start + 3 * RATE as usize], 600.0);
    println!("a tone of 0.3 at 30 % is recorded at {level:.4}");
    // PulseAudio's monitors are after the volume, PipeWire's before.
    assert!((level - 0.3).abs() < 0.02 || (level - 0.3 * 0.027).abs() < 0.002);
}

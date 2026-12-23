//! The computer sleeps for an hour in the middle of a recording: the media
//! clock goes on meanwhile (it does on Windows), no picture and no sound
//! is captured, and both go on together afterwards.

use std::sync::atomic::AtomicI64;

use super::*;

/// The system's clock, and the time slept.
#[derive(Debug)]
struct SleepingClock {
    awake: SystemMediaClock,
    slept_ns: AtomicI64,
}

impl MediaClock for SleepingClock {
    fn now(&self) -> Timestamp {
        let awake = self.awake.now().as_nanos().unwrap();
        Timestamp::from_nanos(awake + self.slept_ns.load(Ordering::Acquire))
    }
}

#[test]
fn a_recording_keeps_its_sound_after_the_computer_slept() {
    const HOUR: i64 = 3_600;
    if !mf_available() {
        return;
    }
    let scratch = Scratch::new("slept");
    let sleeping = Arc::new(SleepingClock {
        awake: SystemMediaClock::new(),
        slept_ns: AtomicI64::new(0),
    });
    let clock: Arc<dyn MediaClock> = Arc::clone(&sleeping) as _;
    let backend = devices();
    let feeder = Feeder::start(backend.clone(), Arc::clone(&clock));
    let audio = Arc::new(
        AppAudio::start(
            engine_parts(&backend, &clock),
            Some(saved_routing(&scratch.0)),
            AudioEncoders::platform(),
        )
        .with_hold_blocks(30_000),
    );
    let (reports_tx, reports) = mpsc::channel::<AudioRecordingReport>();
    let recorder = recorder(
        AvLauncher::new(PatternVideo, Some(Arc::clone(&audio)), Arc::clone(&clock))
            .with_audio_reports(reports_tx),
        &scratch.0,
    );
    wait_for_streams(&backend, 2);
    std::thread::sleep(Duration::from_millis(200));

    let path = recorder.start().expect("the recording starts");
    wait_for_a_picture(&path);
    std::thread::sleep(Duration::from_secs(2));
    sleeping
        .slept_ns
        .store(HOUR * 1_000_000_000, Ordering::Release);
    std::thread::sleep(Duration::from_secs(3));
    let file = recorder.stop().expect("the recording stops");
    crate::stop_media_on_exit(&recorder, &audio, Duration::from_secs(10));
    drop(feeder);

    assert!(file.complete, "{file:?}");
    let report = reports.recv_timeout(Duration::from_secs(30)).unwrap();
    assert!(report.healthy(), "{report:?}");
    let movie = fmp4::read(&std::fs::read(&file.path).unwrap()).expect("a readable file");
    let seconds = |track: &fmp4::Track, ticks: u64| {
        #[allow(clippy::cast_precision_loss)]
        let ticks = ticks as f64;
        ticks / f64::from(track.timescale)
    };
    let end = |track: &fmp4::Track| {
        let last = track.samples.last().unwrap();
        seconds(track, last.decode_time + u64::from(last.duration))
    };
    let video_end = end(&movie.tracks[0]);
    #[allow(clippy::cast_precision_loss)]
    let hour = HOUR as f64;
    assert!(video_end > hour + 1.0, "{video_end} s of video");
    for (index, (tone, track)) in [SPEAKERS.1, SECOND.1]
        .iter()
        .zip(&movie.tracks[1..])
        .enumerate()
    {
        let name = index + 1;
        // The priming of the first packet moves the end by a packet.
        let apart = (end(track) - video_end).abs();
        assert!(apart < 0.1, "track {name} ends {apart} s from the picture");
        assert!(
            track.samples.len() < 2_000,
            "track {name}: {} packets, no hour of silence",
            track.samples.len()
        );
        let after = track
            .samples
            .iter()
            .position(|sample| seconds(track, sample.decode_time) > hour - 60.0)
            .expect("packets after the sleep");
        assert!(after > 40, "track {name}: the sound before the sleep");
        let mut decoder = MfAacDecoder::new(RATE, 2, &track.codec_config).unwrap();
        let mut heard = Vec::new();
        for sample in &track.samples[after..] {
            decoder.decode(&sample.data, &mut heard).unwrap();
        }
        decoder.finish(&mut heard).unwrap();
        let left: Vec<f32> = heard.iter().step_by(2).copied().collect();
        // The last second: the devices are back long before.
        let last = &left[left.len() - RATE as usize - 2_048..left.len() - 2_048];
        let level = goertzel_amplitude(last, *tone, RATE);
        println!("track {name}: {tone} Hz at {level:.3} after the sleep");
        assert!(level > TONE_LEVEL * 0.8, "track {name}: its sound is back");
    }
}

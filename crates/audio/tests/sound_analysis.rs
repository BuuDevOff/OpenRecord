//! The analysis of the sounds of the real engine, over simulated devices
//! (ADR-0459).

#[path = "support/process.rs"]
mod process;
mod support;

use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use openrecord_application::ports::audio_engine::{
    AudioEnginePort, GraphPlan, NodeKey, SourceKey, SourcePlan,
};
use openrecord_application::ports::sound_analysis::{
    AnalysisError, AnalysisWanted, Listening, SoundAnalysis, SoundHeard, SoundListener,
};
use openrecord_application::ports::sound_choices::SoundChoice;
use openrecord_audio::analysis::{band_edge, Mixer, SoundAnalyser, MAX_ANALYSED_SOUNDS};
use openrecord_domain::audio_routing::{BusId, InputId};
use openrecord_media_core::MediaClock;
use support::rig::{source, Rig};

const PATIENCE: Duration = Duration::from_secs(30);
const LOW: SoundChoice = SoundChoice::Input(InputId::from_raw(1));
const HIGH: SoundChoice = SoundChoice::Input(InputId::from_raw(2));

/// Keeps what it is told.
#[derive(Debug, Default)]
struct Kept(Mutex<Vec<SoundHeard>>);

impl SoundListener for Kept {
    fn heard(&self, heard: SoundHeard) -> bool {
        self.0.lock().unwrap().push(heard);
        true
    }
}

impl Kept {
    fn count(&self) -> usize {
        self.0.lock().unwrap().len()
    }

    fn last(&self) -> Option<SoundHeard> {
        self.0.lock().unwrap().last().cloned()
    }
}

fn wanted(sound: SoundChoice) -> AnalysisWanted {
    AnalysisWanted {
        sound,
        bands: 32,
        wave: 16,
        per_second: 60,
    }
}

/// Two sources, 440 Hz and 5 kHz, into the default mix.
fn studio() -> (Rig, Vec<SourcePlan>, GraphPlan, SoundAnalyser) {
    let rig = Rig::new(&[("low", 440.0, 0.5), ("high", 5_000.0, 0.25)]);
    let sources = vec![source(1, "low"), source(2, "high")];
    let graph = GraphPlan::default_for(&sources);
    rig.apply(&sources, &graph);
    let mixer = Mixer {
        engine: Arc::clone(&rig.engine) as Arc<dyn AudioEnginePort>,
        clock: Arc::clone(&rig.clock) as Arc<dyn MediaClock>,
    };
    let analyser = SoundAnalyser::new(move || Some(mixer.clone()));
    (rig, sources, graph, analyser)
}

/// Run the mixer until `done`.
fn run_until(rig: &mut Rig, what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !done() {
        assert!(Instant::now() < deadline, "{what} never came");
        rig.step();
        thread::sleep(Duration::from_millis(1));
    }
}

fn listen(on: &SoundAnalyser, sound: SoundChoice) -> (Arc<Kept>, Box<dyn Listening>) {
    let kept = Arc::new(Kept::default());
    let listening = on.listen(wanted(sound), Arc::clone(&kept) as Arc<dyn SoundListener>);
    (kept, listening.unwrap())
}

/// The band of 32 that holds `freq`.
fn band_of(freq: f64) -> usize {
    let band = (0..32).find(|&at| band_edge(at + 1, 32) > freq).unwrap();
    usize::from(band)
}

/// Whether the band of `freq` is over -40 dBFS on both sides.
fn holds(heard: &SoundHeard, freq: f64) -> bool {
    let band = band_of(freq);
    [band, band + 32].iter().all(|&at| heard.bands[at] > 36_000)
}

#[test]
fn a_source_is_heard_alone_and_the_mix_holds_every_source() {
    let (mut rig, _, _, analyser) = studio();
    let (low, _low) = listen(&analyser, LOW);
    let (high, _high) = listen(&analyser, HIGH);
    let (mix, _mix) = listen(&analyser, SoundChoice::Mix);
    let is = |kept: &Kept, tones: (bool, bool)| {
        kept.last()
            .is_some_and(|h| (holds(&h, 440.0), holds(&h, 5_000.0)) == tones)
    };
    run_until(&mut rig, "each sound", || {
        is(&low, (true, false)) && is(&high, (false, true)) && is(&mix, (true, true))
    });
    // Until the time a level is made of holds nothing but the tone.
    let (blocks, told) = (rig.engine.metrics().mixer.blocks, low.count());
    let engine = Arc::clone(&rig.engine);
    run_until(&mut rig, "whole windows", || {
        engine.metrics().mixer.blocks > blocks + 50 && low.count() > told + 10
    });
    let heard = low.last().unwrap();
    assert_eq!((heard.bands.len(), heard.wave.len()), (64, 16));
    // 0.5 at most, and 0.5 / sqrt(2) on average.
    assert!(heard.peak[0].abs_diff(32_768) < 200, "{:?}", heard.peak);
    assert!(heard.rms[1].abs_diff(23_170) < 400, "{:?}", heard.rms);
    // On the clock of the pictures: within what the engine delays.
    let now = u64::try_from(rig.clock.now().as_nanos().unwrap()).unwrap() / 1_000;
    assert!(now.abs_diff(mix.last().unwrap().time_us) < 5_000_000);
}

#[test]
fn listeners_of_a_sound_share_one_tap_and_the_last_one_ends_everything() {
    let (mut rig, _, _, analyser) = studio();
    assert!(!analyser.is_running());
    let (first, one) = listen(&analyser, LOW);
    let (second, two) = listen(&analyser, LOW);
    run_until(&mut rig, "both", || first.count() > 2 && second.count() > 2);
    assert_eq!(rig.engine.metrics().taps.len(), 1);
    drop(one);
    let before = second.count();
    run_until(&mut rig, "the second alone", || second.count() > before + 2);
    drop(two);
    let engine = Arc::clone(&rig.engine);
    run_until(&mut rig, "the end", || {
        !analyser.is_running() && engine.metrics().taps.is_empty()
    });
    let after = (first.count(), second.count());
    rig.run(50);
    thread::sleep(Duration::from_millis(50));
    assert_eq!((first.count(), second.count()), after);
    // And it starts again.
    let (third, _three) = listen(&analyser, LOW);
    run_until(&mut rig, "the third", || third.count() > 2);
}

#[test]
fn silence_is_told_once_and_the_sound_is_told_again_after() {
    let (mut rig, sources, mut graph, analyser) = studio();
    let (kept, _listening) = listen(&analyser, LOW);
    let loud = |kept: &Kept| kept.last().is_some_and(|heard| heard.peak[0] > 0);
    run_until(&mut rig, "the tone", || loud(&kept));

    let input = NodeKey::Input(SourceKey(1));
    let muted = |graph: &mut GraphPlan, muted| {
        let nodes = &mut graph.nodes;
        nodes.iter_mut().find(|n| n.key == input).unwrap().muted = muted;
    };
    muted(&mut graph, true);
    rig.apply(&sources, &graph);
    // The peak falls first, then what is made of a longer time.
    run_until(&mut rig, "the silence", || !loud(&kept));
    let quietly = |rig: &mut Rig| {
        for _ in 0..100 {
            rig.step();
            thread::sleep(Duration::from_millis(2));
        }
        kept.count()
    };
    let told = quietly(&mut rig);
    let last = kept.last().unwrap();
    assert_eq!((last.peak, last.rms), ([0, 0], [0, 0]));
    assert_eq!((last.bands, last.wave), (vec![0; 64], vec![32_768; 16]));
    assert_eq!(quietly(&mut rig), told, "nothing is told of a silence");

    muted(&mut graph, false);
    rig.apply(&sources, &graph);
    run_until(&mut rig, "the tone again", || loud(&kept));
}

#[test]
fn a_sound_is_heard_once_the_mixer_has_it_and_silent_once_it_is_gone() {
    let (mut rig, mut sources, _, analyser) = studio();
    let third = SoundChoice::Input(InputId::from_raw(3));
    let (kept, _listening) = listen(&analyser, third);
    run_until(&mut rig, "the silence of what is not there", || {
        kept.count() == 1
    });
    sources.push(source(3, "low"));
    rig.apply(&sources, &GraphPlan::default_for(&sources));
    let loud = |kept: &Kept| kept.last().is_some_and(|heard| heard.peak[0] > 0);
    run_until(&mut rig, "the source added", || loud(&kept));
    sources.pop();
    rig.apply(&sources, &GraphPlan::default_for(&sources));
    run_until(&mut rig, "the silence of what is gone", || !loud(&kept));
}

#[test]
fn a_listener_is_told_no_more_often_than_it_asked() {
    let (mut rig, _, _, analyser) = studio();
    let kept = Arc::new(Kept::default());
    let slow = AnalysisWanted {
        per_second: 5,
        ..wanted(LOW)
    };
    let began = Instant::now();
    let _listening = analyser
        .listen(slow, Arc::clone(&kept) as Arc<dyn SoundListener>)
        .unwrap();
    run_until(&mut rig, "a second", || {
        began.elapsed() > Duration::from_secs(1)
    });
    let count = kept.count();
    let most = began.elapsed().as_millis() / 200 + 1;
    assert!(count >= 2 && count as u128 <= most, "{count} of {most}");
    // Never a block told twice.
    let times: Vec<u64> = kept.0.lock().unwrap().iter().map(|h| h.time_us).collect();
    assert!(times.windows(2).all(|two| two[0] < two[1]), "{times:?}");
}

/// Does what no listener may: waits.
#[derive(Debug)]
struct Stuck {
    entered: mpsc::SyncSender<()>,
    leave: Mutex<mpsc::Receiver<()>>,
}

impl SoundListener for Stuck {
    fn heard(&self, _: SoundHeard) -> bool {
        let _ = self.entered.try_send(());
        let _ = self.leave.lock().unwrap().recv();
        true
    }
}

#[test]
fn a_stuck_listener_never_holds_the_mixer() {
    let (mut rig, _, _, analyser) = studio();
    let (entered, stuck) = mpsc::sync_channel(1);
    let (release, leave) = mpsc::channel();
    let listener = Stuck {
        entered,
        leave: Mutex::new(leave),
    };
    let _listening = analyser.listen(wanted(LOW), Arc::new(listener)).unwrap();
    run_until(&mut rig, "the listener", || stuck.try_recv().is_ok());
    // Ten seconds of sound while the listener does not return: every block
    // is mixed, and those the tap has no room for are left out.
    let before = rig.engine.metrics().mixer.blocks;
    let mut expected = rig.driver.next_pts();
    for _ in 0..1_000 {
        assert_eq!(rig.step(), expected);
        expected += 480;
    }
    let metrics = rig.engine.metrics();
    assert_eq!(metrics.mixer.blocks, before + 1_000);
    assert!(metrics.taps[0].overflow_blocks > 0);
    drop(release);
}

#[test]
fn the_taps_it_may_take_are_counted() {
    let (_rig, _, _, analyser) = studio();
    let sounds = 1..=u64::try_from(MAX_ANALYSED_SOUNDS).unwrap();
    let mut kept: Vec<_> = sounds
        .map(|id| listen(&analyser, SoundChoice::Bus(BusId::from_raw(id))))
        .collect();
    let refused = analyser.listen(wanted(LOW), Arc::new(Kept::default()));
    assert_eq!(refused.unwrap_err(), AnalysisError::TooManySounds);
    // One more on a sound already heard is no tap more.
    drop(listen(&analyser, SoundChoice::Bus(BusId::from_raw(1))));
    kept.pop();
    drop(listen(&analyser, LOW));
}

/// The processor's time of `seconds` of the mixer in real time.
fn cost_of(rig: &mut Rig, seconds: u32) -> f64 {
    let (began, before) = (Instant::now(), process::cpu_time());
    for block in 1..=seconds * 100 {
        rig.step();
        let next = began + Duration::from_millis(10) * block;
        thread::sleep(next.saturating_duration_since(Instant::now()));
    }
    let spent = process::cpu_time().zip(before);
    let spent = spent.map(|(after, before)| after.saturating_sub(before));
    spent.map_or(f64::NAN, |spent| {
        100.0 * spent.as_secs_f64() / began.elapsed().as_secs_f64()
    })
}

/// `cargo test --release -p openrecord-audio --test sound_analysis --
/// --ignored --nocapture`
#[test]
#[ignore = "a measurement"]
fn the_cost_at_60_per_second() {
    let (mut rig, _, _, analyser) = studio();
    rig.warm_up();
    let alone = cost_of(&mut rig, 10);
    println!("the mixer alone: {alone:.2} % of one core");
    for (sounds, each) in [(1, 1), (1, 8), (3, 8)] {
        let listeners: Vec<_> = [SoundChoice::Mix, LOW, HIGH][..sounds]
            .iter()
            .flat_map(|&sound| (0..each).map(move |_| sound))
            .map(|sound| {
                let kept = Arc::new(Kept::default());
                let most = AnalysisWanted {
                    bands: 128,
                    wave: 512,
                    ..wanted(sound)
                };
                let listener = Arc::clone(&kept) as Arc<dyn SoundListener>;
                (kept, analyser.listen(most, listener).unwrap())
            })
            .collect();
        let cost = cost_of(&mut rig, 10);
        let told = listeners[0].0.count();
        println!(
            "{sounds} sound(s), {each} listener(s) each, 128 bands and 512 points: {:.2} % of one core more, {told} messages to each in 10 s",
            cost - alone
        );
        drop(listeners);
        thread::sleep(Duration::from_millis(300));
    }
}

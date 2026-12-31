//! The analysis of the sounds of the mixer for the plugins that draw them
//! (ADR-0459), behind [`SoundAnalysis`].
//!
//! Each sound listened to is read through one tap of the engine, however
//! many listen to it. One thread hears them all: it starts with the first
//! listener and ends after the last. The mixer copies its blocks into the
//! ring of the tap and never waits for it, so a listener that is stuck
//! costs a hole in what is analysed and nothing else.
//!
//! A listener is told at most as often as it asked, on a grid of time that
//! listeners of the same rate share, and always of what was heard last.
//! What it does not take is not kept. While a sound is silent it is told
//! nothing, but once as it falls silent.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use crossbeam_channel::TryRecvError;
use openrecord_application::ports::audio_engine::{AudioEnginePort, AudioTapStream, TapConfig};
use openrecord_application::ports::sound_analysis::{
    AnalysisError, AnalysisWanted, Listening, SoundAnalysis, SoundHeard, SoundListener,
};
use openrecord_application::ports::sound_choices::SoundChoice;
use openrecord_media_core::MediaClock;

mod measure;

pub use self::measure::{band_edge, BAND_RANGE, FLOOR_DB, LEVEL_SAMPLES, WAVE_SAMPLES, WINDOW};
use self::measure::{of_full_scale, Bands, Ear, Spectrum, Transform};

/// Most different sounds listened to at once: the taps an engine keeps for
/// the analysis.
pub const MAX_ANALYSED_SOUNDS: usize = 16;

/// How often a sound the mixer has not is looked for again.
const LOOK_AGAIN: Duration = Duration::from_secs(1);

/// Longest sleep of the thread: a tap holds half a second, and a listener
/// that comes or goes is noticed by then.
const LONGEST_SLEEP: Duration = Duration::from_millis(100);

/// The mixer to listen to.
#[derive(Clone)]
pub struct Mixer {
    /// Its engine.
    pub engine: Arc<dyn AudioEnginePort>,
    /// The clock its blocks are stamped on.
    pub clock: Arc<dyn MediaClock>,
}

impl fmt::Debug for Mixer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Mixer").finish_non_exhaustive()
    }
}

/// Gives the mixer, `None` while there is none. Asked again each time a
/// sound is opened, never kept.
type FindMixer = dyn Fn() -> Option<Mixer> + Send + Sync;

/// Analyses the sounds of a mixer. Starts nothing until somebody listens.
#[derive(Clone)]
pub struct SoundAnalyser(Arc<Shared>);

struct Shared {
    mixer: Box<FindMixer>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    listeners: BTreeMap<u64, (AnalysisWanted, Arc<dyn SoundListener>)>,
    /// The number of the last listener, never given again.
    last: u64,
    /// The thread runs, and will look at `listeners` again.
    running: bool,
}

impl fmt::Debug for SoundAnalyser {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SoundAnalyser").finish_non_exhaustive()
    }
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl SoundAnalyser {
    /// Listen to the mixer `find` gives.
    #[must_use]
    pub fn new(find: impl Fn() -> Option<Mixer> + Send + Sync + 'static) -> Self {
        Self(Arc::new(Shared {
            mixer: Box::new(find),
            state: Mutex::default(),
        }))
    }

    /// Whether its thread runs.
    #[must_use]
    pub fn is_running(&self) -> bool {
        self.0.state().running
    }
}

impl SoundAnalysis for SoundAnalyser {
    fn listen(
        &self,
        wanted: AnalysisWanted,
        listener: Arc<dyn SoundListener>,
    ) -> Result<Box<dyn Listening>, AnalysisError> {
        let mut state = self.0.state();
        let listened = state.listeners.values().map(|(wanted, _)| wanted.sound);
        let mut sounds: BTreeSet<SoundChoice> = listened.collect();
        sounds.insert(wanted.sound);
        if sounds.len() > MAX_ANALYSED_SOUNDS {
            return Err(AnalysisError::TooManySounds);
        }
        if !state.running {
            let shared = Arc::clone(&self.0);
            // Waits for the lock held here before it looks.
            thread::Builder::new()
                .name("sound-analysis".into())
                .spawn(move || Worker::new(shared).run())
                .map_err(|_| AnalysisError::Unavailable)?;
            state.running = true;
        }
        state.last += 1;
        let number = state.last;
        state.listeners.insert(number, (wanted, listener));
        Ok(Box::new(Listener {
            shared: Arc::clone(&self.0),
            number,
        }))
    }
}

/// Listens until dropped.
struct Listener {
    shared: Arc<Shared>,
    number: u64,
}

impl fmt::Debug for Listener {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Listener({})", self.number)
    }
}

impl Listening for Listener {}

impl Drop for Listener {
    fn drop(&mut self) {
        let gone = self.shared.state().listeners.remove(&self.number);
        // What the listener holds is let go without the lock.
        drop(gone);
    }
}

/// A sound the thread hears.
struct Sound {
    /// `None` while the mixer has not the sound.
    open: Option<(AudioTapStream, Ear)>,
    /// When it is looked for again.
    look_at: Instant,
    spectrum: Spectrum,
    /// The end of the last block, in microseconds of the media clock.
    time_us: u64,
}

/// A listener as the thread knows it.
struct Follower {
    wanted: AnalysisWanted,
    listener: Arc<dyn SoundListener>,
    bands: Bands,
    /// The highest samples since it was last told.
    peaks: [f32; 2],
    due: Instant,
    /// [`Ear::heard`] when it was last told.
    told_at: Option<u64>,
    told_silence: bool,
}

/// The thread's side.
struct Worker {
    shared: Arc<Shared>,
    began: Instant,
    transform: Transform,
    sounds: HashMap<SoundChoice, Sound>,
    followers: BTreeMap<u64, Follower>,
}

/// The first turn after `now` of what comes `per_second` times a second
/// since `began`.
fn next_turn(began: Instant, now: Instant, per_second: u8) -> Instant {
    let every = Duration::from_secs(1) / u32::from(per_second.max(1));
    let turns = now.saturating_duration_since(began).as_nanos() / every.as_nanos();
    let turns = u32::try_from(turns).unwrap_or(u32::MAX - 1);
    began + every * (turns + 1)
}

impl Worker {
    fn new(shared: Arc<Shared>) -> Self {
        Self {
            shared,
            began: Instant::now(),
            transform: Transform::new(),
            sounds: HashMap::new(),
            followers: BTreeMap::new(),
        }
    }

    fn run(mut self) {
        while self.follow() {
            let now = Instant::now();
            self.open(now);
            self.hear();
            self.tell(now);
            let due = self.followers.values().map(|follower| follower.due).min();
            let wait = due.map_or(LONGEST_SLEEP, |due| {
                due.saturating_duration_since(Instant::now())
            });
            thread::sleep(wait.min(LONGEST_SLEEP));
        }
    }

    /// Take the listeners that came and let go of those that left; `false`
    /// when none is left, and the thread ends.
    fn follow(&mut self) -> bool {
        let shared = Arc::clone(&self.shared);
        let mut state = shared.state();
        if state.listeners.is_empty() {
            state.running = false;
            return false;
        }
        let gone: Vec<u64> = (self.followers.keys().copied())
            .filter(|number| !state.listeners.contains_key(number))
            .collect();
        let gone: Vec<_> = gone.iter().map(|n| self.followers.remove(n)).collect();
        for (number, (wanted, listener)) in &state.listeners {
            if self.followers.contains_key(number) {
                continue;
            }
            let now = Instant::now();
            let follower = Follower {
                wanted: *wanted,
                listener: Arc::clone(listener),
                bands: Bands::new(wanted.bands),
                peaks: [0.0; 2],
                due: next_turn(self.began, now, wanted.per_second),
                told_at: None,
                told_silence: false,
            };
            self.followers.insert(*number, follower);
            self.sounds.entry(wanted.sound).or_insert_with(|| Sound {
                open: None,
                look_at: now,
                spectrum: Spectrum::default(),
                time_us: 0,
            });
        }
        drop(state);
        drop(gone);
        let followers = &self.followers;
        // Dropping the tap's frames closes it.
        self.sounds.retain(|sound, _| {
            let mut wanted = followers.values().map(|follower| follower.wanted.sound);
            wanted.any(|wanted| wanted == *sound)
        });
        true
    }

    /// Look for the sounds that are not open.
    fn open(&mut self, now: Instant) {
        let mut mixer = None;
        for (choice, sound) in &mut self.sounds {
            if sound.open.is_some() || now < sound.look_at {
                continue;
            }
            sound.look_at = now + LOOK_AGAIN;
            let mixer = mixer.get_or_insert_with(|| (self.shared.mixer)());
            let Some(Mixer { engine, clock }) = mixer else {
                continue;
            };
            let time = u64::try_from(clock.now().as_nanos().unwrap_or(0)).unwrap_or(0);
            sound.time_us = time / 1_000;
            if let Ok(stream) = engine.open_tap(choice.tap(), TapConfig::default()) {
                let ear = Ear::new(usize::from(stream.layout.channel_count()));
                sound.open = Some((stream, ear));
                sound.spectrum = Spectrum::default();
            }
        }
    }

    /// Take every block that came.
    fn hear(&mut self) {
        let mut samples: Vec<f32> = Vec::new();
        for (choice, sound) in &mut self.sounds {
            let Some((stream, ear)) = &mut sound.open else {
                continue;
            };
            let closed = loop {
                let block = match stream.frames.try_recv() {
                    Ok(block) => block,
                    Err(error) => break error == TryRecvError::Disconnected,
                };
                let (bytes, _) = block.frame.data.as_chunks::<4>();
                samples.clear();
                samples.extend(bytes.iter().map(|b| f32::from_le_bytes(*b)));
                let peaks = ear.hear(&samples);
                let length = u64::from(block.frame.samples_per_channel);
                let start = u64::try_from(block.capture_pts.ticks).unwrap_or(0);
                let rate = u64::from(block.frame.sample_rate.max(1));
                sound.time_us = (start + length) * 1_000_000 / rate;
                let followers = self.followers.values_mut();
                for follower in followers.filter(|one| one.wanted.sound == *choice) {
                    for (highest, peak) in follower.peaks.iter_mut().zip(peaks) {
                        *highest = highest.max(peak);
                    }
                }
            };
            if closed {
                // The engine stopped.
                sound.open = None;
            }
        }
    }

    /// Tell those whose turn it is.
    fn tell(&mut self, now: Instant) {
        for follower in self.followers.values_mut() {
            if now < follower.due {
                continue;
            }
            follower.due = next_turn(self.began, now, follower.wanted.per_second);
            if let Some(sound) = self.sounds.get_mut(&follower.wanted.sound) {
                follower.tell(sound, &mut self.transform);
            }
        }
    }
}

impl Follower {
    fn tell(&mut self, sound: &mut Sound, transform: &mut Transform) {
        let ear = sound.open.as_ref().map(|(_, ear)| ear);
        let Some(ear) = ear.filter(|ear| !ear.is_silent()) else {
            // Before a first mixer there is no time to give.
            if !self.told_silence && sound.time_us > 0 {
                self.told_silence = self.listener.heard(self.silence(sound.time_us));
            }
            self.peaks = [0.0; 2];
            return;
        };
        if self.told_at == Some(ear.heard()) {
            return;
        }
        let bands = if self.wanted.bands == 0 {
            Vec::new()
        } else {
            transform.run(ear, &mut sound.spectrum);
            self.bands.read(&sound.spectrum)
        };
        let taken = self.listener.heard(SoundHeard {
            time_us: sound.time_us,
            peak: self.peaks.map(|peak| of_full_scale(f64::from(peak))),
            rms: ear.levels(),
            bands,
            wave: ear.wave(self.wanted.wave),
        });
        if taken {
            self.told_at = Some(ear.heard());
            self.told_silence = false;
            self.peaks = [0.0; 2];
        }
    }

    fn silence(&self, time_us: u64) -> SoundHeard {
        SoundHeard {
            time_us,
            bands: vec![0; 2 * usize::from(self.wanted.bands)],
            wave: vec![32_768; usize::from(self.wanted.wave)],
            ..SoundHeard::default()
        }
    }
}

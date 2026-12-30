use std::collections::BTreeMap;
use std::sync::Mutex;

use openrecord_application::ports::plugin_sounds::PluginSoundSource;

use super::*;

/// What the pretend plugin does with a block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Does {
    Halve,
    /// Answers after the block was due.
    Late,
    Off,
    NotFinite,
}

#[derive(Debug)]
struct Pretend {
    does: Mutex<Does>,
    /// Blocks per place.
    places: Mutex<BTreeMap<u32, u32>>,
    ended: Mutex<Vec<u32>>,
    late: Mutex<u64>,
}

impl Pretend {
    fn new(does: Does) -> Arc<Self> {
        Arc::new(Self {
            does: Mutex::new(does),
            places: Mutex::default(),
            ended: Mutex::default(),
            late: Mutex::default(),
        })
    }

    fn now(&self, does: Does) {
        *self.does.lock().unwrap() = does;
    }
}

impl PluginEffects for Pretend {
    fn effects(&self) -> Vec<PluginSoundSource> {
        Vec::new()
    }

    fn process(
        &self,
        _: &PluginId,
        place: u32,
        block: EffectBlock<'_>,
        _: Duration,
    ) -> Result<(), PluginSoundRefusal> {
        *self.places.lock().unwrap().entry(place).or_default() += 1;
        match *self.does.lock().unwrap() {
            Does::Halve => {
                for sample in block.samples {
                    *sample *= 0.5;
                }
                Ok(())
            }
            Does::NotFinite => {
                block.samples.fill(f32::NAN);
                Ok(())
            }
            Does::Late => Err(PluginSoundRefusal::Behind),
            Does::Off => Err(PluginSoundRefusal::NotRunning),
        }
    }

    fn end(&self, _: &PluginId, place: u32) {
        self.ended.lock().unwrap().push(place);
    }

    fn count_late(&self, _: &PluginId, blocks: u64) {
        *self.late.lock().unwrap() += blocks;
    }
}

const SPEC: ProcessSpec = ProcessSpec {
    sample_rate: 48_000,
    channels: 2,
    max_frames: BLOCK_FRAMES,
};

fn insert(plugin: &Arc<Pretend>) -> PluginInsert {
    let id = PluginId::parse("org.example.half").unwrap();
    let mut insert = PluginInsert::new(
        PluginEffect::new(&id),
        PluginLinks {
            plugins: Arc::clone(plugin) as Arc<dyn PluginEffects>,
            ..PluginLinks::default()
        },
    );
    insert.prepare(SPEC);
    insert
}

/// Give `frames` frames of a level and get what comes out of the first
/// channel, after the time those frames last twice over: the thread of the
/// effect gets its chance on a busy computer.
fn play(insert: &mut PluginInsert, level: f32, frames: usize) -> Vec<f32> {
    let mut samples = vec![level; frames * 2];
    insert.process(&mut AudioBlockMut::new(&mut samples, 2).unwrap());
    thread::sleep(Duration::from_millis(frames as u64 / 24));
    samples.truncate(frames);
    samples
}

fn blocks(insert: &mut PluginInsert, level: f32, count: usize) -> Vec<f32> {
    (0..count)
        .flat_map(|_| play(insert, level, BLOCK_FRAMES))
        .collect()
}

/// The largest step between two samples in a row.
fn steepest(sound: &[f32]) -> f32 {
    sound
        .windows(2)
        .map(|pair| (pair[1] - pair[0]).abs())
        .fold(0.0, f32::max)
}

fn end_of(sound: &[f32]) -> f32 {
    *sound.last().unwrap()
}

#[test]
fn the_sound_comes_processed_twenty_milliseconds_later() {
    let plugin = Pretend::new(Does::Halve);
    let mut effect = insert(&plugin);
    assert_eq!(effect.latency(), 960);
    let sound = blocks(&mut effect, 1.0, 12);
    assert!(sound[..960].iter().all(|sample| *sample == 0.0));
    assert!((end_of(&sound) - 0.5).abs() < 1e-6, "{}", end_of(&sound));
}

#[test]
fn a_plugin_off_or_late_leaves_the_sound_as_it_was_at_the_same_time() {
    for does in [Does::Off, Does::Late] {
        let plugin = Pretend::new(does);
        let mut effect = insert(&plugin);
        let sound = blocks(&mut effect, 1.0, 8);
        let first = sound.iter().position(|sample| *sample != 0.0);
        assert_eq!(first, Some(LATENCY_FRAMES), "{does:?}");
        assert!(sound[LATENCY_FRAMES..]
            .iter()
            .all(|sample| (*sample - 1.0).abs() < 1e-6));
        drop(effect);
        let deadline = Instant::now() + Duration::from_secs(5);
        while plugin.ended.lock().unwrap().is_empty() && Instant::now() < deadline {
            thread::sleep(NAP);
        }
        assert_eq!(*plugin.late.lock().unwrap() > 0, does == Does::Late);
    }
}

#[test]
fn a_plugin_that_goes_and_comes_back_makes_no_click() {
    let plugin = Pretend::new(Does::Halve);
    let mut effect = insert(&plugin);
    blocks(&mut effect, 1.0, 10);
    plugin.now(Does::Off);
    let going = blocks(&mut effect, 1.0, 10);
    plugin.now(Does::Halve);
    let coming = blocks(&mut effect, 1.0, 20);
    assert!((end_of(&going) - 1.0).abs() < 1e-6);
    assert!((end_of(&coming) - 0.5).abs() < 1e-6);
    let whole: Vec<f32> = going.into_iter().chain(coming).collect();
    assert!(steepest(&whole) < 0.01, "{}", steepest(&whole));
}

#[test]
fn blocks_of_any_length_go_through() {
    let plugin = Pretend::new(Does::Halve);
    let mut effect = insert(&plugin);
    let sizes = [1, 7, 480, 333, 200, 100];
    let sound: Vec<f32> = sizes
        .iter()
        .cycle()
        .take(36)
        .flat_map(|frames| play(&mut effect, 1.0, *frames))
        .collect();
    assert!(sound[..LATENCY_FRAMES].iter().all(|sample| *sample == 0.0));
    assert!((end_of(&sound) - 0.5).abs() < 1e-6);
}

#[test]
fn what_is_no_number_is_silence() {
    let plugin = Pretend::new(Does::NotFinite);
    let mut effect = insert(&plugin);
    let sound = blocks(&mut effect, 1.0, 12);
    assert!(sound.iter().all(|sample| sample.is_finite()));
    assert_eq!(end_of(&sound), 0.0);
}

#[test]
fn starting_over_is_another_place_and_plays_nothing_of_before() {
    let plugin = Pretend::new(Does::Halve);
    let mut effect = insert(&plugin);
    blocks(&mut effect, 1.0, 6);
    effect.reset();
    let sound = blocks(&mut effect, 0.0, 8);
    assert!(sound.iter().all(|sample| *sample == 0.0));
    assert_eq!(plugin.places.lock().unwrap().len(), 2);
    assert_eq!(plugin.ended.lock().unwrap().len(), 1);
    drop(effect);
    let deadline = Instant::now() + Duration::from_secs(5);
    while plugin.ended.lock().unwrap().len() < 2 && Instant::now() < deadline {
        thread::sleep(NAP);
    }
    let ended = plugin.ended.lock().unwrap().clone();
    let given: Vec<u32> = plugin.places.lock().unwrap().keys().copied().collect();
    assert_eq!(ended, given, "each place is told to be gone");
}

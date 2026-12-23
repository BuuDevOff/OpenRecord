//! A feed on a clock that only this test moves, asking a plugin that is
//! slow by that clock: nothing here depends on how fast the machine is.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};

use openrecord_application::ports::audio::{AudioInputSink, InputPacket, PacketFlags, StreamEnd};
use openrecord_application::ports::plugin_sounds::PluginSoundSource;
use openrecord_media_core::Timestamp;

use super::*;

const MS: i64 = 1_000_000;

#[derive(Debug, Default)]
struct State {
    now_ns: i64,
    number: u64,
    /// When the plugin is done with what it was asked.
    free_ns: i64,
    /// When each block asked for and not taken is ready.
    ready: BTreeMap<u64, i64>,
    late: u32,
}

/// A plugin that makes one block after the other, and the clock it does
/// it by. Each look at either moves it on.
#[derive(Debug)]
struct Slow {
    /// How long it takes over a block.
    takes_ns: i64,
    /// It is stuck between these two times.
    stuck_ns: (i64, i64),
    /// It is turned off then, which ends the feed.
    until_ns: i64,
    state: Mutex<State>,
}

impl Slow {
    fn new(takes_ms: i64, stuck_ms: (i64, i64), until_ms: i64) -> Arc<Self> {
        Arc::new(Self {
            takes_ns: takes_ms * MS,
            stuck_ns: (stuck_ms.0 * MS, stuck_ms.1 * MS),
            until_ns: until_ms * MS,
            state: Mutex::default(),
        })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }
}

impl MediaClock for Slow {
    fn now(&self) -> Timestamp {
        let mut state = self.state();
        state.now_ns += 2 * MS;
        Timestamp::from_nanos(state.now_ns)
    }
}

impl PluginSounds for Slow {
    fn sources(&self) -> Vec<PluginSoundSource> {
        Vec::new()
    }

    fn ask(&self, _: &PluginId, _: u32) -> Result<u64, PluginSoundRefusal> {
        let mut state = self.state();
        let now = state.now_ns;
        if now >= self.until_ns {
            return Err(PluginSoundRefusal::NotRunning);
        }
        // What the plugin host lets a plugin owe.
        if state.ready.values().filter(|ready| **ready > now).count() >= 8 {
            return Err(PluginSoundRefusal::Behind);
        }
        let mut from = state.free_ns.max(now);
        if (self.stuck_ns.0..self.stuck_ns.1).contains(&from) {
            from = self.stuck_ns.1;
        }
        state.free_ns = from + self.takes_ns;
        state.number += 1;
        let (number, ready) = (state.number, state.free_ns);
        state.ready.insert(number, ready);
        Ok(number)
    }

    fn take(
        &self,
        _: &PluginId,
        number: u64,
    ) -> Result<Option<PluginSoundBlock>, PluginSoundRefusal> {
        let mut state = self.state();
        // Whoever waits for the first block looks at no clock.
        state.now_ns += MS;
        let now = state.now_ns;
        match state.ready.get(&number) {
            None => return Err(PluginSoundRefusal::NotRunning),
            Some(ready) if *ready > now => return Ok(None),
            Some(_) => {}
        }
        state.ready.retain(|asked, _| *asked > number);
        Ok(Some(PluginSoundBlock {
            sample_rate: 8_000,
            channels: 1,
            samples: vec![0.5; 160],
        }))
    }

    fn count_late(&self, _: &PluginId) {
        self.state().late += 1;
    }
}

/// Whether each block handed over had sound.
#[derive(Debug)]
struct Sink(Arc<Mutex<Vec<bool>>>);

impl AudioInputSink for Sink {
    fn on_packet(&mut self, packet: InputPacket<'_>) {
        let loud = !packet.flags.contains(PacketFlags::SILENT);
        self.0.lock().unwrap().push(loud);
    }

    fn on_stream_end(&mut self, _: StreamEnd) {}
}

/// What is heard of `plugin` until it is turned off, block by block.
fn heard(plugin: &Arc<Slow>) -> Vec<bool> {
    let id = PluginId::parse("org.example.slow").unwrap();
    let sound = FanOut::new(AudioEndpointId::new("slow"));
    sound.comes_in(format_of(&PluginSoundBlock {
        sample_rate: 8_000,
        channels: 1,
        samples: Vec::new(),
    }));
    let blocks = Arc::new(Mutex::new(Vec::new()));
    let sink = Box::new(Sink(Arc::clone(&blocks)));
    let _handle = sound.open().unwrap().start(sink).unwrap();
    let first = plugin.ask(&id, BLOCK_MS).unwrap();
    let plugins = Arc::clone(plugin) as Arc<dyn PluginSounds>;
    let ended = Feed::new(Arc::clone(&sound), id, plugins, first).run(plugin.as_ref());
    assert_eq!(ended, Err(PluginSoundRefusal::NotRunning));
    let blocks = std::mem::take(&mut *blocks.lock().unwrap());
    let silent = blocks.iter().filter(|loud| !**loud).count();
    assert_eq!(u32::try_from(silent).unwrap(), plugin.state().late);
    blocks
}

/// A plugin a little too slow is heard with holes, for as long as it
/// plays: what it owes does not keep it late for good.
#[test]
fn a_plugin_that_is_a_little_too_slow_is_heard_with_holes() {
    let heard = heard(&Slow::new(24, (0, 0), 3_000));
    assert!(heard.len() > 100, "{}", heard.len());
    for second in heard.as_chunks::<50>().0 {
        let loud = second.iter().filter(|loud| **loud).count();
        assert!((20..50).contains(&loud), "{loud} of 50: {heard:?}");
    }
}

/// One that makes its sound as fast as it plays, as one that relays a
/// live sound does, gets over a hiccup.
#[test]
fn a_plugin_as_fast_as_its_sound_gets_over_a_hiccup() {
    let heard = heard(&Slow::new(20, (500, 700), 2_000));
    let (before, after) = heard.split_at(60);
    assert!(before.contains(&false), "it was stuck: {heard:?}");
    assert!(after.len() > 20, "{heard:?}");
    assert!(after.iter().all(|loud| *loud), "{heard:?}");
}

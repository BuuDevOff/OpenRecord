//! An effect made by a plugin, in another process (ADR-0449).
//!
//! The mixing thread never waits for the plugin. It hands each block of
//! [`BLOCK_FRAMES`] frames to a thread of the effect's own, over a ring,
//! and plays it [`LEAD_BLOCKS`] blocks later, processed when it came back
//! in time and as it was otherwise. The latency is the same in both cases,
//! and while the plugin is off, stopped or not installed, so nothing moves
//! when it comes or goes. The change from one to the other makes no click:
//! the processed sound fades in over a block, and when it goes missing the
//! step to the sound as it was is worn off over one.
//!
//! The blocks are allocated by [`Effect::prepare`] and go round between
//! the two threads.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use openrecord_application::ports::audio::{NoRealtimeThreads, RealtimeClass, RealtimeThreads};
use openrecord_application::ports::plugin_effects::{EffectBlock, NoPluginEffects, PluginEffects};
use openrecord_application::ports::plugin_sounds::PluginSoundRefusal;
use openrecord_domain::audio_routing::PluginEffect;
use openrecord_domain::plugin::PluginId;
use rtrb::{Consumer, Producer, RingBuffer};
use tracing::warn;

use super::{AudioBlockMut, Effect, ProcessSpec};
use crate::config::BLOCK_FRAMES;

/// Blocks a sound waits for its plugin: 20 ms.
pub const LEAD_BLOCKS: usize = 2;

/// The latency of the effect, in frames.
pub const LATENCY_FRAMES: usize = LEAD_BLOCKS * BLOCK_FRAMES;

/// Blocks that go round. More than wait at once, so a thread that was
/// late for a moment finds what came meanwhile.
const POOL: usize = 8;

/// The loudest sample kept, +12 dB above full scale (ADR-0342).
const LOUDEST: f32 = 4.0;

/// How long the thread waits for an answer: a block is due no later.
const PATIENCE: Duration = Duration::from_millis(18);

/// How long after a block the next is looked for, a little before it is
/// due to come.
const REST: Duration = Duration::from_millis(8);

/// How often it is looked for then.
const NAP: Duration = Duration::from_millis(1);

/// How long the thread rests after a block while the plugin does not run.
const IDLE_NAP: Duration = Duration::from_millis(20);

/// How long without a block before the thread sleeps until the next one:
/// the effect is bypassed, or nothing is mixed. It then wakes for nothing.
const IDLE_AFTER: Duration = Duration::from_millis(200);

/// Numbers the places plugins are used at, over the whole run.
static PLACES: AtomicU32 = AtomicU32::new(1);

/// How the effects plugins make reach them.
#[derive(Debug, Clone)]
pub struct PluginLinks {
    /// The plugins.
    pub plugins: Arc<dyn PluginEffects>,
    /// What raises the thread between the mixer and a plugin.
    pub realtime: Arc<dyn RealtimeThreads>,
}

impl Default for PluginLinks {
    /// No plugin runs.
    fn default() -> Self {
        Self {
            plugins: NoPluginEffects::shared(),
            realtime: Arc::new(NoRealtimeThreads),
        }
    }
}

#[derive(Debug)]
struct Block {
    seq: u64,
    /// Changes when the effect starts over: a new place for the plugin.
    epoch: u32,
    processed: bool,
    /// Interleaved.
    samples: Box<[f32]>,
}

/// What both threads look at.
#[derive(Debug, Default)]
struct Shared {
    /// The plugin took the last block it was given.
    running: AtomicBool,
    /// Blocks not back when they were due, not told yet.
    late: AtomicU32,
    /// How many times the thread looked for a block.
    #[cfg(test)]
    looks: AtomicU32,
}

/// The mixing thread's ends.
#[derive(Debug)]
struct Link {
    out: Producer<Block>,
    back: Consumer<Block>,
    shared: Arc<Shared>,
    /// The thread of the effect, woken when a block is handed over and
    /// when this end goes.
    worker: thread::Thread,
}

impl Link {
    /// Let go of both ends, then wake the thread so that it sees it.
    fn end(self) {
        let Self {
            out, back, worker, ..
        } = self;
        drop((out, back));
        worker.unpark();
    }
}

/// What is heard during a block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Heard {
    /// The sound as it was.
    Dry,
    /// The processed sound.
    Wet,
    /// The processed sound, fading in.
    FadingIn,
    /// The sound as it was, the step to it wearing off.
    Leaving,
}

/// The effect of one plugin at one place.
#[derive(Debug)]
pub struct PluginInsert {
    plugin: PluginEffect,
    links: PluginLinks,
    link: Option<Link>,
    channels: usize,
    /// Planar delay lines, [`LATENCY_FRAMES`] per channel.
    line: Vec<f32>,
    line_at: usize,
    /// Frames of the current block already seen.
    filled: usize,
    seq: u64,
    /// The first block since the effect started over.
    first: u64,
    epoch: u32,
    /// The block being filled.
    filling: Option<Block>,
    /// The processed block being played.
    playing: Option<Block>,
    /// Blocks that came back before they were due.
    ready: Vec<Block>,
    free: Vec<Block>,
    heard: Heard,
    /// The last frame given out.
    last: Vec<f32>,
    /// The step from the processed sound to the sound as it was.
    step: Vec<f32>,
}

impl PluginInsert {
    /// The effect of `plugin`, reached through `links`. It passes its
    /// input through until [`Effect::prepare`].
    #[must_use]
    pub fn new(plugin: PluginEffect, links: PluginLinks) -> Self {
        Self {
            plugin,
            links,
            link: None,
            channels: 0,
            line: Vec::new(),
            line_at: 0,
            filled: 0,
            seq: 0,
            first: 0,
            epoch: 0,
            filling: None,
            playing: None,
            ready: Vec::new(),
            free: Vec::new(),
            heard: Heard::Dry,
            last: Vec::new(),
            step: Vec::new(),
        }
    }

    fn connect(&self, spec: ProcessSpec) -> Option<Link> {
        let channels = u8::try_from(spec.channels).ok()?;
        let plugin = self.plugin.plugin()?;
        let (out, given) = RingBuffer::new(POOL);
        let (give_back, back) = RingBuffer::new(POOL);
        let shared = Arc::new(Shared::default());
        let realtime = Arc::clone(&self.links.realtime);
        let worker = Worker {
            plugin,
            plugins: Arc::clone(&self.links.plugins),
            sample_rate: spec.sample_rate,
            channels,
            shared: Arc::clone(&shared),
            place: None,
        };
        let started = thread::Builder::new()
            .name("openrecord-audio-plugin-effect".into())
            .spawn(move || {
                let _raised = realtime.promote_current_thread(RealtimeClass::Audio);
                worker.run(given, give_back);
            });
        match started {
            Ok(started) => Some(Link {
                out,
                back,
                shared,
                worker: started.thread().clone(),
            }),
            Err(error) => {
                warn!(kind = %error.kind(), "the thread of a plugin effect did not start");
                None
            }
        }
    }

    /// Free `block`. The list never grows: it holds the whole pool.
    fn recycle(free: &mut Vec<Block>, block: Option<Block>) {
        if let Some(block) = block {
            free.push(block);
        }
    }

    /// At the first frame of a block: find what is due, and what to fill.
    fn begin(&mut self) {
        Self::recycle(&mut self.free, self.playing.take());
        let was_wet = matches!(self.heard, Heard::Wet | Heard::FadingIn);
        let due = self
            .seq
            .checked_sub(LEAD_BLOCKS as u64)
            .filter(|due| *due >= self.first);
        if let Some(link) = &mut self.link {
            while let Ok(block) = link.back.pop() {
                self.ready.push(block);
            }
            let mut at = 0;
            while let Some(block) = self.ready.get(at) {
                if due.is_some_and(|due| block.seq > due)
                    || (due.is_none() && block.seq >= self.first)
                {
                    at += 1;
                    continue;
                }
                let block = self.ready.swap_remove(at);
                if Some(block.seq) == due && block.processed {
                    self.playing = Some(block);
                } else {
                    self.free.push(block);
                }
            }
            if due.is_some()
                && self.playing.is_none()
                && link.shared.running.load(Ordering::Relaxed)
            {
                link.shared.late.fetch_add(1, Ordering::Relaxed);
            }
        }
        self.heard = match (was_wet, self.playing.is_some()) {
            (true, true) => Heard::Wet,
            (false, true) => Heard::FadingIn,
            (true, false) => Heard::Leaving,
            (false, false) => Heard::Dry,
        };
        if self.heard == Heard::Leaving {
            for (c, step) in self.step.iter_mut().enumerate() {
                *step = self.last[c] - self.line[c * LATENCY_FRAMES + self.line_at];
            }
        }
        self.filling = self.free.pop().map(|mut block| {
            block.seq = self.seq;
            block.epoch = self.epoch;
            block.processed = false;
            block
        });
    }

    /// After the last frame of a block: hand it over.
    fn finish(&mut self) {
        self.filled = 0;
        self.seq += 1;
        if let (Some(link), Some(block)) = (&mut self.link, self.filling.take()) {
            // The ring holds the whole pool: it is never full.
            if let Err(rtrb::PushError::Full(block)) = link.out.push(block) {
                self.free.push(block);
            }
            // No system call unless the thread sleeps until a block comes.
            link.worker.unpark();
        }
    }
}

impl Effect for PluginInsert {
    fn prepare(&mut self, spec: ProcessSpec) {
        self.channels = spec.channels;
        self.line = vec![0.0; spec.channels * LATENCY_FRAMES];
        self.last = vec![0.0; spec.channels];
        self.step = vec![0.0; spec.channels];
        self.ready = Vec::with_capacity(POOL);
        self.free = (0..POOL)
            .map(|_| Block {
                seq: 0,
                epoch: 0,
                processed: false,
                samples: vec![0.0; spec.channels * BLOCK_FRAMES].into(),
            })
            .collect();
        self.filling = None;
        self.playing = None;
        if let Some(link) = self.link.take() {
            link.end();
        }
        self.link = self.connect(spec);
        self.reset();
    }

    fn reset(&mut self) {
        self.line.fill(0.0);
        self.line_at = 0;
        self.last.fill(0.0);
        self.heard = Heard::Dry;
        self.filled = 0;
        Self::recycle(&mut self.free, self.filling.take());
        Self::recycle(&mut self.free, self.playing.take());
        // What the plugin still holds is of before.
        self.seq += 1;
        self.first = self.seq;
        self.epoch = self.epoch.wrapping_add(1);
    }

    fn latency(&self) -> usize {
        LATENCY_FRAMES
    }

    fn process(&mut self, block: &mut AudioBlockMut<'_>) {
        if self.line.is_empty() {
            return;
        }
        let channels = self.channels.min(block.channels());
        let width = self.channels;
        let mut done = 0;
        while done < block.frames() {
            if self.filled == 0 {
                self.begin();
            }
            let frames = (BLOCK_FRAMES - self.filled).min(block.frames() - done);
            for c in 0..channels {
                let line = &mut self.line[c * LATENCY_FRAMES..(c + 1) * LATENCY_FRAMES];
                let samples = &mut block.channel_mut(c)[done..done + frames];
                for (n, sample) in samples.iter_mut().enumerate() {
                    let at = self.filled + n;
                    let dry = std::mem::replace(&mut line[self.line_at + n], *sample);
                    if let Some(filling) = &mut self.filling {
                        filling.samples[at * width + c] = *sample;
                    }
                    let wet = self
                        .playing
                        .as_ref()
                        .map_or(dry, |playing| playing.samples[at * width + c]);
                    let along = at as f32 / BLOCK_FRAMES as f32;
                    *sample = match self.heard {
                        Heard::Dry | Heard::Wet => wet,
                        Heard::FadingIn => dry + (wet - dry) * along,
                        Heard::Leaving => dry + self.step[c] * (1.0 - along),
                    };
                }
                if let Some(last) = samples.last() {
                    self.last[c] = *last;
                }
            }
            // A block never crosses the end of the line: the line is a
            // whole number of them.
            self.line_at = (self.line_at + frames) % LATENCY_FRAMES;
            self.filled += frames;
            done += frames;
            if self.filled == BLOCK_FRAMES {
                self.finish();
            }
        }
    }
}

impl Drop for PluginInsert {
    fn drop(&mut self) {
        if let Some(link) = self.link.take() {
            link.end();
        }
    }
}

/// The thread between the mixer and the plugin.
struct Worker {
    plugin: PluginId,
    plugins: Arc<dyn PluginEffects>,
    sample_rate: u32,
    channels: u8,
    shared: Arc<Shared>,
    /// The place the plugin was last given sound for, and its epoch.
    place: Option<(u32, u32)>,
}

impl Worker {
    fn run(mut self, mut given: Consumer<Block>, mut back: Producer<Block>) {
        let mut last = Instant::now();
        loop {
            // Read first: what was pushed before the end is seen then.
            let over = given.is_abandoned();
            #[cfg(test)]
            self.shared.looks.fetch_add(1, Ordering::Relaxed);
            match given.pop() {
                Ok(mut block) => {
                    last = Instant::now();
                    // Too late already: the next ones can still come in time.
                    let waiting = given.slots();
                    if !over && waiting < LEAD_BLOCKS {
                        self.process(&mut block);
                    }
                    let _ = back.push(block);
                    if waiting == 0 {
                        self.tell();
                        let idle = !self.shared.running.load(Ordering::Relaxed);
                        let rest = if idle { IDLE_NAP } else { REST };
                        thread::sleep(rest.saturating_sub(last.elapsed()));
                    }
                }
                Err(_) if over => break,
                Err(_) if last.elapsed() > IDLE_AFTER => {
                    // Until a block is handed over or the effect goes: both
                    // wake this thread. Woken for nothing, it looks again.
                    thread::park();
                }
                Err(_) => thread::sleep(NAP),
            }
        }
        self.tell();
        self.leave();
    }

    fn process(&mut self, block: &mut Block) {
        let place = match self.place {
            Some((place, epoch)) if epoch == block.epoch => place,
            _ => {
                self.leave();
                let place = PLACES.fetch_add(1, Ordering::Relaxed);
                self.place = Some((place, block.epoch));
                place
            }
        };
        let done = self.plugins.process(
            &self.plugin,
            place,
            EffectBlock {
                sample_rate: self.sample_rate,
                channels: self.channels,
                samples: &mut block.samples,
            },
            PATIENCE,
        );
        let running = done != Err(PluginSoundRefusal::NotRunning);
        self.shared.running.store(running, Ordering::Relaxed);
        block.processed = done.is_ok();
        if block.processed {
            for sample in &mut block.samples {
                *sample = if sample.is_finite() {
                    sample.clamp(-LOUDEST, LOUDEST)
                } else {
                    0.0
                };
            }
        }
    }

    fn leave(&mut self) {
        if let Some((place, _)) = self.place.take() {
            self.plugins.end(&self.plugin, place);
        }
    }

    /// Tell how many blocks were late since the last time.
    fn tell(&self) {
        let late = self.shared.late.swap(0, Ordering::Relaxed);
        if late > 0 {
            self.plugins.count_late(&self.plugin, u64::from(late));
        }
    }
}

#[cfg(test)]
#[path = "plugin_tests.rs"]
mod tests;

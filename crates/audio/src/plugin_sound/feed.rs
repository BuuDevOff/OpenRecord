//! The thread that asks one plugin for its sound and hands it over in
//! time (ADR-0342).
//!
//! It asks [`LEAD_BLOCKS`] blocks of [`BLOCK_MS`] ahead. The first one
//! given fixes the format. From then on a block is due every
//! [`BLOCK_MS`] on the media clock: it is handed to the engine when it is
//! there, and silence is in its place when it is not, counted, so a late
//! plugin never holds anything back. What comes too late is dropped: the
//! sound goes on where it would have been. Until it has come nothing more
//! is asked: a block that waits behind what the plugin owes would be late
//! too, and so would every one after it, for as long as the plugin plays.
//!
//! The feed ends when the plugin does, or gives another format; the
//! engine then finds the endpoint gone and asks for it again.

use std::collections::VecDeque;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use openrecord_application::ports::audio::{
    AudioDeviceError, AudioEndpointId, SampleEncoding, StreamFormat,
};
use openrecord_application::ports::plugin_sounds::{
    PluginSoundBlock, PluginSoundRefusal, PluginSounds,
};
use openrecord_domain::plugin::PluginId;
use openrecord_media_core::MediaClock;

use super::BACKEND;
use crate::control::now_ns;
use crate::fan_out::{FanOut, Piece};

/// Milliseconds of sound asked for at a time.
pub const BLOCK_MS: u32 = 20;

/// Blocks asked for ahead: 80 ms, more than one call into a plugin may
/// take by default (50 ms).
pub const LEAD_BLOCKS: usize = 4;

const BLOCK_NS: i64 = BLOCK_MS as i64 * 1_000_000;

/// A feed this far behind the media clock (a suspended system, a
/// debugger) goes on from the present instead of catching up.
const MAX_BEHIND_NS: i64 = 500_000_000;

/// Longest sleep, so a stop and the first block are seen quickly.
const NAP: Duration = Duration::from_millis(5);

/// Ask `plugin` for its sound, on a thread of its own: this returns at
/// once.
///
/// # Errors
///
/// [`AudioDeviceError::NotFound`] when the plugin does not run: nothing
/// is started then.
pub fn start(
    endpoint: AudioEndpointId,
    plugin: PluginId,
    plugins: Arc<dyn PluginSounds>,
    clock: Arc<dyn MediaClock>,
) -> Result<Arc<FanOut>, AudioDeviceError> {
    let first = plugins
        .ask(&plugin, BLOCK_MS)
        .map_err(|_| AudioDeviceError::NotFound)?;
    let sound = FanOut::new(endpoint);
    let own = Arc::clone(&sound);
    thread::Builder::new()
        .name("openrecord-audio-plugin".into())
        .spawn(move || {
            let mut feed = Feed::new(Arc::clone(&own), plugin, plugins, first);
            // Why it ended is the plugin host's to say.
            let _ = feed.run(clock.as_ref());
            own.end();
        })
        .map_err(|error| AudioDeviceError::Backend {
            backend: BACKEND,
            message: format!("the thread did not start: {}", error.kind()),
        })?;
    Ok(sound)
}

struct Feed {
    sound: Arc<FanOut>,
    plugin: PluginId,
    plugins: Arc<dyn PluginSounds>,
    /// The blocks to come, the next one first; `None` for one that was not
    /// asked for, because the plugin is that far behind.
    asked: VecDeque<Option<u64>>,
    /// The last block that was late, until it comes.
    owed: Option<u64>,
}

impl Feed {
    /// One that asked for its `first` block.
    fn new(
        sound: Arc<FanOut>,
        plugin: PluginId,
        plugins: Arc<dyn PluginSounds>,
        first: u64,
    ) -> Self {
        Self {
            sound,
            plugin,
            plugins,
            asked: VecDeque::from([Some(first)]),
            owed: None,
        }
    }

    fn run(&mut self, clock: &dyn MediaClock) -> Result<(), PluginSoundRefusal> {
        let Some(first) = self.first()? else {
            return Ok(());
        };
        let format = format_of(&first);
        let frames = first.sample_rate * BLOCK_MS / 1_000;
        self.sound.comes_in(format);
        let mut next = Some(first);
        let mut position = 0;
        let mut due = now_ns(clock);
        while self.sound.wanted() {
            let now = now_ns(clock);
            if now < due {
                let left = Duration::from_nanos(due.abs_diff(now));
                thread::sleep(left.min(NAP));
                continue;
            }
            if now - due > MAX_BEHIND_NS {
                due = now;
            }
            let block = match next.take() {
                Some(block) => Some(block),
                None => self.due()?,
            };
            if block.as_ref().is_some_and(|b| {
                (b.sample_rate, u16::from(b.channels)) != (format.sample_rate, format.channels)
            }) {
                break;
            }
            self.sound.deliver(Piece {
                samples: block.as_ref().map_or(&[], |block| &block.samples),
                frames,
                position,
                // Made, not captured: it starts to sound as it is handed
                // over, which leaves the engine its whole latency.
                capture_ns: due,
            });
            position += u64::from(frames);
            due += BLOCK_NS;
            self.ask_ahead()?;
        }
        Ok(())
    }

    /// The first block, however long the plugin takes over it: the host
    /// stops one that does not answer. `None` when it is not wanted any
    /// more.
    fn first(&mut self) -> Result<Option<PluginSoundBlock>, PluginSoundRefusal> {
        self.ask_ahead()?;
        let first = self.asked.pop_front().flatten();
        while let (Some(number), true) = (first, self.sound.wanted()) {
            if let Some(block) = self.plugins.take(&self.plugin, number)? {
                self.ask_ahead()?;
                return Ok(Some(block));
            }
            thread::sleep(NAP);
        }
        Ok(None)
    }

    /// The block due now; `None`, counted, when it is not there.
    fn due(&mut self) -> Result<Option<PluginSoundBlock>, PluginSoundRefusal> {
        if let Some(number) = self.asked.pop_front().flatten() {
            let block = self.plugins.take(&self.plugin, number)?;
            // Taking it forgot those before it.
            self.owed = block.is_none().then_some(number);
            if block.is_some() {
                return Ok(block);
            }
        }
        self.plugins.count_late(&self.plugin);
        Ok(None)
    }

    /// Whether the plugin still owes a block that was late. Once it has
    /// come it is dropped.
    fn owes(&mut self) -> Result<bool, PluginSoundRefusal> {
        if let Some(number) = self.owed {
            if self.plugins.take(&self.plugin, number)?.is_some() {
                self.owed = None;
            }
        }
        Ok(self.owed.is_some())
    }

    /// Ask until [`LEAD_BLOCKS`] are to come, but for nothing while the
    /// plugin owes one.
    fn ask_ahead(&mut self) -> Result<(), PluginSoundRefusal> {
        while self.asked.len() < LEAD_BLOCKS {
            let next = if self.owes()? {
                None
            } else {
                match self.plugins.ask(&self.plugin, BLOCK_MS) {
                    Ok(number) => Some(number),
                    Err(PluginSoundRefusal::Behind) => None,
                    Err(refusal) => return Err(refusal),
                }
            };
            self.asked.push_back(next);
        }
        Ok(())
    }
}

fn format_of(block: &PluginSoundBlock) -> StreamFormat {
    StreamFormat {
        sample_rate: block.sample_rate,
        channels: u16::from(block.channels),
        channel_mask: 0,
        encoding: SampleEncoding::Float32,
        buffer_frames: block.sample_rate / 10,
        device_period: Duration::from_millis(u64::from(BLOCK_MS)),
    }
}

#[cfg(test)]
#[path = "feed_tests.rs"]
mod tests;

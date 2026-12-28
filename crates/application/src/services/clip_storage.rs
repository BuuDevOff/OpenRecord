//! Where the content of clips waits (`TASK.md` 18.2c, ADR-0404): memory
//! under the user's cap, or a file on the disk for long lengths. The file is
//! the ring of Instant Delay, sized for the clips: it is made when clips
//! start, never grows past [`MAX_VIDEO_KBPS`] for the longest replay, and
//! goes with the last reader. When the disk refuses, memory takes over and
//! says why.

use std::sync::{Arc, Mutex, PoisonError};

use openrecord_domain::stream::delay::StreamDelay;
use tracing::warn;

use crate::ports::encoding::VideoCodec;
use crate::ports::packet_store::{
    DelaySizing, DelayStorage, MediumError, PacketMedium, PacketMediumSource, ReplayNeed,
    StoreNeeds,
};
use crate::services::live::delay::AUDIO_KBPS;
use crate::services::packet_store::MemoryMedium;

/// The highest video rate a file is made for, in kilobits per second: 22 GB
/// for the longest replay.
pub const MAX_VIDEO_KBPS: u32 = 150_000;

/// Why clips are in memory when nothing more precise is known.
pub const CLIPS_DISK_FAILED: &str = "The file of the clips could not be made: they stay in memory.";

/// The rate a video of `width` by `height` at `frames_per_second` is first
/// expected to take when its encoder keeps a quality, in kilobits per
/// second: a fifth of a bit per pixel in H.264 and an eighth in the later
/// codecs, a busy game at the usual quality. The file is made larger when
/// this turns out too low.
#[must_use]
pub fn guessed_kbps(codec: VideoCodec, width: u32, height: u32, frames_per_second: u32) -> u32 {
    let pixels = u64::from(width) * u64::from(height) * u64::from(frames_per_second);
    let bits = match codec {
        VideoCodec::H264 => pixels / 5,
        _ => pixels / 8,
    };
    u32::try_from(bits / 1000)
        .unwrap_or(u32::MAX)
        .clamp(1_000, MAX_VIDEO_KBPS)
}

/// Media for a replay buffer that is the store's only holder: the clips'
/// file of a storage, or memory.
#[derive(Debug)]
pub struct ReplayMedia {
    storage: Arc<dyn DelayStorage>,
    /// Why the last one asked on the disk is in memory.
    refused: Mutex<Option<String>>,
}

impl ReplayMedia {
    /// Media whose files `storage` makes.
    #[must_use]
    pub fn new(storage: Arc<dyn DelayStorage>) -> Self {
        Self {
            storage,
            refused: Mutex::new(None),
        }
    }

    fn say(&self, refused: Option<String>) {
        *self.refused.lock().unwrap_or_else(PoisonError::into_inner) = refused;
    }

    /// The content waits on a delay's storage now.
    pub(crate) fn on_delay(&self) {
        self.say(None);
    }

    /// A medium for `need`.
    pub(crate) fn medium(&self, need: &ReplayNeed) -> Result<Box<dyn PacketMedium>, MediumError> {
        let Some(disk) = need.disk else {
            self.say(None);
            return Ok(memory(need));
        };
        let seconds = need.seconds.min(StreamDelay::MAX_SECONDS);
        let opened = self.storage.open_clips(&DelaySizing {
            delay: StreamDelay::from_seconds(seconds).unwrap_or(StreamDelay::MAX),
            video_kbps: disk.video_kbps.min(MAX_VIDEO_KBPS),
            audio_kbps: AUDIO_KBPS.saturating_add(need.extra_kbps),
            frames_per_second: disk.frames_per_second,
        });
        match opened {
            Ok(medium) => {
                self.say(None);
                Ok(medium)
            }
            Err(error) if !disk.or_memory => Err(error),
            Err(error) => {
                warn!(%error, "the clips stay in memory");
                self.say(Some(match error {
                    MediumError::Failed(why) => why,
                    MediumError::TooLong { .. } => CLIPS_DISK_FAILED.to_owned(),
                }));
                Ok(memory(need))
            }
        }
    }
}

fn memory(need: &ReplayNeed) -> Box<dyn PacketMedium> {
    Box::new(MemoryMedium::new(need.max_bytes.max(1)))
}

/// For a canvas that is clipped and never delayed.
impl PacketMediumSource for ReplayMedia {
    fn open(&self) -> Result<Box<dyn PacketMedium>, MediumError> {
        Err(MediumError::Failed(CLIPS_DISK_FAILED.to_owned()))
    }

    fn open_for(&self, needs: &StoreNeeds) -> Result<Box<dyn PacketMedium>, MediumError> {
        match &needs.replay {
            Some(need) => self.medium(need),
            None => self.open(),
        }
    }

    fn replay_in_memory(&self) -> Option<String> {
        self.refused
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

#[cfg(test)]
mod tests;

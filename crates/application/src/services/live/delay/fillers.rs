//! What the delayed lanes of a stream play beside the delayed content
//! (`TASK.md` 17.6b, 17.6c, 17.7; ADR-0301): the emergency slate, the clip
//! the user chose, the choice of replays and skips, and content played at
//! another speed.
//!
//! When a stream starts delayed, [`prepare`] encodes the user's clip with a
//! second session of the stream's own encoders, on a thread of its own
//! ([`CLIPS_THREAD`]) that ends with it; the slate comes from the program
//! ([`super::SlateSource`]). Each lane sees a clip once it is there
//! ([`PreparedClips`]) and does without it until then: a delay starts at
//! once, and a stream whose encoder cannot open twice plays without one.

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use openrecord_media_core::VideoFrame;
use tracing::{error, info, warn};

use super::SchedulerThreads;
use crate::ports::decoding::{AudioDecoding, VideoDecoding};
use crate::ports::preferences::{DelayEffectsPreferences, DelayFiller};
use crate::services::delay_cinema::retimer::Retiming;
use crate::services::delay_cinema::run::Cinema;
use crate::services::delay_cinema::Speed;
use crate::services::delay_controller::{ControllerSettings, DelayDirector};
use crate::services::delay_fillers::FillerMedia;
use crate::services::delay_flashback::director::{DelayMarks, StoreDirector};
use crate::services::delay_flashback::select::FlashbackRules;
use crate::services::delay_flashback::skip::SkipKinds;
use crate::services::delay_protection::clip::{encode_clip, ClipEncoders, ClipMedia};
use crate::services::delay_protection::slate::EmergencySlate;
use crate::services::packet_store::{Epoch, PacketStore};

/// Name of the thread that encodes the clip that fills a delay, which runs
/// only until it is made.
pub const CLIPS_THREAD: &str = "openrecord-delay-clips";

/// Why a clip stops being made.
const STREAM_ENDED: &str = "the stream ended";

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // Every critical section leaves a valid value before anything that
    // can panic.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The clips prepared for a stream so far. Clones share them.
#[derive(Clone, Default)]
pub struct PreparedClips(Arc<Slots>);

#[derive(Default)]
struct Slots {
    slate: Mutex<Option<Arc<EmergencySlate>>>,
    filler: Mutex<Option<Arc<EmergencySlate>>>,
}

impl fmt::Debug for PreparedClips {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PreparedClips")
            .field("slate", &self.slate().is_some())
            .field("filler", &self.filler().is_some())
            .finish()
    }
}

impl PreparedClips {
    /// The emergency slate, once it is prepared.
    #[must_use]
    pub fn slate(&self) -> Option<Arc<EmergencySlate>> {
        lock(&self.0.slate).clone()
    }

    /// The clip the user chose, once it is prepared.
    #[must_use]
    pub fn filler(&self) -> Option<Arc<EmergencySlate>> {
        lock(&self.0.filler).clone()
    }

    /// Whether nothing is prepared.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.slate().is_none() && self.filler().is_none()
    }

    /// The slate is `slate`.
    pub fn set_slate(&self, slate: Arc<EmergencySlate>) {
        *lock(&self.0.slate) = Some(slate);
    }

    /// The user's clip is `filler`.
    pub fn set_filler(&self, filler: Arc<EmergencySlate>) {
        *lock(&self.0.filler) = Some(filler);
    }
}

/// What the lanes of a stream play beside the delayed content.
#[derive(Debug, Clone, Default)]
pub struct LaneEffects {
    /// The slate and the user's clip.
    pub clips: PreparedClips,
    /// Plays content at another speed, when the effects ask for it.
    pub cinema: Option<Arc<Cinema>>,
    /// The user's marks.
    pub marks: DelayMarks,
    /// What the user chose, within the profile
    /// ([`DelayEffectsPreferences::within`]).
    pub chosen: Option<DelayEffectsPreferences>,
    /// A fault stops the output rather than filling until the delayed
    /// content can go on.
    pub stop_on_fault: bool,
}

impl LaneEffects {
    /// The effects chosen.
    fn chosen(&self) -> DelayEffectsPreferences {
        // Without a choice the controller plays as it always did.
        self.chosen.clone().unwrap_or(DelayEffectsPreferences {
            smart_replays: false,
            skip_marked: false,
            ..DelayEffectsPreferences::DEFAULT
        })
    }

    /// The controller's settings for them.
    #[must_use]
    pub fn settings(&self) -> ControllerSettings {
        let chosen = self.chosen();
        ControllerSettings {
            replay: chosen.replay_speed().map(|speed| Retiming {
                speed,
                marked: chosen.replay_sign,
            }),
            catch_up: chosen
                .catch_up_speed()
                .filter(|speed| *speed > Speed::NORMAL),
            stop_on_fault: self.stop_on_fault,
            ..ControllerSettings::DEFAULT
        }
    }

    /// The director of one destination over `store`.
    #[must_use]
    pub fn director(&self, store: &PacketStore) -> Box<dyn DelayDirector<Epoch>> {
        let chosen = self.chosen();
        let rules = chosen.smart_replays.then_some(FlashbackRules {
            max_plays: chosen.max_replays,
            broadcast_only: chosen.broadcast_only,
            compose_marker: chosen.replay_sign,
            ..FlashbackRules::DEFAULT
        });
        let skips = if chosen.skip_marked {
            SkipKinds::ALL
        } else {
            SkipKinds::NONE
        };
        Box::new(StoreDirector::new(
            store.clone(),
            self.marks.clone(),
            rules,
            skips,
        ))
    }
}

/// What the app gives Instant Delay to make these with; without one of them
/// what needs it is left out.
#[derive(Debug, Clone, Default)]
pub struct EffectPorts {
    /// Reads and draws the user's clip.
    pub media: Option<FillerMedia>,
    /// Decodes the stream's video.
    pub video: Option<Arc<dyn VideoDecoding>>,
    /// Decodes the stream's audio.
    pub audio: Option<Arc<dyn AudioDecoding>>,
}

/// The clips of a stream being prepared; dropping it stops them and waits
/// for the thread.
#[derive(Debug)]
pub struct Preparing {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Preparing {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            if thread.join().is_err() {
                error!("the thread preparing the delay's clip panicked");
            }
        }
    }
}

/// Encode `filler` through `media` with `encoders` into `clips`, on a
/// thread of `threads`. `None` when there is nothing to encode or it did not
/// start: the stream goes on without the clip.
pub fn prepare(
    encoders: ClipEncoders,
    filler: DelayFiller,
    media: Option<FillerMedia>,
    clips: PreparedClips,
    threads: &dyn SchedulerThreads,
) -> Option<Preparing> {
    if filler == DelayFiller::Replay {
        return None;
    }
    let Some(media) = media else {
        warn!("nothing here can read what was chosen to fill the delay");
        return None;
    };
    let stop = Arc::new(AtomicBool::new(false));
    let work = {
        let stop = Arc::clone(&stop);
        move || match encode_filler(&encoders, &filler, &media, &stop) {
            Ok(clip) => {
                clips.set_filler(Arc::new(clip));
                info!("what fills the delay is ready");
            }
            Err(reason) => warn!(%reason, "what was chosen to fill the delay is not played"),
        }
    };
    let thread = threads
        .spawn_named(CLIPS_THREAD, Box::new(work))
        .inspect_err(|error| warn!(%error, "the clip that fills the delay is not prepared"))
        .ok()?;
    Some(Preparing {
        stop,
        thread: Some(thread),
    })
}

fn encode_filler(
    encoders: &ClipEncoders,
    filler: &DelayFiller,
    media: &FillerMedia,
    stop: &Arc<AtomicBool>,
) -> Result<EmergencySlate, String> {
    let opened = media
        .open(filler, encoders.video_config())?
        .ok_or_else(|| "nothing was chosen".to_owned())?;
    let studio = encoders.open().map_err(|error| error.to_string())?;
    let mut media = Stoppable {
        media: opened.media,
        stop,
    };
    encode_clip(studio, &mut media, opened.frames).map_err(|error| error.to_string())
}

/// Media that ends when the stream does.
struct Stoppable<'a> {
    media: Box<dyn ClipMedia>,
    stop: &'a AtomicBool,
}

impl ClipMedia for Stoppable<'_> {
    fn picture(&mut self, index: u32) -> Result<Option<VideoFrame>, String> {
        if self.stop.load(Ordering::Acquire) {
            return Err(STREAM_ENDED.to_owned());
        }
        // Encoding is not hurried while live: the game comes first.
        std::thread::sleep(Duration::from_millis(1));
        self.media.picture(index)
    }

    fn sound(&mut self, from: u64, rate: u32, channels: u8, out: &mut [f32]) -> Result<(), String> {
        self.media.sound(from, rate, channels, out)
    }
}

#[cfg(test)]
mod tests;

//! What the runtime tells its plugins of the rest of the computer: what it
//! plays (ADR-0460) and the scenes (ADR-0462).
//!
//! The thread that polls the plugins looks here at each poll, so there is
//! no other thread, and nothing is watched unless a plugin that may know
//! it runs. Changes between two polls are told as one.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use openrecord_application::ports::media_sessions::{
    MediaSessionError, MediaSessions, MediaWatch, NoMediaSessions, NowPlaying,
};
use openrecord_application::ports::scene_names::SceneNames;
use openrecord_application::services::plugin_actions::PluginActions;

use crate::host::PackageHost;
use crate::media::PluginMedia;

/// How long after the system failed it is asked again.
const AGAIN: Duration = Duration::from_secs(30);

/// Where the runtime finds what it tells, and where the actions of the
/// plugins go.
#[derive(Debug, Clone)]
pub struct Sources {
    /// What the user can ask of the plugins.
    pub actions: Arc<PluginActions>,
    /// What the computer plays.
    pub sessions: Arc<dyn MediaSessions>,
    /// The scenes; `None` where there are none.
    pub scenes: Option<Arc<dyn SceneNames>>,
}

impl Default for Sources {
    fn default() -> Self {
        Self {
            actions: Arc::default(),
            sessions: Arc::new(NoMediaSessions),
            scenes: None,
        }
    }
}

/// What the watch told last, and how many times it did.
#[derive(Debug, Default)]
struct Heard {
    times: u64,
    playing: Option<NowPlaying>,
}

/// Which plugins were told, and what.
type Told<T> = Option<(T, Vec<usize>)>;

/// The feeds of one polling thread.
#[derive(Debug, Default)]
pub(super) struct Feeds {
    sources: Sources,
    watch: Option<MediaWatch>,
    heard: Arc<Mutex<Heard>>,
    /// Not watched before this, after a failure.
    again_at: Option<Instant>,
    /// This system tells nothing: not asked again.
    unavailable: bool,
    played: Told<u64>,
    scenes: Told<(u64, u64)>,
}

/// Each of `media`, told apart by its place in memory: the host keeps them.
fn places(media: &[Arc<PluginMedia>]) -> Vec<usize> {
    let place = |one: &Arc<PluginMedia>| Arc::as_ptr(one).addr();
    media.iter().map(place).collect()
}

impl Feeds {
    pub(super) fn new(sources: Sources) -> Self {
        Self {
            sources,
            ..Self::default()
        }
    }

    /// Tell the plugins of `host` what changed. `true` the first time what
    /// plays is asked of a system that does not tell it.
    pub(super) fn follow(&mut self, host: &PackageHost, now: Instant) -> bool {
        let media = host.all_media();
        self.follow_scenes(&media);
        self.follow_playing(&media, now)
    }

    fn follow_scenes(&mut self, media: &[Arc<PluginMedia>]) {
        let Some(source) = &self.sources.scenes else {
            return;
        };
        let readers: Vec<_> = media.iter().filter(|one| one.reads_scenes()).collect();
        if readers.is_empty() {
            self.scenes = None;
            return;
        }
        let readers: Vec<_> = readers.into_iter().cloned().collect();
        // Read first: a change since is seen at the next poll.
        let state = Some((source.revision(), places(&readers)));
        if self.scenes == state {
            return;
        }
        let now = Arc::new(source.now());
        for reader in &readers {
            reader.tell_scenes(&now);
        }
        self.scenes = state;
    }

    fn follow_playing(&mut self, media: &[Arc<PluginMedia>], now: Instant) -> bool {
        let hearers = media.iter().filter(|one| one.hears_playing());
        let hearers: Vec<_> = hearers.cloned().collect();
        if hearers.is_empty() {
            if self.watch.is_some() {
                self.stop(media);
            }
            self.again_at = None;
            return false;
        }
        let refused = self.watch.is_none() && self.start(now);
        let (times, playing) = {
            let heard = self.heard.lock().unwrap_or_else(PoisonError::into_inner);
            (heard.times, heard.playing.clone())
        };
        let state = Some((times, places(&hearers)));
        // Nothing is said until the system told once.
        if self.played != state && (times > 0 || self.unavailable) {
            for hearer in &hearers {
                hearer.tell_playing(playing.as_ref());
            }
            self.played = state;
        }
        refused
    }

    /// Start to watch, unless it failed a moment ago. `true` when this
    /// system turns out not to tell.
    fn start(&mut self, now: Instant) -> bool {
        if self.unavailable || self.again_at.is_some_and(|at| now < at) {
            return false;
        }
        // A new one for each watch: a late word of the last goes nowhere.
        self.heard = Arc::default();
        self.played = None;
        let heard = Arc::clone(&self.heard);
        let tell = move |playing| {
            let mut heard = heard.lock().unwrap_or_else(PoisonError::into_inner);
            heard.times += 1;
            heard.playing = playing;
        };
        match self.sources.sessions.watch(Box::new(tell)) {
            Ok(watch) => self.watch = Some(watch),
            Err(MediaSessionError::Unavailable) => {
                tracing::info!("this system does not tell what other programs play");
                self.unavailable = true;
                return true;
            }
            Err(error @ MediaSessionError::Failed) => {
                tracing::warn!(%error, "asked again later");
                self.again_at = Some(now + AGAIN);
            }
        }
        false
    }

    /// Stop watching, and let go of what was known.
    fn stop(&mut self, media: &[Arc<PluginMedia>]) {
        self.watch = None;
        self.heard = Arc::default();
        self.played = None;
        for one in media {
            one.forget_playing();
        }
    }

    /// The polling thread ends.
    pub(super) fn end(&mut self, host: &PackageHost) {
        self.stop(&host.all_media());
    }
}

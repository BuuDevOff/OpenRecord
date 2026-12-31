//! What the runtime tells its plugins of the rest of the computer: what it
//! plays (ADR-0460) and the scenes (ADR-0462).
//!
//! The thread that polls the plugins looks here at each poll, so there is
//! no other thread, and nothing is watched unless a plugin that may know
//! it runs. Changes between two polls are told as one. A poll at which
//! nothing changed allocates nothing: the lists it looks through are kept
//! from one poll to the next, and what plays is copied only to be told.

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
    /// The media of the host at the poll being done; empty between two.
    media: Vec<Arc<PluginMedia>>,
    /// The plugins a poll looks at, as [`place`] tells them apart.
    places: Vec<usize>,
}

/// `one`, told apart by its place in memory: the host keeps them.
fn place(one: &Arc<PluginMedia>) -> usize {
    Arc::as_ptr(one).addr()
}

/// Whether `told` is `state` told to the plugins at `places`.
fn is_told<T: PartialEq>(told: Option<&(T, Vec<usize>)>, state: &T, places: &[usize]) -> bool {
    matches!(told, Some((known, at)) if known == state && at == places)
}

/// Note in `told` that `state` was told to the plugins at `places`.
fn note<T>(told: &mut Told<T>, state: T, places: &[usize]) {
    match told {
        Some((known, at)) => {
            *known = state;
            at.clear();
            at.extend_from_slice(places);
        }
        None => *told = Some((state, places.to_vec())),
    }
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
        let mut media = std::mem::take(&mut self.media);
        host.media_into(&mut media);
        self.follow_scenes(&media);
        let refused = self.follow_playing(&media, now);
        media.clear();
        self.media = media;
        refused
    }

    /// Keep in `self.places` those of `media` that `asks` holds for.
    fn look_at(&mut self, media: &[Arc<PluginMedia>], asks: impl Fn(&PluginMedia) -> bool) {
        self.places.clear();
        let asking = media.iter().filter(|one| asks(one));
        self.places.extend(asking.map(place));
    }

    fn follow_scenes(&mut self, media: &[Arc<PluginMedia>]) {
        let Some(source) = self.sources.scenes.clone() else {
            return;
        };
        self.look_at(media, PluginMedia::reads_scenes);
        if self.places.is_empty() {
            self.scenes = None;
            return;
        }
        // Read first: a change since is seen at the next poll.
        let revision = source.revision();
        if is_told(self.scenes.as_ref(), &revision, &self.places) {
            return;
        }
        let now = Arc::new(source.now());
        let readers = media.iter().filter(|one| self.places.contains(&place(one)));
        for reader in readers {
            reader.tell_scenes(&now);
        }
        note(&mut self.scenes, revision, &self.places);
    }

    fn follow_playing(&mut self, media: &[Arc<PluginMedia>], now: Instant) -> bool {
        self.look_at(media, PluginMedia::hears_playing);
        if self.places.is_empty() {
            if self.watch.is_some() {
                self.stop(media);
            }
            self.again_at = None;
            return false;
        }
        let refused = self.watch.is_none() && self.start(now);
        let news = {
            let heard = self.heard.lock().unwrap_or_else(PoisonError::into_inner);
            // Nothing is said until the system told once.
            let said = heard.times > 0 || self.unavailable;
            let news = said && !is_told(self.played.as_ref(), &heard.times, &self.places);
            news.then(|| (heard.times, heard.playing.clone()))
        };
        if let Some((times, playing)) = news {
            let hearers = media.iter().filter(|one| self.places.contains(&place(one)));
            for hearer in hearers {
                hearer.tell_playing(playing.as_ref());
            }
            note(&mut self.played, times, &self.places);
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

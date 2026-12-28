//! Capture of Wayland desktops: the ScreenCast portal asks the user, and
//! PipeWire brings the pictures (ADR-0383).
//!
//! [`PortalCapturePort`] lists places for what the user chooses (see
//! [`slot`]). Opening one that is not chosen yet shows the desktop's own
//! dialog and waits for the answer; opening one that is chosen asks
//! nothing, thanks to the token kept for it. A source is asked for once
//! however many captures it has: they share its stream.

mod cast;
mod session;
mod slot;
mod tokens;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use async_trait::async_trait;
use futures::lock::Mutex as AsyncMutex;
use openrecord_application::ports::capture::{
    CaptureError, CaptureRegion, CaptureSourceId, DesktopRect, DisplayLayout, PermissionKind,
    PermissionState, RegionCapturePort, VideoCaptureConfig, VideoCaptureOpenResult,
    VideoCapturePort, VideoCaptureSourceDescriptor,
};
use openrecord_application::ApplicationError;
use openrecord_media_core::MediaClock;
use tracing::{info, warn};

pub use tokens::{FileTokens, MemoryTokens, PortalTokens, Tokens};

use super::output::Output;
use super::pacing::Pacer;
use super::pipewire;
use crate::region::RegionTracker;
use cast::{offered, portal_error, Cast};
use session::PortalSession;
use slot::{free, Kind, Slot};

/// Backend identifier used in errors and logs.
const BACKEND: &str = "linux.portal";

/// Said when the PipeWire library is missing.
const NO_PIPEWIRE: &str = "PipeWire is not installed: install the package that has \
     libpipewire-0.3.so.0";

/// Why a desktop cannot be captured through its portal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortalProblem {
    /// No portal answers, or it has no screen capture.
    NoPortal,
    /// The PipeWire library is not installed.
    NoPipeWire,
}

/// What is known of one place.
#[derive(Debug, Default)]
struct Place {
    /// Held while the user is asked, so that a second capture of the same
    /// source waits for the answer instead of asking again.
    asking: AsyncMutex<()>,
    /// How many times the user refused.
    refusals: AtomicU64,
    /// The running capture.
    cast: Mutex<Weak<Cast>>,
}

impl Place {
    fn cast(&self) -> MutexGuard<'_, Weak<Cast>> {
        self.cast.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The running capture, unless its source ended.
    fn running(&self) -> Option<Arc<Cast>> {
        self.cast()
            .upgrade()
            .filter(|cast| !cast.stream.has_ended())
    }
}

/// [`VideoCapturePort`] for what the user chooses in the desktop's portal.
#[derive(Debug, Clone)]
pub struct PortalCapturePort {
    clock: Arc<dyn MediaClock>,
    tokens: Arc<dyn PortalTokens>,
    places: Arc<Mutex<BTreeMap<Slot, Arc<Place>>>>,
}

impl PortalCapturePort {
    /// Backend identifier used in errors and logs.
    pub const BACKEND: &'static str = BACKEND;

    /// A port that stamps frames on `clock` and keeps what the user chose
    /// in `tokens`. Use one for the whole program (clones share their
    /// sources).
    #[must_use]
    pub fn new(clock: Arc<dyn MediaClock>, tokens: Arc<dyn PortalTokens>) -> Self {
        Self {
            clock,
            tokens,
            places: Arc::default(),
        }
    }

    /// Why this desktop cannot be captured through its portal, or `Ok` when
    /// it can. Nothing is shown to the user. The first call may start the
    /// portal, which takes a moment.
    pub async fn check() -> Result<(), PortalProblem> {
        match offered().await {
            Ok(kinds) if !kinds.is_empty() => {}
            Ok(_) => return Err(PortalProblem::NoPortal),
            Err(error) => {
                info!(%error, "no portal for screen capture");
                return Err(PortalProblem::NoPortal);
            }
        }
        if pipewire::is_installed() {
            Ok(())
        } else {
            Err(PortalProblem::NoPipeWire)
        }
    }

    /// Whether opening `source` shows the desktop's dialog: nothing was
    /// chosen for it yet, or this desktop's portal does not remember.
    #[must_use]
    pub fn is_to_choose(&self, source: &CaptureSourceId) -> bool {
        Slot::of(source).is_some_and(|slot| {
            let tokens = self.tokens.all();
            let token = tokens.get(&slot.name());
            token.is_none_or(String::is_empty) && self.place(slot).running().is_none()
        })
    }

    /// Ask the user again the next time `source` is opened. Captures of it
    /// that run go on.
    pub fn choose_again(&self, source: &CaptureSourceId) {
        self.give_up(source, Some(""));
    }

    /// Forget `source`, once nothing uses it: it is no longer listed.
    /// Captures of it that run go on.
    pub fn forget(&self, source: &CaptureSourceId) {
        self.give_up(source, None);
    }

    fn give_up(&self, source: &CaptureSourceId, token: Option<&str>) {
        if let Some(slot) = Slot::of(source) {
            *self.place(slot).cast() = Weak::new();
            self.keep(slot, token);
        }
    }

    fn places(&self) -> MutexGuard<'_, BTreeMap<Slot, Arc<Place>>> {
        self.places.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn place(&self, slot: Slot) -> Arc<Place> {
        Arc::clone(self.places().entry(slot).or_default())
    }

    fn keep(&self, slot: Slot, token: Option<&str>) {
        if let Err(error) = self.tokens.set(&slot.name(), token) {
            // The kind alone: the message could name a file.
            warn!(kind = ?error.kind(), "a choice of the user's could not be kept");
        }
    }

    /// The running captures.
    fn running(&self) -> Vec<(Slot, Arc<Cast>)> {
        let places = self.places();
        let running = places
            .iter()
            .filter_map(|(slot, place)| Some((*slot, place.running()?)));
        running.collect()
    }

    /// The places that were given a source, also those whose token is
    /// empty: their portal gives none, and asks each time.
    fn chosen(&self) -> BTreeSet<Slot> {
        let tokens = self.tokens.all();
        let kept = tokens.keys().filter_map(|name| name.parse().ok());
        kept.collect()
    }

    /// The capture of `slot`: the running one, or a new one the user may be
    /// asked for.
    async fn cast(&self, slot: Slot, wants_pointer: bool) -> Result<Arc<Cast>, CaptureError> {
        let place = self.place(slot);
        let refusals = place.refusals.load(Ordering::Acquire);
        let _asking = place.asking.lock().await;
        if let Some(cast) = place.running() {
            return Ok(cast);
        }
        // Refused while this one waited: the answer was for both.
        if place.refusals.load(Ordering::Acquire) != refusals {
            return Err(CaptureError::PermissionDenied(
                PermissionKind::ScreenCapture,
            ));
        }
        let token = self.tokens.all().remove(&slot.name());
        let token = token.filter(|token| !token.is_empty());
        let started = Cast::start(
            slot.kind,
            token.as_deref(),
            wants_pointer,
            Arc::clone(&self.clock),
            &|token| self.keep(slot, Some(token.unwrap_or_default())),
        )
        .await;
        let cast = started.inspect_err(|error| {
            if matches!(error, CaptureError::PermissionDenied(_)) {
                place.refusals.fetch_add(1, Ordering::AcqRel);
            }
        })?;
        let cast = Arc::new(cast);
        *place.cast() = Arc::downgrade(&cast);
        Ok(cast)
    }

    async fn open_capture(
        &self,
        source: &VideoCaptureSourceDescriptor,
        config: &VideoCaptureConfig,
        region: Option<CaptureRegion>,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        let slot = Slot::of(&source.id).ok_or_else(|| {
            CaptureError::UnsupportedConfig("not a source of the desktop portal".into())
        })?;
        // Everything that can be refused is, before the user is asked.
        let pacer = Pacer::new(config.frame_rate)?;
        Output::open(source, config, None)?;
        if !pipewire::is_installed() {
            return Err(CaptureError::InitializationFailed(NO_PIPEWIRE.into()));
        }
        let cast = self.cast(slot, config.capture_cursor).await?;
        let region = region
            .map(|region| RegionTracker::new(region, cast.stream.size().unwrap_or((0, 0))))
            .transpose()?;
        let (output, frames, events) = Output::open(source, config, region)?;
        let session = PortalSession::new(cast, output, pacer, config.capture_cursor);
        Ok(VideoCaptureOpenResult {
            session: Box::new(session),
            frames,
            events,
        })
    }
}

#[async_trait]
impl VideoCapturePort for PortalCapturePort {
    /// The places chosen, then one to choose, screens before windows.
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        let kinds = offered()
            .await
            .map_err(|error| ApplicationError::Adapter(portal_error(&error).to_string()))?;
        let chosen = self.chosen();
        let running: BTreeMap<_, _> = self.running().into_iter().collect();
        let mut sources = Vec::new();
        for kind in [Kind::Display, Kind::Window] {
            if !kinds.contains(&kind) {
                continue;
            }
            let of_kind = chosen.iter().filter(|slot| slot.kind == kind);
            sources.extend(of_kind.map(|slot| {
                let size = running.get(slot).and_then(|cast| cast.stream.size());
                slot.descriptor(true, size)
            }));
            sources.push(free(kind, &chosen).descriptor(false, None));
        }
        Ok(sources)
    }

    /// Never denied: a refusal is for one opening, and the user may choose
    /// the next time.
    async fn permission_state(
        &self,
        kind: PermissionKind,
    ) -> Result<PermissionState, ApplicationError> {
        let granted = kind == PermissionKind::ScreenCapture && !self.chosen().is_empty();
        Ok(if granted {
            PermissionState::Granted
        } else {
            PermissionState::NotDetermined
        })
    }

    async fn open(
        &self,
        source: &VideoCaptureSourceDescriptor,
        config: VideoCaptureConfig,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        self.open_capture(source, &config, None).await
    }
}

#[async_trait]
impl RegionCapturePort for PortalCapturePort {
    /// The screens being captured, where the portal tells their place: the
    /// others are not known.
    async fn display_layout(&self) -> Result<Vec<DisplayLayout>, ApplicationError> {
        let running = self.running().into_iter();
        let layouts = running.filter(|(slot, _)| slot.kind == Kind::Display);
        let layouts = layouts.filter_map(|(slot, cast)| {
            let ((x, y), (width, height)) = cast.place?;
            Some(DisplayLayout {
                source: slot.id(),
                bounds: DesktopRect {
                    x,
                    y,
                    width,
                    height,
                },
                pixel_size: cast.stream.size()?,
                // Which one is, no portal says.
                primary: false,
            })
        });
        Ok(layouts.collect())
    }

    async fn open_region(
        &self,
        source: &VideoCaptureSourceDescriptor,
        config: VideoCaptureConfig,
        region: CaptureRegion,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        self.open_capture(source, &config, Some(region)).await
    }
}

#[cfg(test)]
mod tests {
    use openrecord_media_core::SystemMediaClock;

    use super::*;

    fn port() -> PortalCapturePort {
        PortalCapturePort::new(
            Arc::new(SystemMediaClock::new()),
            Arc::new(MemoryTokens::default()),
        )
    }

    #[test]
    fn a_source_is_chosen_once_it_has_a_token_and_until_it_is_forgotten() {
        let port = port();
        let id = CaptureSourceId::new("linux.portal.display:1");
        assert!(port.is_to_choose(&id));
        port.tokens.set("display:1", Some("token")).unwrap();
        assert!(!port.is_to_choose(&id));
        let state = port.permission_state(PermissionKind::ScreenCapture);
        assert_eq!(
            futures::executor::block_on(state).unwrap(),
            PermissionState::Granted
        );
        port.choose_again(&id);
        assert!(port.is_to_choose(&id));
        assert_eq!(port.chosen().len(), 1);
        port.forget(&id);
        assert!(port.is_to_choose(&id));
        assert!(port.chosen().is_empty());
        assert!(!port.is_to_choose(&CaptureSourceId::new("other")));
    }

    #[test]
    fn what_cannot_work_is_refused_before_the_user_is_asked() {
        let port = port();
        let slot = Slot {
            kind: Kind::Display,
            number: 1,
        };
        let config = VideoCaptureConfig {
            frame_queue_capacity: 0,
            ..VideoCaptureConfig::default()
        };
        let source = slot.descriptor(false, None);
        let refused = futures::executor::block_on(port.open(&source, config)).unwrap_err();
        assert!(matches!(refused, CaptureError::UnsupportedConfig(_)));
        let other = VideoCaptureSourceDescriptor {
            id: CaptureSourceId::new("linux.x11.display:eDP-1"),
            ..source
        };
        let refused = port.open(&other, VideoCaptureConfig::default());
        let refused = futures::executor::block_on(refused).unwrap_err();
        assert!(matches!(refused, CaptureError::UnsupportedConfig(_)));
    }
}

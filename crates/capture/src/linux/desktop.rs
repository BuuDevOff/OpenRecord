//! Which way the desktop of this session is captured.

use std::sync::mpsc;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use openrecord_application::ports::capture::{
    CaptureError, CaptureRegion, DisplayLayout, PermissionKind, PermissionState, RegionCapturePort,
    VideoCaptureConfig, VideoCaptureOpenResult, VideoCapturePort, VideoCaptureSourceDescriptor,
};
use openrecord_application::ApplicationError;
use openrecord_media_core::MediaClock;
use thiserror::Error;
use tracing::info;

use super::portal::{MemoryTokens, PortalCapturePort, PortalProblem, PortalTokens};
use super::x11::{X11CapturePort, X11Problem};

/// How long the portal has to answer: the first call starts it.
const PORTAL_WAIT: Duration = Duration::from_secs(5);

/// The kind of desktop this program runs in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesktopSession {
    /// A Wayland desktop.
    Wayland,
    /// An X11 desktop.
    X11,
    /// Neither: a console, or a service.
    None,
}

impl DesktopSession {
    /// The session of this process, by its environment.
    #[must_use]
    pub fn current() -> Self {
        Self::of(|name| std::env::var(name).ok())
    }

    fn of(variable: impl Fn(&str) -> Option<String>) -> Self {
        let is_set = |name| variable(name).is_some_and(|value| !value.is_empty());
        // A Wayland desktop also sets DISPLAY, for X11 programs.
        match variable("XDG_SESSION_TYPE").as_deref() {
            Some("wayland") => Self::Wayland,
            _ if is_set("WAYLAND_DISPLAY") => Self::Wayland,
            _ if is_set("DISPLAY") => Self::X11,
            _ => Self::None,
        }
    }
}

/// Why neither way of capturing the desktop works, as a sentence for the
/// user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum NoDisplayCapture {
    /// There is no desktop.
    #[error("The screen cannot be captured: Open Record does not run in a desktop session.")]
    NoDesktop,
    /// A Wayland desktop without a portal for screen capture.
    #[error(
        "The screen cannot be captured: this Wayland desktop has no screen capture portal. \
         Install xdg-desktop-portal and the portal made for this desktop."
    )]
    NoPortal,
    /// The PipeWire library is missing.
    #[error("The screen cannot be captured: PipeWire is not installed.")]
    NoPipeWire,
    /// The X server does not answer.
    #[error("The screen cannot be captured: the X server does not answer.")]
    NoXServer,
    /// An X11 desktop in another colour depth.
    #[error("The screen cannot be captured: this X11 desktop does not use 24-bit colours.")]
    Colours,
}

impl From<PortalProblem> for NoDisplayCapture {
    fn from(problem: PortalProblem) -> Self {
        match problem {
            PortalProblem::NoPortal => Self::NoPortal,
            PortalProblem::NoPipeWire => Self::NoPipeWire,
        }
    }
}

/// The capture of this desktop's monitors and windows.
///
/// Clones share their sources: hand one out as [`VideoCapturePort`] and
/// another as [`RegionCapturePort`].
#[derive(Debug, Clone)]
pub enum LinuxCapturePort {
    /// Through the desktop's portal.
    Portal(PortalCapturePort),
    /// From the X server.
    X11(X11CapturePort),
}

/// [`display_capture_port_with`], forgetting what the user chose when the
/// program ends.
///
/// # Errors
///
/// As [`display_capture_port_with`].
pub fn display_capture_port(
    clock: Arc<dyn MediaClock>,
) -> Result<LinuxCapturePort, NoDisplayCapture> {
    display_capture_port_with(clock, Arc::new(MemoryTokens::default()))
}

/// The port that captures this desktop, stamping frames on `clock`: its
/// portal on Wayland, the X server on X11, and the other way when the first
/// is not there. What the user chooses in the portal is kept in `tokens`
/// ([`FileTokens`](super::portal::FileTokens) keeps it across launches).
///
/// The way is chosen here, once: a portal where the user refuses is never
/// gone around. This may wait up to five seconds for the portal, so it is
/// not for the interface's thread.
///
/// # Errors
///
/// Neither way works: the reason, for the way this desktop should have.
pub fn display_capture_port_with(
    clock: Arc<dyn MediaClock>,
    tokens: Arc<dyn PortalTokens>,
) -> Result<LinuxCapturePort, NoDisplayCapture> {
    let session = DesktopSession::current();
    let way = choose(session, portal_problem, || X11CapturePort::check().err());
    info!(?session, ?way, "the way to capture this desktop");
    Ok(match way? {
        Way::Portal => LinuxCapturePort::Portal(PortalCapturePort::new(clock, tokens)),
        Way::X11 => LinuxCapturePort::X11(X11CapturePort::new(clock)),
    })
}

/// [`PortalCapturePort::check`], waited for no longer than [`PORTAL_WAIT`].
/// On a thread of its own: the caller may already run a future.
pub(super) fn portal_problem() -> Option<PortalProblem> {
    let (answer, answered) = mpsc::channel();
    let asked = std::thread::Builder::new()
        .name("openrecord-portal-check".into())
        .spawn(move || {
            let checked = futures::executor::block_on(PortalCapturePort::check());
            let _ = answer.send(checked.err());
        });
    match asked {
        Ok(_) => answered
            .recv_timeout(PORTAL_WAIT)
            .unwrap_or(Some(PortalProblem::NoPortal)),
        Err(_) => Some(PortalProblem::NoPortal),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    Portal,
    X11,
}

/// The way for `session`, given what is wrong with each.
fn choose(
    session: DesktopSession,
    portal: impl FnOnce() -> Option<PortalProblem>,
    x11: impl FnOnce() -> Option<X11Problem>,
) -> Result<Way, NoDisplayCapture> {
    match session {
        DesktopSession::None => Err(NoDisplayCapture::NoDesktop),
        DesktopSession::Wayland => match portal() {
            None => Ok(Way::Portal),
            // Xwayland's screen is black: it does not count as X11.
            Some(problem) => x11().map_or(Ok(Way::X11), |_| Err(problem.into())),
        },
        DesktopSession::X11 => match x11() {
            None => Ok(Way::X11),
            Some(problem) => portal().map_or(Ok(Way::Portal), |portal| {
                Err(match problem {
                    X11Problem::NoServer => NoDisplayCapture::NoXServer,
                    X11Problem::Colours => NoDisplayCapture::Colours,
                    // A Wayland desktop after all.
                    X11Problem::Xwayland => portal.into(),
                })
            }),
        },
    }
}

impl LinuxCapturePort {
    fn video(&self) -> &dyn VideoCapturePort {
        match self {
            Self::Portal(port) => port,
            Self::X11(port) => port,
        }
    }

    fn region(&self) -> &dyn RegionCapturePort {
        match self {
            Self::Portal(port) => port,
            Self::X11(port) => port,
        }
    }
}

#[async_trait]
impl VideoCapturePort for LinuxCapturePort {
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        self.video().enumerate().await
    }

    async fn permission_state(
        &self,
        kind: PermissionKind,
    ) -> Result<PermissionState, ApplicationError> {
        self.video().permission_state(kind).await
    }

    async fn open(
        &self,
        source: &VideoCaptureSourceDescriptor,
        config: VideoCaptureConfig,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        self.video().open(source, config).await
    }
}

#[async_trait]
impl RegionCapturePort for LinuxCapturePort {
    async fn display_layout(&self) -> Result<Vec<DisplayLayout>, ApplicationError> {
        self.region().display_layout().await
    }

    async fn open_region(
        &self,
        source: &VideoCaptureSourceDescriptor,
        config: VideoCaptureConfig,
        region: CaptureRegion,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        self.region().open_region(source, config, region).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(set: &[(&str, &str)]) -> DesktopSession {
        DesktopSession::of(|name| {
            let found = set.iter().find(|(set, _)| *set == name);
            found.map(|(_, value)| (*value).to_owned())
        })
    }

    #[test]
    fn the_session_is_read_from_the_environment() {
        let wayland = [("WAYLAND_DISPLAY", "wayland-0"), ("DISPLAY", ":0")];
        assert_eq!(session(&wayland), DesktopSession::Wayland);
        let named = [("XDG_SESSION_TYPE", "wayland"), ("DISPLAY", ":0")];
        assert_eq!(session(&named), DesktopSession::Wayland);
        let x11 = [("XDG_SESSION_TYPE", "x11"), ("DISPLAY", ":0")];
        assert_eq!(session(&x11), DesktopSession::X11);
        let forwarded = [("XDG_SESSION_TYPE", "tty"), ("DISPLAY", "host:10")];
        assert_eq!(session(&forwarded), DesktopSession::X11);
        let console = [("XDG_SESSION_TYPE", "tty"), ("DISPLAY", "")];
        assert_eq!(session(&console), DesktopSession::None);
    }

    #[test]
    fn each_desktop_has_its_way_and_falls_back_to_the_other() {
        use DesktopSession::{None as Console, Wayland, X11};
        let portal = Some(PortalProblem::NoPortal);
        let pipewire = Some(PortalProblem::NoPipeWire);
        let x11 = Some(X11Problem::Xwayland);
        let of = |session, portal, x11| choose(session, || portal, || x11);

        assert_eq!(of(Wayland, None, None), Ok(Way::Portal));
        assert_eq!(of(Wayland, portal, None), Ok(Way::X11));
        assert_eq!(of(Wayland, portal, x11), Err(NoDisplayCapture::NoPortal));
        assert_eq!(
            of(Wayland, pipewire, x11),
            Err(NoDisplayCapture::NoPipeWire)
        );
        assert_eq!(of(X11, None, None), Ok(Way::X11));
        assert_eq!(of(X11, None, x11), Ok(Way::Portal));
        assert_eq!(
            of(X11, pipewire, Some(X11Problem::Colours)),
            Err(NoDisplayCapture::Colours)
        );
        assert_eq!(
            of(X11, portal, Some(X11Problem::NoServer)),
            Err(NoDisplayCapture::NoXServer)
        );
        assert_eq!(of(X11, pipewire, x11), Err(NoDisplayCapture::NoPipeWire));
        assert_eq!(of(Console, None, None), Err(NoDisplayCapture::NoDesktop));
    }

    #[test]
    fn a_reason_is_a_plain_sentence() {
        assert_eq!(
            NoDisplayCapture::NoPortal.to_string(),
            "The screen cannot be captured: this Wayland desktop has no screen capture \
             portal. Install xdg-desktop-portal and the portal made for this desktop."
        );
    }
}

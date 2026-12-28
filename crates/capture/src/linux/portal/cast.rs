//! One capture granted by the portal: its session and its stream.

use std::sync::Arc;
use std::time::Duration;

use ashpd::desktop::screencast::{
    CursorMode, OpenPipeWireRemoteOptions, Screencast, SelectSourcesOptions, SourceType,
    StartCastOptions,
};
use ashpd::desktop::{CreateSessionOptions, PersistMode, ResponseError, Session};
use futures::channel::oneshot;
use futures::future::{select, Either};
use futures::StreamExt as _;
use openrecord_application::ports::capture::{CaptureError, PermissionKind};
use openrecord_media_core::MediaClock;
use tracing::{debug, warn};

use super::slot::Kind;
use super::BACKEND;
use crate::linux::pipewire::{Failure, VideoStream};

/// How long the source has to say what its pictures are like, once it is
/// chosen.
const FORMAT_WAIT: Duration = Duration::from_secs(10);

/// The kinds of sources the portal of this desktop offers.
pub(super) async fn offered() -> Result<Vec<Kind>, ashpd::Error> {
    let types = Screencast::new().await?.available_source_types().await?;
    let mut kinds = Vec::new();
    if types.contains(SourceType::MONITOR) {
        kinds.push(Kind::Display);
    }
    if types.contains(SourceType::WINDOW) {
        kinds.push(Kind::Window);
    }
    Ok(kinds)
}

pub(super) fn portal_error(error: &ashpd::Error) -> CaptureError {
    match error {
        ashpd::Error::Response(ResponseError::Cancelled) => {
            CaptureError::PermissionDenied(PermissionKind::ScreenCapture)
        }
        error => backend_error(format!("the desktop portal failed: {error}")),
    }
}

fn backend_error(message: String) -> CaptureError {
    CaptureError::BackendError {
        backend: BACKEND.into(),
        message,
    }
}

/// How the pointer comes with a source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PointerMode {
    /// Beside the pictures: each capture draws it or not.
    Apart,
    /// Drawn in the pictures by the desktop.
    Drawn,
    Hidden,
}

impl PointerMode {
    /// The best of the `available` ones for a first capture that wants the
    /// pointer or not.
    fn choose(available: CursorMode, wanted: bool) -> Self {
        if available.contains(CursorMode::METADATA) {
            Self::Apart
        } else if wanted && available.contains(CursorMode::EMBEDDED) {
            Self::Drawn
        } else {
            Self::Hidden
        }
    }

    const fn as_portal(self) -> CursorMode {
        match self {
            Self::Apart => CursorMode::METADATA,
            Self::Drawn => CursorMode::EMBEDDED,
            Self::Hidden => CursorMode::HIDDEN,
        }
    }
}

/// A monitor or window the user let this program capture, for as long as
/// anything captures it.
#[derive(Debug)]
pub(super) struct Cast {
    pub stream: Arc<VideoStream>,
    /// Where it is on the desktop, and its size there, for a monitor of a
    /// portal that tells.
    pub place: Option<((i32, i32), (u32, u32))>,
    pointer: PointerMode,
    /// Dropped to close the portal's session.
    _open: oneshot::Sender<()>,
}

impl Cast {
    /// Ask the portal for a source of `kind`: without asking the user when
    /// `token` still stands for one. `keep` is given the token for the next
    /// time, if any, as soon as the old one is worth nothing.
    pub(super) async fn start(
        kind: Kind,
        token: Option<&str>,
        wants_pointer: bool,
        clock: Arc<dyn MediaClock>,
        keep: &Keep<'_>,
    ) -> Result<Self, CaptureError> {
        let failed = |error: ashpd::Error| portal_error(&error);
        let portal = Screencast::new().await.map_err(failed)?;
        // Portals before version 2 only draw no pointer.
        let modes = portal
            .available_cursor_modes()
            .await
            .unwrap_or(CursorMode::HIDDEN);
        let pointer = PointerMode::choose(modes, wants_pointer);
        let session = portal
            .create_session(CreateSessionOptions::default())
            .await
            .map_err(failed)?;
        let asked = ask(&portal, &session, kind, token, pointer, keep).await;
        let (node, place, remote) = match asked {
            Ok(granted) => granted,
            Err(error) => {
                let _ = session.close().await;
                return Err(portal_error(&error));
            }
        };
        let stream = match VideoStream::connect(remote, node, clock) {
            Ok(stream) => Arc::new(stream),
            Err(failure) => {
                let _ = session.close().await;
                return Err(stream_error(failure));
            }
        };
        let open = watch(session, &stream)?;
        let cast = Self {
            stream,
            place,
            pointer,
            _open: open,
        };
        // On this thread: opening a capture may take its time.
        cast.stream
            .wait_for_format(FORMAT_WAIT)
            .map_err(stream_error)?;
        Ok(cast)
    }

    /// Whether a capture that wants the pointer, or not, must draw it.
    pub(super) fn draws_pointer(&self, wanted: bool) -> bool {
        wanted && self.pointer == PointerMode::Apart
    }
}

pub(super) fn stream_error(failure: Failure) -> CaptureError {
    match failure {
        Failure::Ended => CaptureError::SourceClosed,
        Failure::NotInstalled => CaptureError::InitializationFailed(super::NO_PIPEWIRE.into()),
        Failure::Refused => backend_error("PipeWire refused the stream".into()),
        Failure::NoFormat => backend_error("the source sent no picture format in time".into()),
    }
}

/// Where the portal's next token goes.
pub(super) type Keep<'a> = dyn Fn(Option<&str>) + Sync + 'a;

/// What the portal granted: the stream's node, the place of its source and
/// the connection to PipeWire.
type Granted = (u32, Option<((i32, i32), (u32, u32))>, std::os::fd::OwnedFd);

async fn ask(
    portal: &Screencast,
    session: &Session<Screencast>,
    kind: Kind,
    token: Option<&str>,
    pointer: PointerMode,
    keep: &Keep<'_>,
) -> Result<Granted, ashpd::Error> {
    let types = match kind {
        Kind::Display => SourceType::MONITOR,
        Kind::Window => SourceType::WINDOW,
    };
    let options = SelectSourcesOptions::default()
        .set_sources(types)
        .set_multiple(false)
        .set_cursor_mode(pointer.as_portal())
        // Portals before version 4 ignore these two.
        .set_persist_mode(PersistMode::ExplicitlyRevoked)
        .set_restore_token(token);
    portal.select_sources(session, options).await?.response()?;
    let granted = portal
        .start(session, None, StartCastOptions::default())
        .await?
        .response()?;
    keep(granted.restore_token());
    let stream = granted.streams().first().ok_or(ashpd::Error::NoResponse)?;
    let place = stream.position().zip(stream.size()).and_then(|(at, size)| {
        let size = (u32::try_from(size.0).ok()?, u32::try_from(size.1).ok()?);
        Some((at, size))
    });
    let remote = portal
        .open_pipe_wire_remote(session, OpenPipeWireRemoteOptions::default())
        .await?;
    Ok((stream.pipe_wire_node_id(), place, remote))
}

/// Tell the captures of `stream` when the desktop ends `session`: the user
/// stopped it, or the window closed. Closes the session when what is
/// returned is dropped.
fn watch(
    session: Session<Screencast>,
    stream: &Arc<VideoStream>,
) -> Result<oneshot::Sender<()>, CaptureError> {
    let (open, dropped) = oneshot::channel::<()>();
    let stream = Arc::downgrade(stream);
    let watching = async move {
        match session.receive_closed().await {
            Ok(closed) => {
                let mut closed = std::pin::pin!(closed);
                if let Either::Left(_) = select(closed.next(), dropped).await {
                    debug!("the desktop ended a capture");
                    if let Some(stream) = stream.upgrade() {
                        stream.end();
                    }
                    return;
                }
            }
            Err(error) => {
                warn!(%error, "the end of a portal session cannot be watched");
                let _ = dropped.await;
            }
        }
        let _ = session.close().await;
    };
    std::thread::Builder::new()
        .name("openrecord-portal-session".into())
        .spawn(move || futures::executor::block_on(watching))
        .map_err(|error| CaptureError::InitializationFailed(error.to_string()))?;
    Ok(open)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pointer_comes_apart_where_it_can() {
        let all = CursorMode::all();
        assert_eq!(PointerMode::choose(all, false), PointerMode::Apart);
        let drawn = CursorMode::HIDDEN | CursorMode::EMBEDDED;
        assert_eq!(PointerMode::choose(drawn, true), PointerMode::Drawn);
        assert_eq!(PointerMode::choose(drawn, false), PointerMode::Hidden);
        assert_eq!(
            PointerMode::choose(CursorMode::HIDDEN, true),
            PointerMode::Hidden
        );
    }

    #[test]
    fn a_dialog_that_is_closed_is_a_refusal() {
        let cancelled = portal_error(&ashpd::Error::Response(ResponseError::Cancelled));
        assert!(matches!(
            cancelled,
            CaptureError::PermissionDenied(PermissionKind::ScreenCapture)
        ));
        let other = portal_error(&ashpd::Error::Response(ResponseError::Other));
        assert!(matches!(other, CaptureError::BackendError { .. }));
    }
}

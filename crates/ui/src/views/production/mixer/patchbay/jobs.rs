//! The patchbay's calls to the routing service, one at a time on the
//! background executor: every call may write the disk (ADR-0021), so
//! none is made on the UI thread. Requests wait in order; the next one
//! starts when the service answered the last.

use openrecord_application::services::audio_routing::{
    AudioRoutingService, EditGesture, EditOutcome,
};
use openrecord_domain::audio_routing::{RoutingCommand, RoutingDocument, Viewport};

/// Builds a command from the draft, which it may allocate identifiers
/// in. `Ok(None)` changes nothing; `Err` is why the edit is refused,
/// shown to the user.
pub(super) type Build =
    Box<dyn FnOnce(&mut RoutingDocument) -> Result<Option<RoutingCommand>, String> + Send>;

/// What the patchbay asks of the routing service.
pub(super) enum Request {
    /// Read the draft.
    Read,
    /// One edit of the draft, one undo step; the edits of one gesture
    /// (a key held down) make one step together.
    Edit(Build, Option<EditGesture>),
    /// Undo the last edit.
    Undo,
    /// Redo the last undone edit.
    Redo,
    /// Keep the viewport, outside the undo history.
    Viewport(Viewport),
}

/// A request waiting for its turn.
pub(super) struct Job {
    pub request: Request,
    /// Select the nodes and links the edit adds (a paste, a new node).
    pub select_new: bool,
}

/// What becomes of the notice under the graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Notice {
    /// Leave it as it is.
    Keep,
    /// The request went through: clear it.
    Clear,
    /// Show why the request failed or was refused.
    Show(String),
}

impl Notice {
    fn of(error: Option<String>) -> Self {
        error.map_or(Self::Clear, Self::Show)
    }
}

/// What the service answered.
pub(super) struct Reply {
    /// The draft after the request; `None` when the request cannot have
    /// changed what is drawn (a viewport).
    pub document: Option<RoutingDocument>,
    pub notice: Notice,
}

/// Run `request` against `routing`. Blocking: call it on the background
/// executor.
pub(super) fn run(routing: &AudioRoutingService, request: Request) -> Reply {
    let notice = match request {
        Request::Read => Notice::Keep,
        Request::Edit(build, gesture) => {
            let mut refused = None;
            let outcome = routing.edit_with_gesture(gesture, |draft| match build(draft) {
                Ok(command) => command,
                Err(reason) => {
                    refused = Some(reason);
                    None
                }
            });
            Notice::of(match (refused, outcome) {
                (Some(reason), _) => Some(reason),
                (None, Err(error)) => Some(error.to_string()),
                (None, Ok(EditOutcome::Pending(issues))) => issues.first().map(ToString::to_string),
                (None, Ok(_)) => None,
            })
        }
        Request::Undo => Notice::of(routing.undo().err().map(|e| e.to_string())),
        Request::Redo => Notice::of(routing.redo().err().map(|e| e.to_string())),
        Request::Viewport(viewport) => {
            return Reply {
                document: None,
                notice: routing
                    .set_viewport(viewport)
                    .err()
                    .map_or(Notice::Keep, |e| Notice::Show(e.to_string())),
            };
        }
    };
    Reply {
        document: Some(routing.draft()),
        notice,
    }
}

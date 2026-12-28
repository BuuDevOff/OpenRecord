//! Per-source statuses read from what the preview reports, the requests
//! to reconnect a lost source, and the statuses of a camera's link
//! (ADR-0197).
//!
//! [`PreviewSourceStatus`] reads the program preview's port: a source of
//! the active scene the preview drew is open, one it laid out without a
//! picture is waiting, and one it says it does not draw is lost when it is
//! a display or window capture with a target (Reconnect opens it again)
//! and not drawn otherwise. A camera or capture card with a device waits
//! for its device while it is unplugged, and is lost for the other
//! problems of its session (ADR-0271). A window source that is open or
//! waits for its first picture asks the [`ContentProtectionProbe`] whether
//! the system draws it black or leaves it out of capture: a protected
//! window may never deliver a picture. While the preview is stopped nothing is known, so no
//! source has a status: an old "lost" is never shown.
//!
//! [`SourceReconnects`] carries Reconnect from the views to whatever holds
//! the scene inputs: each holder keeps a [`ReconnectCursor`] and reopens
//! the sources asked since it last looked, once each.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use openrecord_domain::canvas::Size;
use openrecord_domain::ids::SourceId;
use openrecord_domain::scene::{render_list, SceneCollection};
use openrecord_domain::source::SourceKind;

use crate::ports::program::{NotDrawn, PreviewStatus, ProgramPreview};
use crate::ports::source_status::{
    CaptureProtection, ContentProtectionProbe, NoContentProtectionProbe, SourceStatus,
    SourceStatusPort,
};
use crate::services::scene::SceneService;
use crate::services::scene_sources::inputs::{Inputs, WINDOW_REFUSED};
use crate::services::scene_sources::layers::Skipped;
use crate::services::video_devices::{DeviceProblem, LinkProblem, LinkState};

/// Canvas the active scene is laid out on to find its sources. Only which
/// sources are drawn matters, not where.
const LAYOUT_CANVAS: Size = Size::new(1920, 1080);

/// The requests to reconnect sources, shared by the views that ask and
/// the scene inputs that reopen.
#[derive(Debug, Default)]
pub struct SourceReconnects {
    /// How many times each source was asked for, ever.
    asked: Mutex<HashMap<SourceId, u64>>,
}

impl SourceReconnects {
    /// No request yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn asked(&self) -> MutexGuard<'_, HashMap<SourceId, u64>> {
        self.asked.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Ask every holder of scene inputs to open `source` again.
    pub fn request(&self, source: SourceId) {
        let mut asked = self.asked();
        let count = asked.entry(source).or_insert(0);
        *count = count.saturating_add(1);
    }

    /// A cursor that sees the requests made from now on.
    #[must_use]
    pub fn cursor(self: &Arc<Self>) -> ReconnectCursor {
        ReconnectCursor {
            seen: self.asked().clone(),
            hub: Arc::clone(self),
        }
    }
}

/// What one holder of scene inputs has seen of the requests.
#[derive(Debug)]
pub struct ReconnectCursor {
    hub: Arc<SourceReconnects>,
    seen: HashMap<SourceId, u64>,
}

impl ReconnectCursor {
    /// The sources asked for since the last call, in id order.
    pub fn take(&mut self) -> Vec<SourceId> {
        let asked = self.hub.asked();
        let mut sources: Vec<SourceId> = asked
            .iter()
            .filter(|(source, count)| self.seen.get(source).copied().unwrap_or(0) < **count)
            .map(|(source, _)| *source)
            .collect();
        self.seen.clone_from(&asked);
        drop(asked);
        sources.sort_unstable();
        sources
    }

    /// Close the inputs of the sources asked for since the last call that
    /// are among `needed`, so that the caller's next
    /// [`Inputs::reconcile`] with `needed` opens them again. Returns
    /// whether any was closed.
    pub(crate) fn close_asked(
        &mut self,
        inputs: &mut Inputs,
        collection: &SceneCollection,
        needed: &HashSet<SourceId>,
    ) -> bool {
        let asked: HashSet<SourceId> = self
            .take()
            .into_iter()
            .filter(|source| needed.contains(source))
            .collect();
        if asked.is_empty() {
            return false;
        }
        let kept: HashSet<SourceId> = needed.difference(&asked).copied().collect();
        inputs.reconcile(collection, &kept);
        true
    }
}

/// The statuses of the active scene's sources, read from the program
/// preview. See the module documentation.
pub struct PreviewSourceStatus {
    scenes: Arc<SceneService>,
    preview: Arc<dyn ProgramPreview>,
    reconnects: Option<Arc<SourceReconnects>>,
    protection: Arc<dyn ContentProtectionProbe>,
}

impl std::fmt::Debug for PreviewSourceStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreviewSourceStatus")
            .field("reconnects", &self.reconnects.is_some())
            .finish_non_exhaustive()
    }
}

impl PreviewSourceStatus {
    /// Statuses of the active scene of `scenes` as `preview` draws it,
    /// without reconnection or protection probe.
    #[must_use]
    pub fn new(scenes: Arc<SceneService>, preview: Arc<dyn ProgramPreview>) -> Self {
        Self {
            scenes,
            preview,
            reconnects: None,
            protection: Arc::new(NoContentProtectionProbe),
        }
    }

    /// The same statuses, with Reconnect sent through `reconnects`.
    #[must_use]
    pub fn with_reconnects(mut self, reconnects: Option<Arc<SourceReconnects>>) -> Self {
        self.reconnects = reconnects;
        self
    }

    /// The same statuses, asking `protection` about open window sources.
    #[must_use]
    pub fn with_protection(mut self, protection: Arc<dyn ContentProtectionProbe>) -> Self {
        self.protection = protection;
        self
    }
}

impl SourceStatusPort for PreviewSourceStatus {
    fn statuses(&self) -> HashMap<SourceId, SourceStatus> {
        let PreviewStatus::Running { not_drawn, .. } = self.preview.status() else {
            return HashMap::new();
        };
        let Some(active) = self.scenes.active() else {
            return HashMap::new();
        };
        let collection = self.scenes.snapshot();
        let sizes = self.preview.source_sizes();
        let mut statuses = statuses_of(
            &collection,
            active,
            &sizes,
            &not_drawn,
            self.protection.as_ref(),
        );
        for (source, running) in self.preview.other_formats() {
            if let Some(status @ SourceStatus::Open) = statuses.get_mut(&source) {
                *status = SourceStatus::OtherFormat { running };
            }
        }
        statuses
    }

    fn can_reconnect(&self) -> bool {
        self.reconnects.is_some()
    }

    fn reconnect(&self, source: SourceId) -> bool {
        match &self.reconnects {
            Some(reconnects) => {
                reconnects.request(source);
                true
            }
            None => false,
        }
    }
}

/// The statuses of the sources `active` shows, given the sizes the
/// preview laid them out with and what it did not draw.
fn statuses_of(
    collection: &SceneCollection,
    active: openrecord_domain::ids::SceneId,
    sizes: &HashMap<SourceId, Size>,
    not_drawn: &[NotDrawn],
    protection: &dyn ContentProtectionProbe,
) -> HashMap<SourceId, SourceStatus> {
    let Ok(list) = render_list(collection, active, LAYOUT_CANVAS, &|source| {
        sizes.get(&source).copied()
    }) else {
        return HashMap::new();
    };
    let mut statuses = HashMap::new();
    let with_size = list.layers.iter().map(|layer| layer.source);
    for source in with_size.chain(list.undrawn_sources.iter().copied()) {
        statuses.insert(source, SourceStatus::Open);
    }
    for source in &list.unsized_sources {
        // An audio file is heard, never drawn: it waits for no picture.
        let heard_only = collection
            .source(*source)
            .is_some_and(|found| matches!(found.kind, SourceKind::AudioFile(_)));
        let status = if heard_only {
            SourceStatus::Open
        } else {
            SourceStatus::Waiting
        };
        statuses.insert(*source, status);
    }
    for entry in not_drawn {
        if !statuses.contains_key(&entry.source) {
            continue;
        }
        let Some(source) = collection.source(entry.source) else {
            continue;
        };
        let pictured = sizes.contains_key(&entry.source) && source.kind.intrinsic_size().is_none();
        let status = not_drawn_status(&source.kind, &entry.reason, pictured);
        statuses.insert(entry.source, status);
    }
    for (id, status) in &mut statuses {
        // A protected window may deliver no picture at all, or be refused
        // to a capture (Windows Server 2025): one that waits for its first
        // picture and one refused are asked about too.
        let refused = not_drawn
            .iter()
            .any(|entry| entry.source == *id && entry.reason == WINDOW_REFUSED);
        if !refused && !matches!(status, SourceStatus::Open | SourceStatus::Waiting) {
            continue;
        }
        if let Some(SourceKind::Window {
            target: Some(target),
            ..
        }) = collection.source(*id).map(|source| &source.kind)
        {
            match protection.window_protection(&target.key) {
                CaptureProtection::Visible => {}
                CaptureProtection::DrawnBlack => *status = SourceStatus::Protected,
                CaptureProtection::Excluded => *status = SourceStatus::Excluded,
            }
        }
    }
    statuses
}

/// The status of a source of `kind` the preview does not draw for
/// `reason`. `pictured`: the source delivered a picture the layout was
/// made with, so the reason is the layout's, not the capture's.
fn not_drawn_status(kind: &SourceKind, reason: &str, pictured: bool) -> SourceStatus {
    let layout = [Skipped::Unsupported, Skipped::Clipped]
        .iter()
        .any(|skipped| skipped.reason() == reason);
    if reason == Skipped::NoFrame.reason() {
        return SourceStatus::Waiting;
    }
    if let SourceKind::VideoDevice {
        device: Some(_), ..
    } = kind
    {
        return match DeviceProblem::of_reason(reason) {
            Some(DeviceProblem::NotConnected) => SourceStatus::AwaitingDevice,
            Some(_) => SourceStatus::Lost {
                reason: reason.to_owned(),
            },
            None => SourceStatus::NotDrawn {
                reason: reason.to_owned(),
            },
        };
    }
    let capture_with_target = matches!(
        kind,
        SourceKind::Display {
            target: Some(_),
            ..
        } | SourceKind::Window {
            target: Some(_),
            ..
        }
    );
    if capture_with_target && !layout && !pictured {
        SourceStatus::Lost {
            reason: reason.to_owned(),
        }
    } else {
        SourceStatus::NotDrawn {
            reason: reason.to_owned(),
        }
    }
}

/// The status of a camera or capture card source followed by a link in
/// `state` (ADR-0164). `pictured`: its session delivered a first frame.
#[must_use]
pub fn video_device_status(state: &LinkState, pictured: bool) -> SourceStatus {
    match state {
        LinkState::Idle => SourceStatus::NotDrawn {
            reason: "Choose a camera or capture card.".to_owned(),
        },
        LinkState::Active { .. } if pictured => SourceStatus::Open,
        LinkState::Opening { .. } | LinkState::Active { .. } => SourceStatus::Waiting,
        LinkState::Lost { .. } => SourceStatus::AwaitingDevice,
        LinkState::Stopped { problem, .. } => SourceStatus::Lost {
            reason: match problem {
                LinkProblem::AccessDenied => DeviceProblem::AccessDenied,
                LinkProblem::TooManyFailures { .. } => DeviceProblem::TooManyFailures,
                LinkProblem::NoCompatibleMode(_) => DeviceProblem::NoCompatibleMode,
            }
            .reason()
            .to_owned(),
        },
    }
}

#[cfg(test)]
#[path = "source_status/tests.rs"]
mod tests;

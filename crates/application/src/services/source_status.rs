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
//! Given the preview of the Mobile canvas
//! ([`PreviewSourceStatus::with_mobile`]), it also says how the sources are
//! that only that canvas shows (ADR-0419), as they are in the frame that
//! preview drew last. What the PC preview says of a source counts first.
//!
//! [`SourceReconnects`] carries Reconnect from the views to whatever holds
//! the scene inputs: each holder keeps a [`ReconnectCursor`] and reopens
//! the sources asked since it last looked, once each.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use openrecord_domain::canvas::Size;
use openrecord_domain::ids::{SceneId, SourceId};
use openrecord_domain::scene::{render_list, SceneCollection};
use openrecord_domain::source::{SourceKind, VideoModeChoice};
use openrecord_domain::studio::StudioCanvas;

use crate::ports::program::{NotDrawn, PreviewStatus, ProgramPreview};
use crate::ports::source_status::{
    CaptureProtection, ContentProtectionProbe, NoContentProtectionProbe, SourceStatus,
    SourceStatusPort,
};
use crate::services::scene::SceneService;
use crate::services::scene_sources::inputs::{Inputs, WINDOW_REFUSED};
use crate::services::scene_sources::layers::Skipped;
use crate::services::video_devices::{DeviceProblem, LinkProblem, LinkState};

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
    /// The preview of the Mobile canvas, if there is one.
    mobile: Option<Arc<dyn ProgramPreview>>,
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
            mobile: None,
            reconnects: None,
            protection: Arc::new(NoContentProtectionProbe),
        }
    }

    /// The same statuses, with those of the sources only `mobile` shows,
    /// the preview of the Mobile canvas. Stopped, it says nothing.
    #[must_use]
    pub fn with_mobile(mut self, mobile: Option<Arc<dyn ProgramPreview>>) -> Self {
        self.mobile = mobile;
        self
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

impl PreviewSourceStatus {
    /// Add to `statuses` those of the active scene as the preview lays it
    /// out.
    fn add_active(&self, statuses: &mut HashMap<SourceId, SourceStatus>) {
        let PreviewStatus::Running { not_drawn, .. } = self.preview.status() else {
            return;
        };
        let Some(active) = self.scenes.active() else {
            return;
        };
        let shown = Shown {
            collection: &self.scenes.snapshot(),
            scene: active,
            canvas: StudioCanvas::Pc,
            sizes: &self.preview.source_sizes(),
            not_drawn: &not_drawn,
            other_formats: self.preview.other_formats(),
        };
        shown.add_to(statuses, self.protection.as_ref());
    }

    /// Add to `statuses` those of the scene the Mobile canvas's preview drew
    /// last, from the scenes it drew it from: in studio mode it is not the
    /// active scene.
    fn add_mobile(&self, statuses: &mut HashMap<SourceId, SourceStatus>) {
        let Some(mobile) = &self.mobile else {
            return;
        };
        let PreviewStatus::Running { not_drawn, .. } = mobile.status() else {
            return;
        };
        let Some(drawn) = mobile.drawn() else {
            return;
        };
        let Some(scene) = drawn.scene else {
            return;
        };
        let shown = Shown {
            collection: &drawn.collection,
            scene,
            canvas: StudioCanvas::Mobile,
            sizes: &drawn.sizes,
            not_drawn: &not_drawn,
            other_formats: mobile.other_formats(),
        };
        shown.add_to(statuses, self.protection.as_ref());
    }
}

impl SourceStatusPort for PreviewSourceStatus {
    fn statuses(&self) -> HashMap<SourceId, SourceStatus> {
        let mut statuses = HashMap::new();
        self.add_active(&mut statuses);
        self.add_mobile(&mut statuses);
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

/// A scene as a preview shows it.
struct Shown<'a> {
    collection: &'a SceneCollection,
    scene: SceneId,
    /// The canvas it is laid out on, which chooses its items.
    canvas: StudioCanvas,
    /// The sizes its sources were laid out with.
    sizes: &'a HashMap<SourceId, Size>,
    /// What the preview did not draw.
    not_drawn: &'a [NotDrawn],
    /// The cameras drawn in the format of another source.
    other_formats: HashMap<SourceId, VideoModeChoice>,
}

impl Shown<'_> {
    /// Add the statuses of its sources that `statuses` does not have.
    fn add_to(
        self,
        statuses: &mut HashMap<SourceId, SourceStatus>,
        protection: &dyn ContentProtectionProbe,
    ) {
        let mut found = self.laid_out();
        found.retain(|source, _| !statuses.contains_key(source));
        self.say_protected(&mut found, protection);
        for (source, running) in self.other_formats {
            if let Some(status @ SourceStatus::Open) = found.get_mut(&source) {
                *status = SourceStatus::OtherFormat { running };
            }
        }
        statuses.extend(found);
    }

    /// The statuses of its sources, windows not asked about.
    fn laid_out(&self) -> HashMap<SourceId, SourceStatus> {
        let Self {
            collection,
            sizes,
            not_drawn,
            ..
        } = *self;
        // Only which sources are shown matters, not where.
        let Ok(list) = render_list(collection, self.scene, self.canvas.stage(), &|source| {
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
            let pictured =
                sizes.contains_key(&entry.source) && source.kind.intrinsic_size().is_none();
            let status = not_drawn_status(&source.kind, &entry.reason, pictured);
            statuses.insert(entry.source, status);
        }
        statuses
    }

    /// Say which windows of `statuses` the system keeps from a capture, as
    /// `protection` tells.
    fn say_protected(
        &self,
        statuses: &mut HashMap<SourceId, SourceStatus>,
        protection: &dyn ContentProtectionProbe,
    ) {
        for (id, status) in statuses {
            // A protected window may deliver no picture at all, or be refused
            // to a capture (Windows Server 2025): one that waits for its first
            // picture and one refused are asked about too.
            let refused = self
                .not_drawn
                .iter()
                .any(|entry| entry.source == *id && entry.reason == WINDOW_REFUSED);
            if !refused && !matches!(status, SourceStatus::Open | SourceStatus::Waiting) {
                continue;
            }
            if let Some(SourceKind::Window {
                target: Some(target),
                ..
            }) = self.collection.source(*id).map(|source| &source.kind)
            {
                match protection.window_protection(&target.key) {
                    CaptureProtection::Visible => {}
                    CaptureProtection::DrawnBlack => *status = SourceStatus::Protected,
                    CaptureProtection::Excluded => *status = SourceStatus::Excluded,
                }
            }
        }
    }
}

/// The status of a source of `kind` the preview does not draw for
/// `reason`. `pictured`: the source delivered a picture the layout was
/// made with, so the reason is the layout's, not the capture's.
fn not_drawn_status(kind: &SourceKind, reason: &str, pictured: bool) -> SourceStatus {
    let layout = [Skipped::Unsupported, Skipped::Clipped, Skipped::Hidden]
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

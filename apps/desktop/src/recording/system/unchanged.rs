//! Whether a pipeline opened now would be the one that runs (ADR-0364):
//! Record and Go Live then join the pipeline of the clips, which keep the
//! seconds they hold.
//!
//! What a pipeline opens with is read when it launches, and read again to
//! compare. It is kept in memory only and never logged: it holds the names
//! of tracks and displays.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use futures::executor::block_on;
use openrecord_application::ports::capture::{
    CaptureSourceId, VideoCaptureSourceDescriptor, VideoSourceKind,
};
use openrecord_application::ports::encoding::BackendId;
use openrecord_application::services::program_output::ProgramRate;
use openrecord_domain::canvas::ConfiguredCanvas;

use super::canvases::saved_set;
use super::{Prepared, SceneShape, SystemProgram};
use crate::recording::plan::program_plan;

/// What a pipeline without sound encodes.
pub(super) const SILENT: &str = "silent";

/// What the pipeline last started was opened with; `None` for what is not
/// known, which nothing equals.
#[derive(Debug, Default)]
pub(super) struct Opened(Mutex<Facts>);

#[derive(Debug, Default)]
struct Facts {
    picture: Option<String>,
    sound: Option<String>,
}

/// Whether `now` differs from `then`, when both are known.
fn differ(then: Option<&String>, now: Option<String>) -> Option<bool> {
    Some(*then? != now?)
}

impl Opened {
    fn lock(&self) -> MutexGuard<'_, Facts> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Nothing is known of the pipeline that starts, until it did.
    pub(super) fn forget(&self) {
        *self.lock() = Facts::default();
    }

    /// The pipeline that started was opened with these.
    pub(super) fn with(&self, picture: Option<String>, sound: String) {
        let sound = Some(sound);
        *self.lock() = Facts { picture, sound };
    }

    pub(super) fn picture_differs(&self, now: Option<String>) -> Option<bool> {
        differ(self.lock().picture.as_ref(), now)
    }

    pub(super) fn sound_differs(&self, now: String) -> Option<bool> {
        differ(self.lock().sound.as_ref(), Some(now))
    }
}

impl SystemProgram {
    /// The picture and the encoder a pipeline opens with on `prepared`:
    /// the device, the canvas and the settings, not what the scene shows,
    /// which a running pipeline follows. `None` for a program made for one
    /// stream or one canvas beside, and when it could not open.
    pub(super) fn picture_now(&self, prepared: &Arc<Prepared>) -> Option<String> {
        if self.encode.is_some() || self.canvas_id.is_some() || self.pictured.is_some() {
            return None;
        }
        let (source, shape) = if self.scene_in_use(prepared).is_some() {
            (None, self.scene_shape(prepared.path))
        } else {
            let port = prepared
                .display
                .port(&self.clock, prepared.device().as_ref());
            let display = block_on(port.enumerate())
                .ok()?
                .into_iter()
                .find(|source| source.kind == VideoSourceKind::Display)?;
            (
                Some(display.id),
                self.slowed(SceneShape::of_path(prepared.path)),
            )
        };
        let encoder = self.encoder_now(prepared, shape)?;
        let canvas = saved_set(self.canvases.as_deref()).and_then(|set| {
            let first = set.enabled().next()?;
            Some((first.id(), ConfiguredCanvas::settings(first).mode))
        });
        Some(format!(
            "{:p} {source:?} {shape:?} {canvas:?} {encoder:?} {:?}",
            Arc::as_ptr(prepared),
            self.processing(),
        ))
    }

    /// The settings the encoder of `prepared` opens with for a recording.
    fn encoder_now(
        &self,
        prepared: &Prepared,
        shape: SceneShape,
    ) -> Option<(BackendId, impl std::fmt::Debug)> {
        // The encoder does not depend on what is captured.
        let source = VideoCaptureSourceDescriptor {
            id: CaptureSourceId::new("compared"),
            kind: VideoSourceKind::Display,
            display_name: String::new(),
            native_resolution: None,
            max_frame_rate: None,
            supports_hdr: false,
            has_audio: false,
        };
        let rate = ProgramRate::Recording;
        let plan = shape.apply(program_plan(prepared.path, rate, source));
        let plan = self.settled(prepared, plan, rate).ok()?;
        Some((plan.encoder_backend, plan.encoder))
    }

    /// The audio tracks a shared pipeline opens with now; [`SILENT`] when it
    /// has none. One whose tracks did not start is kept under the tracks it
    /// was to have, and so is not opened again and again for them.
    pub(super) fn sound_now(&self) -> String {
        self.sound
            .as_ref()
            .and_then(|sound| sound.shared_facts().ok())
            .unwrap_or_else(|| SILENT.to_owned())
    }
}

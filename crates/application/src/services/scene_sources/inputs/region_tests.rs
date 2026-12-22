//! A display source with a region is captured through the region capture
//! port, cropped to that region (ADR-0107, ADR-0196): a new region opens
//! the display again, a display without one opens whole, and without a
//! region port nothing of the display is shown.

use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use openrecord_domain::ids::SourceId;
use openrecord_domain::source::{CaptureTarget, SourceKind, SourceRegion};
use openrecord_media_core::{FrameRate, VideoFrame};

use super::{InputPorts, Inputs, NO_REGIONS, REGION_OUTSIDE};
use crate::ports::capture::{
    CaptureError, CaptureRegion, CaptureSourceId, DisplayLayout, PermissionKind, PermissionState,
    RegionCapturePort, VideoCaptureConfig, VideoCaptureMetricsSnapshot, VideoCaptureOpenResult,
    VideoCapturePort, VideoCaptureSession, VideoCaptureSourceDescriptor, VideoSourceKind,
};
use crate::ports::program::StillImageLoader;
use crate::services::scene::SceneService;
use crate::ApplicationError;

const DISPLAY_KEY: &str = "display-1";

struct NoImages;

impl StillImageLoader for NoImages {
    fn load(&self, _: &Path) -> Result<VideoFrame, String> {
        Err("No images here.".into())
    }
}

/// A session that does nothing.
#[derive(Debug)]
struct Idle(VideoCaptureSourceDescriptor);

impl VideoCaptureSession for Idle {
    fn start(&mut self) -> Result<(), CaptureError> {
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        Ok(())
    }

    fn descriptor(&self) -> &VideoCaptureSourceDescriptor {
        &self.0
    }

    fn metrics(&self) -> VideoCaptureMetricsSnapshot {
        VideoCaptureMetricsSnapshot::default()
    }
}

/// What a capture was opened as: the whole display, or a region of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Open {
    Whole,
    Region(CaptureRegion),
}

/// Lists one display, answers every permission with `answer`, opens the
/// whole display or a region of it, and remembers which; a region wider
/// than 1920 pixels does not fit.
struct System {
    answer: PermissionState,
    opened: Mutex<Vec<Open>>,
}

impl System {
    fn new(answer: PermissionState) -> Arc<Self> {
        Arc::new(Self {
            answer,
            opened: Mutex::new(Vec::new()),
        })
    }

    fn opened(&self) -> Vec<Open> {
        self.opened.lock().unwrap().clone()
    }

    fn session(source: &VideoCaptureSourceDescriptor) -> VideoCaptureOpenResult {
        let (_, frames) = crossbeam_channel::bounded(1);
        let (_, events) = crossbeam_channel::bounded(1);
        VideoCaptureOpenResult {
            session: Box::new(Idle(source.clone())),
            frames,
            events,
        }
    }
}

#[async_trait]
impl VideoCapturePort for System {
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        Ok(vec![VideoCaptureSourceDescriptor {
            id: CaptureSourceId::new(DISPLAY_KEY),
            kind: VideoSourceKind::Display,
            display_name: "Display".into(),
            native_resolution: None,
            max_frame_rate: None,
            supports_hdr: false,
            has_audio: false,
        }])
    }

    async fn permission_state(
        &self,
        _kind: PermissionKind,
    ) -> Result<PermissionState, ApplicationError> {
        Ok(self.answer)
    }

    async fn open(
        &self,
        source: &VideoCaptureSourceDescriptor,
        _config: VideoCaptureConfig,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        self.opened.lock().unwrap().push(Open::Whole);
        Ok(Self::session(source))
    }
}

#[async_trait]
impl RegionCapturePort for System {
    async fn display_layout(&self) -> Result<Vec<DisplayLayout>, ApplicationError> {
        Ok(Vec::new())
    }

    async fn open_region(
        &self,
        source: &VideoCaptureSourceDescriptor,
        _config: VideoCaptureConfig,
        region: CaptureRegion,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        if u64::from(region.x) + u64::from(region.width) > 1920 {
            return Err(CaptureError::UnsupportedConfig("outside".into()));
        }
        self.opened.lock().unwrap().push(Open::Region(region));
        Ok(Self::session(source))
    }
}

/// Inputs capturing through `system`, cropping through it when `crop`.
fn cropping(system: &Arc<System>, crop: bool) -> Inputs {
    Inputs::new(InputPorts {
        capture: Some(Arc::clone(system) as Arc<dyn VideoCapturePort>),
        capture_unavailable: "No capture here.".into(),
        images: Arc::new(NoImages),
        frame_rate: FrameRate::FPS_30,
    })
    .with_regions(crop.then(|| Arc::clone(system) as Arc<dyn RegionCapturePort>))
}

/// One scene showing the display, with `region`.
fn display_scene(region: Option<SourceRegion>) -> (SceneService, SourceId) {
    let scenes = SceneService::in_memory();
    let scene = scenes.add_scene(Some("Main")).unwrap();
    scenes.set_active(scene).unwrap();
    let (source, _) = scenes
        .add_source(
            scene,
            SourceKind::Display {
                target: Some(CaptureTarget {
                    key: DISPLAY_KEY.into(),
                    label: "Display".into(),
                }),
                cursor: true,
            },
            None,
        )
        .unwrap();
    scenes.set_source_region(source, region, None).unwrap();
    (scenes, source)
}

/// Poll `inputs` until `done`, for up to five seconds.
fn wait_for(inputs: &mut Inputs, what: &str, mut done: impl FnMut(&Inputs) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        inputs.poll();
        if done(inputs) {
            return;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn problem(inputs: &Inputs, source: SourceId) -> Option<String> {
    inputs
        .problems()
        .find(|(id, _)| *id == source)
        .map(|(_, reason)| reason.to_owned())
}

#[test]
fn a_display_with_a_region_is_captured_cropped_and_reopened_when_it_changes() {
    let system = System::new(PermissionState::Granted);
    let (scenes, source) = display_scene(Some(SourceRegion::new(100, 50, 640, 360)));
    let mut inputs = cropping(&system, true);
    let needed = HashSet::from([source]);

    inputs.reconcile(&scenes.snapshot(), &needed);
    wait_for(&mut inputs, "the region to open", |_| {
        system.opened().len() == 1
    });
    assert_eq!(
        system.opened(),
        [Open::Region(CaptureRegion::new(100, 50, 640, 360))]
    );

    // The same settings keep the capture.
    inputs.reconcile(&scenes.snapshot(), &needed);
    std::thread::sleep(Duration::from_millis(20));
    assert_eq!(system.opened().len(), 1);

    // A new region opens the display again, cropped to it.
    scenes
        .set_source_region(source, Some(SourceRegion::new(0, 0, 320, 180)), None)
        .unwrap();
    inputs.reconcile(&scenes.snapshot(), &needed);
    wait_for(&mut inputs, "the new region to open", |_| {
        system.opened().len() == 2
    });
    assert_eq!(
        system.opened()[1],
        Open::Region(CaptureRegion::new(0, 0, 320, 180))
    );

    // Without a region the whole display opens.
    scenes.set_source_region(source, None, None).unwrap();
    inputs.reconcile(&scenes.snapshot(), &needed);
    wait_for(&mut inputs, "the whole display to open", |_| {
        system.opened().len() == 3
    });
    assert_eq!(system.opened()[2], Open::Whole);
    assert_eq!(problem(&inputs, source), None);
}

#[test]
fn without_a_region_port_nothing_of_a_cropped_display_is_shown() {
    let system = System::new(PermissionState::Granted);
    let (scenes, source) = display_scene(Some(SourceRegion::new(100, 50, 640, 360)));
    let mut inputs = cropping(&system, false);

    inputs.reconcile(&scenes.snapshot(), &HashSet::from([source]));
    inputs.poll();

    assert_eq!(problem(&inputs, source).as_deref(), Some(NO_REGIONS));
    assert!(system.opened().is_empty(), "the whole display was opened");
}

#[test]
fn a_region_opens_only_the_way_the_system_allows_and_only_where_it_fits() {
    let refused = System::new(PermissionState::Denied);
    let (scenes, source) = display_scene(Some(SourceRegion::new(100, 50, 640, 360)));
    let mut inputs = cropping(&refused, true);
    inputs.reconcile(&scenes.snapshot(), &HashSet::from([source]));
    wait_for(&mut inputs, "the refusal", |inputs| {
        problem(inputs, source).is_some()
    });
    assert_eq!(
        problem(&inputs, source).as_deref(),
        Some(super::DISPLAY.refused)
    );
    assert!(refused.opened().is_empty(), "a refused display was opened");

    let system = System::new(PermissionState::Granted);
    let (scenes, source) = display_scene(Some(SourceRegion::new(1800, 0, 640, 360)));
    let mut inputs = cropping(&system, true);
    inputs.reconcile(&scenes.snapshot(), &HashSet::from([source]));
    wait_for(&mut inputs, "the region to be refused", |inputs| {
        problem(inputs, source).is_some()
    });
    assert_eq!(problem(&inputs, source).as_deref(), Some(REGION_OUTSIDE));
    assert!(system.opened().is_empty(), "the whole display was opened");
}

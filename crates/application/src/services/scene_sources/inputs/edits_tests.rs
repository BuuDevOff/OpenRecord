//! How long the last picture of an edited capture stays (ADR-0295),
//! timed by a manual clock, over a fake capture.

use std::collections::HashSet;
use std::fmt;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use crossbeam_channel::Sender;
use openrecord_domain::ids::SourceId;
use openrecord_domain::source::{CaptureTarget, SourceKind};
use openrecord_media_core::{FrameRate, ManualMediaClock, Timestamp, VideoFrame};

use super::edits::HOLD_LIMIT;
use super::{solid_frame, InputPorts, Inputs};
use crate::errors::ApplicationError;
use crate::ports::capture::{
    CaptureError, CaptureEvent, CaptureSourceId, CapturedVideoFrame, PermissionKind,
    PermissionState, VideoCaptureConfig, VideoCaptureMetricsSnapshot, VideoCaptureOpenResult,
    VideoCapturePort, VideoCaptureSession, VideoCaptureSourceDescriptor, VideoSourceKind,
};
use crate::ports::program::StillImageLoader;
use crate::services::scene::SceneService;

struct NoImages;

impl StillImageLoader for NoImages {
    fn load(&self, _: &Path) -> Result<VideoFrame, String> {
        Err("No images here.".into())
    }
}

struct Session {
    source: VideoCaptureSourceDescriptor,
    _frames: Sender<CapturedVideoFrame>,
}

impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Session").finish_non_exhaustive()
    }
}

impl VideoCaptureSession for Session {
    fn start(&mut self) -> Result<(), CaptureError> {
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        Ok(())
    }

    fn descriptor(&self) -> &VideoCaptureSourceDescriptor {
        &self.source
    }

    fn metrics(&self) -> VideoCaptureMetricsSnapshot {
        VideoCaptureMetricsSnapshot::default()
    }
}

/// Two displays; only the first session opened sends a picture.
#[derive(Default)]
struct OnePicture {
    opened: Mutex<Vec<String>>,
    /// Where the last session says what happens to it.
    events: Mutex<Option<Sender<CaptureEvent>>>,
}

#[async_trait]
impl VideoCapturePort for OnePicture {
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        let display = |key: &str| VideoCaptureSourceDescriptor {
            id: CaptureSourceId::new(key),
            kind: VideoSourceKind::Display,
            display_name: "Display".into(),
            native_resolution: None,
            max_frame_rate: None,
            supports_hdr: false,
            has_audio: false,
        };
        Ok(vec![display("one"), display("two")])
    }

    async fn permission_state(
        &self,
        _kind: PermissionKind,
    ) -> Result<PermissionState, ApplicationError> {
        Ok(PermissionState::Granted)
    }

    async fn open(
        &self,
        source: &VideoCaptureSourceDescriptor,
        _config: VideoCaptureConfig,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        let (sender, frames) = crossbeam_channel::bounded(1);
        let (said, events) = crossbeam_channel::bounded(4);
        *self.events.lock().unwrap() = Some(said);
        let mut opened = self.opened.lock().unwrap();
        if opened.is_empty() {
            sender
                .send(CapturedVideoFrame {
                    frame: solid_frame(0xFFFF_FFFF),
                    source: source.id.clone(),
                    capture_pts: Timestamp::from_nanos(0),
                    dropped_since_last: 0,
                })
                .unwrap();
        }
        opened.push(source.id.as_str().to_owned());
        Ok(VideoCaptureOpenResult {
            session: Box::new(Session {
                source: source.clone(),
                _frames: sender,
            }),
            frames,
            events,
        })
    }
}

fn display(key: &str, label: &str, cursor: bool) -> SourceKind {
    SourceKind::Display {
        target: Some(CaptureTarget {
            key: key.into(),
            label: label.into(),
        }),
        cursor,
    }
}

struct Rig {
    scenes: SceneService,
    source: SourceId,
    clock: Arc<ManualMediaClock>,
    capture: Arc<OnePicture>,
    inputs: Inputs,
}

impl Rig {
    /// The first display shown, with its picture.
    fn shown() -> Self {
        let scenes = SceneService::in_memory();
        let scene = scenes.add_scene(Some("Main")).unwrap();
        let (source, _) = scenes
            .add_source(scene, display("one", "First", true), None)
            .unwrap();
        let clock = Arc::new(ManualMediaClock::new());
        let capture = Arc::new(OnePicture::default());
        let inputs = Inputs::new(InputPorts {
            capture: Some(Arc::clone(&capture) as _),
            capture_unavailable: String::new(),
            images: Arc::new(NoImages),
            frame_rate: FrameRate::FPS_30,
        })
        .with_clock(Arc::clone(&clock) as _);
        let mut rig = Self {
            scenes,
            source,
            clock,
            capture,
            inputs,
        };
        rig.show();
        rig.poll_until("the first picture", Self::drawn);
        rig
    }

    fn show(&mut self) {
        self.inputs
            .reconcile(&self.scenes.snapshot(), &HashSet::from([self.source]));
    }

    fn edit(&mut self, kind: SourceKind) {
        self.scenes
            .set_source_kind(self.source, kind, None)
            .unwrap();
        self.show();
    }

    fn at(&mut self, time: Duration) {
        self.clock
            .set(Timestamp::from_nanos(
                i64::try_from(time.as_nanos()).unwrap(),
            ))
            .unwrap();
        self.inputs.poll();
    }

    fn drawn(&self) -> bool {
        !self.inputs.frames().0.is_empty()
    }

    fn opened(&self) -> Vec<String> {
        self.capture.opened.lock().unwrap().clone()
    }

    fn poll_until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(20);
        self.inputs.poll();
        while !done(self) {
            assert!(Instant::now() < deadline, "waited for {what}");
            std::thread::sleep(Duration::from_millis(2));
            self.inputs.poll();
        }
    }
}

const JUST_BEFORE: Duration = Duration::from_millis(1);

#[test]
fn a_still_picture_of_the_same_display_stays_as_long_as_it_takes() {
    let mut rig = Rig::shown();
    rig.edit(display("one", "First", false));
    rig.poll_until("the new capture", |rig| rig.opened().len() == 2);
    rig.at(Duration::from_secs(3_600));
    assert!(
        rig.drawn(),
        "the display did not change: nothing is missing"
    );
}

#[test]
fn the_picture_of_another_display_goes_when_the_new_one_sends_none() {
    let mut rig = Rig::shown();
    rig.edit(display("two", "Second", true));
    rig.poll_until("the new capture", |rig| rig.opened().len() == 2);
    rig.at(HOLD_LIMIT.checked_sub(JUST_BEFORE).unwrap());
    assert!(rig.drawn());
    // Another edit of the same display does not make the old one last.
    rig.edit(display("two", "Second", false));
    rig.at(HOLD_LIMIT);
    assert!(!rig.drawn(), "a display no longer chosen is shown");
}

#[test]
fn a_picture_with_nothing_left_to_show_goes_even_for_the_same_display() {
    let mut rig = Rig::shown();
    rig.edit(display("one", "First", false));
    rig.poll_until("the new capture", |rig| rig.opened().len() == 2);
    let say = |rig: &Rig, event| {
        let said = rig.capture.events.lock().unwrap();
        said.as_ref().unwrap().send(event).unwrap();
    };
    // A capture may start without a signal: that alone takes nothing away.
    say(&rig, CaptureEvent::SignalLost);
    rig.poll_until("the event", |rig| {
        rig.capture
            .events
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .is_empty()
    });
    assert!(rig.drawn());
    say(&rig, CaptureEvent::SignalRestored);
    rig.at(HOLD_LIMIT * 2);
    assert!(rig.drawn(), "the display is there again, and still");
    say(&rig, CaptureEvent::SignalLost);
    rig.at(HOLD_LIMIT * 3);
    assert!(!rig.drawn(), "a display without a picture is shown");
}

#[test]
fn a_display_that_cannot_be_opened_leaves_no_picture_and_says_why() {
    let mut rig = Rig::shown();
    rig.edit(display("three", "Third", true));
    assert!(rig.drawn());
    rig.poll_until("the reason", |rig| rig.inputs.problems().next().is_some());
    assert!(!rig.drawn());
}

#[test]
fn a_new_label_alone_does_not_open_the_display_again() {
    let mut rig = Rig::shown();
    rig.edit(display("one", "Renamed", true));
    assert!(rig.drawn());
    rig.edit(display("one", "Renamed", false));
    rig.poll_until("one more capture", |rig| rig.opened().len() == 2);
}

#[test]
fn another_collection_keeps_a_like_capture_but_no_other_picture() {
    let mut rig = Rig::shown();
    rig.inputs.follow_collection(1);
    rig.show();
    assert!(rig.drawn(), "the same capture runs on");
    assert_eq!(rig.opened().len(), 1);
    rig.inputs.follow_collection(2);
    rig.edit(display("one", "First", false));
    assert!(!rig.drawn(), "the former collection's picture is not kept");
}

#[test]
fn a_picture_held_for_an_edit_does_not_cross_a_collection_switch() {
    let mut rig = Rig::shown();
    rig.edit(display("two", "Second", true));
    assert!(rig.drawn());
    // The other collection has a source with this number and settings.
    rig.inputs.follow_collection(1);
    rig.show();
    assert!(!rig.drawn(), "a display of the former collection is shown");
}

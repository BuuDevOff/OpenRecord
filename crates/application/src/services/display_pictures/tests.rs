//! Display pictures over a fake capture adapter (ADR-0196): no display
//! is captured. The arrangement names the placed displays by their
//! capture keys, a picture opens the display once, keeps its first
//! frame, scaled, and closes it, and every failure is one sentence that
//! names no display.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use crossbeam_channel::bounded;
use openrecord_media_core::{ColorSpace, Timestamp};

use super::*;
use crate::errors::ApplicationError;
use crate::ports::capture::{
    CaptureRegion, CaptureSourceId, CapturedVideoFrame, DesktopRect, DisplayLayout, PermissionKind,
    PermissionState, VideoCaptureMetricsSnapshot, VideoCaptureOpenResult, VideoCaptureSession,
    VideoCaptureSourceDescriptor,
};

fn descriptor(id: &str, kind: VideoSourceKind, name: &str) -> VideoCaptureSourceDescriptor {
    VideoCaptureSourceDescriptor {
        id: CaptureSourceId::new(id),
        kind,
        display_name: name.to_owned(),
        native_resolution: None,
        max_frame_rate: None,
        supports_hdr: false,
        has_audio: false,
    }
}

/// A frame of `width` × `height` in `format`, every pixel `pixel`, with
/// `pad` spare bytes at the end of each row.
fn frame(format: PixelFormat, width: u32, height: u32, pixel: [u8; 4], pad: u32) -> VideoFrame {
    let stride = width * 4 + pad;
    let mut data = Vec::new();
    for _ in 0..height {
        for _ in 0..width {
            data.extend_from_slice(&pixel);
        }
        data.extend(std::iter::repeat_n(0xEE, pad as usize));
    }
    VideoFrame::Cpu {
        format,
        width,
        height,
        stride,
        data: data.into(),
        color_space: ColorSpace::BT709_SDR,
        pts: Timestamp::new(0, 30),
    }
}

#[derive(Debug)]
struct Session {
    descriptor: VideoCaptureSourceDescriptor,
    running: Arc<AtomicBool>,
}

impl VideoCaptureSession for Session {
    fn start(&mut self) -> Result<(), CaptureError> {
        self.running.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        self.running.store(false, Ordering::SeqCst);
        Ok(())
    }

    fn descriptor(&self) -> &VideoCaptureSourceDescriptor {
        &self.descriptor
    }

    fn metrics(&self) -> VideoCaptureMetricsSnapshot {
        VideoCaptureMetricsSnapshot::default()
    }
}

/// Two displays and a window; a display opened delivers `first` once,
/// or nothing when it is `None`.
struct Fake {
    first: Mutex<Option<VideoFrame>>,
    permission: PermissionState,
    opened: Mutex<Vec<(String, bool)>>,
    running: Arc<AtomicBool>,
    layouts: AtomicUsize,
}

impl Fake {
    fn new(first: Option<VideoFrame>) -> Arc<Self> {
        Arc::new(Self {
            first: Mutex::new(first),
            permission: PermissionState::Granted,
            opened: Mutex::new(Vec::new()),
            running: Arc::new(AtomicBool::new(false)),
            layouts: AtomicUsize::new(0),
        })
    }

    fn pictures(self: &Arc<Self>) -> CaptureDisplayPictures {
        CaptureDisplayPictures::new(Arc::clone(self) as _, Arc::clone(self) as _)
            .with_wait(Duration::from_millis(50))
    }
}

#[async_trait]
impl VideoCapturePort for Fake {
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        Ok(vec![
            descriptor("display:1", VideoSourceKind::Display, "Built-in"),
            descriptor("window:9", VideoSourceKind::Window, "Editor"),
            descriptor("display:2", VideoSourceKind::Display, "Side"),
        ])
    }

    async fn permission_state(
        &self,
        _: PermissionKind,
    ) -> Result<PermissionState, ApplicationError> {
        Ok(self.permission)
    }

    async fn open(
        &self,
        source: &VideoCaptureSourceDescriptor,
        config: VideoCaptureConfig,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        self.opened
            .lock()
            .unwrap()
            .push((source.id.as_str().to_owned(), config.capture_cursor));
        let (frames_tx, frames) = bounded(1);
        let (_, events) = bounded(1);
        if let Some(frame) = self.first.lock().unwrap().take() {
            frames_tx
                .send(CapturedVideoFrame {
                    frame,
                    source: source.id.clone(),
                    capture_pts: Timestamp::new(0, 30),
                    dropped_since_last: 0,
                })
                .unwrap();
        }
        Ok(VideoCaptureOpenResult {
            session: Box::new(Session {
                descriptor: source.clone(),
                running: Arc::clone(&self.running),
            }),
            frames,
            events,
        })
    }
}

#[async_trait]
impl RegionCapturePort for Fake {
    async fn display_layout(&self) -> Result<Vec<DisplayLayout>, ApplicationError> {
        self.layouts.fetch_add(1, Ordering::SeqCst);
        Ok(vec![
            DisplayLayout {
                source: CaptureSourceId::new("display:1"),
                bounds: DesktopRect::new(0, 0, 1536, 864),
                pixel_size: (1920, 1080),
                primary: true,
            },
            DisplayLayout {
                source: CaptureSourceId::new("display:2"),
                bounds: DesktopRect::new(1536, -200, 2560, 1440),
                pixel_size: (2560, 1440),
                primary: false,
            },
            // Placed but not listed: left out.
            DisplayLayout {
                source: CaptureSourceId::new("display:3"),
                bounds: DesktopRect::new(-800, 0, 800, 600),
                pixel_size: (800, 600),
                primary: false,
            },
        ])
    }

    async fn open_region(
        &self,
        _: &VideoCaptureSourceDescriptor,
        _: VideoCaptureConfig,
        _: CaptureRegion,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        Err(CaptureError::UnsupportedConfig("not used".into()))
    }
}

#[test]
fn the_arrangement_names_the_placed_displays_by_their_keys() {
    let fake = Fake::new(None);
    let placed = fake.pictures().arrangement().unwrap();
    assert_eq!(
        placed,
        vec![
            PlacedDisplay {
                target: CaptureTarget {
                    key: "display:1".into(),
                    label: "Built-in".into(),
                },
                bounds: DesktopRect::new(0, 0, 1536, 864),
                pixel_size: Size::new(1920, 1080),
                primary: true,
            },
            PlacedDisplay {
                target: CaptureTarget {
                    key: "display:2".into(),
                    label: "Side".into(),
                },
                bounds: DesktopRect::new(1536, -200, 2560, 1440),
                pixel_size: Size::new(2560, 1440),
                primary: false,
            },
        ]
    );
    assert!(
        fake.opened.lock().unwrap().is_empty(),
        "placing opens nothing"
    );
}

#[test]
fn a_picture_is_the_first_frame_scaled_and_the_display_is_closed() {
    let fake = Fake::new(Some(frame(
        PixelFormat::Bgra8,
        1920,
        1080,
        [10, 20, 30, 0],
        64,
    )));
    let picture = fake.pictures().still("display:2", 640).unwrap();
    assert_eq!((picture.width, picture.height), (640, 360));
    assert_eq!(picture.bgra.len(), 640 * 360 * 4);
    let (pixels, rest) = picture.bgra.as_chunks::<4>();
    assert!(rest.is_empty(), "whole pixels");
    assert!(pixels.iter().all(|pixel| *pixel == [10, 20, 30, 255]));
    assert_eq!(
        *fake.opened.lock().unwrap(),
        vec![("display:2".to_owned(), false)],
        "opened once, without the cursor"
    );
    assert!(!fake.running.load(Ordering::SeqCst), "closed again");
}

#[test]
fn an_rgba_frame_is_given_as_bgra_and_a_small_one_is_not_enlarged() {
    let fake = Fake::new(Some(frame(PixelFormat::Rgba8, 30, 40, [1, 2, 3, 4], 0)));
    let picture = fake.pictures().still("display:1", 640).unwrap();
    assert_eq!((picture.width, picture.height), (30, 40));
    assert_eq!(&picture.bgra[..4], &[3, 2, 1, 255]);
}

#[test]
fn a_tall_display_is_scaled_by_its_height() {
    let tall = frame(PixelFormat::Bgra8, 1080, 1920, [0, 0, 0, 0], 0);
    let picture = scaled(&tall, 320).unwrap();
    assert_eq!((picture.width, picture.height), (180, 320));
}

#[test]
fn scaling_averages_the_pixels_each_one_covers() {
    // Two columns, black then white, halved: grey.
    let mut data = Vec::new();
    for _ in 0..2 {
        data.extend_from_slice(&[0, 0, 0, 255, 255, 255, 255, 255]);
    }
    let frame = VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width: 2,
        height: 2,
        stride: 8,
        data: data.into(),
        color_space: ColorSpace::BT709_SDR,
        pts: Timestamp::new(0, 30),
    };
    let picture = scaled(&frame, 1).unwrap();
    assert_eq!((picture.width, picture.height), (1, 1));
    assert_eq!(&picture.bgra[..], &[127, 127, 127, 255]);
}

#[test]
fn a_frame_that_cannot_be_read_gives_no_picture() {
    assert!(scaled(&frame(PixelFormat::Nv12, 4, 4, [0; 4], 0), 4).is_none());
    let short = VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width: 4,
        height: 4,
        stride: 16,
        data: vec![0; 20].into(),
        color_space: ColorSpace::BT709_SDR,
        pts: Timestamp::new(0, 30),
    };
    assert!(scaled(&short, 4).is_none());
}

#[test]
fn every_failure_is_one_sentence_naming_no_display() {
    let fake = Fake::new(None);
    let pictures = fake.pictures();
    assert_eq!(
        pictures.still("display:1", 640),
        Err("No picture of the display could be taken.".to_owned())
    );
    assert!(
        !fake.running.load(Ordering::SeqCst),
        "closed after the wait"
    );
    assert_eq!(
        pictures.still("display:7", 640),
        Err("The display is not connected.".to_owned())
    );
    assert_eq!(
        pictures.still("window:9", 640),
        Err("The display is not connected.".to_owned()),
        "a window is not a display"
    );
    let denied = Arc::new(Fake {
        permission: PermissionState::Denied,
        ..Arc::into_inner(Fake::new(None)).unwrap()
    });
    assert_eq!(
        denied.pictures().still("display:1", 640),
        Err("Screen capture is not allowed for Open Record.".to_owned())
    );
    assert!(
        denied.opened.lock().unwrap().is_empty(),
        "a refusal opens nothing"
    );
}

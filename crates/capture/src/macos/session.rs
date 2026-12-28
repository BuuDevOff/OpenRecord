//! A ScreenCaptureKit stream of one display or window.
//!
//! ScreenCaptureKit keeps a few pictures of its own and hands each to the
//! stream's output on a queue. The output copies it to memory and lets it
//! go at once, so nothing waits: a frame that finds the session's queue
//! full is dropped there (ADR-0006).
//!
//! A picture may be larger than what it shows, after a window shrank and
//! until the stream has its new size. macOS says with each frame where the
//! content is; only that part is delivered.
//!
//! macOS ends every stream when it turns the display off. The session then
//! only loses its signal, and its watch starts a new stream once the
//! display is back (ADR-0410).

use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use block2::RcBlock;
use crossbeam_channel::Sender;
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{define_class, msg_send, sel, AnyThread, DefinedClass};
use objc2_core_foundation::{
    CFDictionary, CFNumber, CFRetained, CFString, CFType, CGPoint, CGRect, CGSize,
};
use objc2_core_graphics::{kCGColorSpaceSRGB, CGRectMakeWithDictionaryRepresentation};
use objc2_core_media::{CMSampleBuffer, CMTime};
use objc2_core_video::kCVPixelFormatType_32BGRA;
use objc2_foundation::{NSError, NSString};
use objc2_screen_capture_kit::{
    SCContentFilter, SCFrameStatus, SCStream, SCStreamConfiguration, SCStreamDelegate,
    SCStreamErrorCode, SCStreamFrameInfoContentRect, SCStreamFrameInfoScaleFactor,
    SCStreamFrameInfoStatus, SCStreamOutput, SCStreamOutputType,
};
use openrecord_application::ports::capture::{
    CaptureError, CaptureEvent, CaptureRegion, CapturedVideoFrame, VideoCaptureMetricsSnapshot,
    VideoCaptureSession, VideoCaptureSourceDescriptor,
};
use openrecord_media_core::Timestamp;
use tracing::{debug, info, warn};

use super::content::{stream_error, ANSWER_WAIT};
use super::pixels;
use super::watch::SourceWatch;
use crate::region::RegionTracker;
use crate::shared::{DropNewestProducer, Lifecycle};

/// Pictures ScreenCaptureKit keeps, its own default and least: each is
/// copied and let go at once.
const STREAM_PICTURES: isize = 3;

/// What the session, its queue and its watch share.
pub(super) struct Shared {
    pub descriptor: VideoCaptureSourceDescriptor,
    pub lifecycle: Lifecycle,
    pub frames: DropNewestProducer<CapturedVideoFrame>,
    pub events: Sender<CaptureEvent>,
    /// Media-clock nanoseconds minus the host clock's, sampled at open.
    /// Frames are stamped with the host clock (ADR-0007).
    pub host_offset_nanos: i64,
    pub source_closed_reported: AtomicBool,
    /// macOS ended the stream though the source may still be there.
    pub interrupted: AtomicBool,
    /// The region a region capture keeps, clamped to the content's size
    /// (ADR-0107); `None` captures the whole content.
    pub region: Option<Mutex<RegionTracker>>,
    pub signal_losses: AtomicU64,
}

impl Shared {
    /// Lifecycle events are best effort, as in every capture backend.
    fn emit(&self, event: CaptureEvent) {
        let _ = self.events.try_send(event);
    }

    /// Say once that the source is gone, whoever notices first.
    pub(super) fn report_source_closed(&self) {
        if !self.source_closed_reported.swap(true, Ordering::AcqRel) {
            info!(source = %self.descriptor.id, "captured source closed");
            self.emit(CaptureEvent::SourceClosed);
        }
    }

    /// macOS ended the stream with the error `code`.
    fn stream_ended(&self, code: isize) {
        // A display turned off, unplugged or a window closed: the watch
        // tells which. Anything else is over, the user's own stop from the
        // menu bar first of all: never started again without the user.
        if code != SCStreamErrorCode::NoCaptureSource.0 {
            self.report_source_closed();
        } else if !self.interrupted.swap(true, Ordering::AcqRel) {
            self.signal_losses.fetch_add(1, Ordering::Relaxed);
            info!(source = %self.descriptor.id, "screen capture interrupted");
            self.emit(CaptureEvent::SignalLost);
        }
    }

    /// Whether the stream ended and none took over yet.
    pub(super) fn is_interrupted(&self) -> bool {
        self.interrupted.load(Ordering::Acquire)
    }

    /// Take over an interrupted stream with `start`, and say so once it
    /// did.
    pub(super) fn resume(&self, start: impl FnOnce() -> Result<(), CaptureError>) {
        // First, since the new stream may be ended as it starts.
        self.interrupted.store(false, Ordering::Release);
        if let Err(error) = start() {
            debug!(source = %self.descriptor.id, %error, "screen capture not resumed yet");
            self.interrupted.store(true, Ordering::Release);
        } else if !self.is_interrupted() {
            info!(source = %self.descriptor.id, "screen capture resumed");
            self.emit(CaptureEvent::SignalRestored);
        }
    }

    /// The part of a content of `size` to deliver, `None` while no pixel
    /// of the region is inside it. Says when the region leaves and comes
    /// back.
    fn region_of(&self, size: (u32, u32)) -> Option<CaptureRegion> {
        let Some(tracker) = &self.region else {
            return Some(CaptureRegion::whole(size.0, size.1));
        };
        let mut tracker = tracker.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(event) = tracker.resize(size) {
            if event == CaptureEvent::SignalLost {
                self.signal_losses.fetch_add(1, Ordering::Relaxed);
            }
            info!(source = %self.descriptor.id, ?event, "capture region changed visibility");
            self.emit(event);
        }
        tracker.effective()
    }

    /// Copy the picture of `sample`, if it has a new one, and enqueue it.
    fn on_sample(&self, sample: &CMSampleBuffer) {
        if self.lifecycle.gate().is_some() {
            return;
        }
        let info = FrameInfo::of(sample);
        // The others say that nothing changed, or that the source shows
        // nothing for now.
        if info.status != Some(SCFrameStatus::Complete) {
            return;
        }
        // SAFETY: a live sample for the length of this call.
        let (buffer, time) = unsafe { (sample.image_buffer(), sample.presentation_time_stamp()) };
        let Some(buffer) = buffer else { return };
        let content = info.content_in(pixels::size_of(&buffer));
        let Some(region) = self.region_of((content.width, content.height)) else {
            return;
        };
        let region = CaptureRegion::new(
            content.x + region.x,
            content.y + region.y,
            region.width,
            region.height,
        );
        let Some(nanos) = pixels::nanos(time).or_else(pixels::host_nanos) else {
            return;
        };
        // The moment the display shows the picture, which may be a refresh or
        // two from now. Kept so: it is as regular as the display, and what
        // reads it goes by the time between two frames.
        let pts = Timestamp::from_nanos(nanos.saturating_add(self.host_offset_nanos));
        let Some(frame) = pixels::copy(&buffer, region, pts) else {
            self.frames.record_drop();
            warn!(source = %self.descriptor.id, "a captured picture could not be read");
            return;
        };
        // Given back to macOS before the frame goes on.
        drop(buffer);
        self.frames.submit(|dropped_since_last| CapturedVideoFrame {
            frame,
            source: self.descriptor.id.clone(),
            capture_pts: pts,
            dropped_since_last,
        });
    }
}

/// What ScreenCaptureKit says of a frame beside its picture.
#[derive(Debug, Clone, Copy, PartialEq)]
struct FrameInfo {
    status: Option<SCFrameStatus>,
    /// Where the content is in the picture, in points.
    content: Option<CGRect>,
    /// Pixels per point of the picture.
    scale: Option<f64>,
}

impl FrameInfo {
    fn of(sample: &CMSampleBuffer) -> Self {
        let mut info = Self {
            status: None,
            content: None,
            scale: None,
        };
        // SAFETY: a live sample; no array is made when there is none.
        let Some(attachments) = (unsafe { sample.sample_attachments_array(false) }) else {
            return info;
        };
        // SAFETY: documented as an array of dictionaries with string keys.
        let attachments = unsafe { attachments.cast_unchecked::<CFDictionary<CFString, CFType>>() };
        let Some(entry) = attachments.get(0) else {
            return info;
        };
        let value = |key: &NSString| entry.get(key.as_ref());
        // SAFETY: constant strings of ScreenCaptureKit, there since the
        // framework is.
        let (status, content, scale) = unsafe {
            (
                SCStreamFrameInfoStatus,
                SCStreamFrameInfoContentRect,
                SCStreamFrameInfoScaleFactor,
            )
        };
        let number = |key| value(key).and_then(|value| value.downcast::<CFNumber>().ok());
        info.status = number(status)
            .and_then(|status| status.as_i64())
            .and_then(|status| isize::try_from(status).ok())
            .map(SCFrameStatus);
        info.scale = number(scale).and_then(|scale| scale.as_f64());
        info.content = value(content).and_then(rectangle);
        info
    }

    /// The content's part of a picture of `size`: all of it when macOS
    /// does not say, or says one that is not inside.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // Clamped.
    fn content_in(&self, size: (u32, u32)) -> CaptureRegion {
        let whole = CaptureRegion::whole(size.0, size.1);
        let Some(content) = self.content else {
            return whole;
        };
        let scale = self.scale.filter(|scale| *scale > 0.0).unwrap_or(1.0);
        let pixels = |points: f64| (points * scale).round().clamp(0.0, f64::from(u32::MAX)) as u32;
        CaptureRegion::new(
            pixels(content.origin.x),
            pixels(content.origin.y),
            pixels(content.size.width),
            pixels(content.size.height),
        )
        .clamp_to(size)
        .unwrap_or(whole)
    }
}

fn rectangle(value: CFRetained<CFType>) -> Option<CGRect> {
    let value = value.downcast::<CFDictionary>().ok()?;
    let mut rect = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(0.0, 0.0));
    // SAFETY: the call reads a rectangle's dictionary, and answers false
    // for any other; the rectangle is a local.
    unsafe { CGRectMakeWithDictionaryRepresentation(Some(&value), &raw mut rect) }.then_some(rect)
}

define_class!(
    // SAFETY: NSObject asks nothing of its subclasses, and `Output` has no
    // `Drop`.
    #[unsafe(super(NSObject))]
    #[name = "OpenRecordScreenOutput"]
    #[ivars = Arc<Shared>]
    struct Output;

    // SAFETY: nothing more is asked of an object.
    unsafe impl NSObjectProtocol for Output {}

    // SAFETY: the method has the signature of the protocol.
    unsafe impl SCStreamOutput for Output {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn on_sample(&self, _: &SCStream, sample: &CMSampleBuffer, kind: SCStreamOutputType) {
            if kind == SCStreamOutputType::Screen {
                self.ivars().on_sample(sample);
            }
        }
    }

    // SAFETY: the method has the signature of the protocol.
    unsafe impl SCStreamDelegate for Output {
        #[unsafe(method(stream:didStopWithError:))]
        fn on_stopped(&self, _: &SCStream, error: &NSError) {
            info!(code = error.code(), "macOS stopped a screen capture");
            if self.ivars().lifecycle.gate().is_none() {
                self.ivars().stream_ended(error.code());
            }
        }
    }
);

impl Output {
    fn new(shared: Arc<Shared>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(shared);
        // SAFETY: the initialiser of NSObject.
        unsafe { msg_send![super(this), init] }
    }
}

/// What a stream is asked for beside its size.
#[derive(Debug, Clone, Copy)]
pub(super) struct Settings {
    pub cursor: bool,
    /// The least time between two frames.
    pub interval: CMTime,
}

impl Settings {
    fn configuration(self, size: (u32, u32)) -> Retained<SCStreamConfiguration> {
        let pixels = |value: u32| usize::try_from(value.max(1)).unwrap_or(1);
        // SAFETY: plain settings of an object of this call's own, each
        // within what the framework documents.
        unsafe {
            let configuration = SCStreamConfiguration::new();
            configuration.setWidth(pixels(size.0));
            configuration.setHeight(pixels(size.1));
            configuration.setPixelFormat(kCVPixelFormatType_32BGRA);
            configuration.setColorSpaceName(kCGColorSpaceSRGB);
            configuration.setShowsCursor(self.cursor);
            configuration.setMinimumFrameInterval(self.interval);
            configuration.setQueueDepth(STREAM_PICTURES);
            // macOS 14: a window alone comes without its shadow.
            if configuration.respondsToSelector(sel!(setIgnoreShadowsSingleWindow:)) {
                configuration.setIgnoreShadowsSingleWindow(true);
            }
            configuration
        }
    }
}

/// The stream and its output. Shared with the watch, which changes its
/// size and replaces a stream macOS ended.
pub(super) struct Stream {
    running: Mutex<Retained<SCStream>>,
    output: Retained<Output>,
    settings: Settings,
}

// SAFETY: `SCStream` takes calls from any thread: its work is done on
// queues of its own and its answers come on them. The output is immutable
// but for `Shared`, which is made of locks and atomics.
unsafe impl Send for Stream {}
// SAFETY: as above.
unsafe impl Sync for Stream {}

impl Stream {
    pub(super) fn new(
        filter: &SCContentFilter,
        settings: Settings,
        size: (u32, u32),
        shared: Arc<Shared>,
    ) -> Result<Self, CaptureError> {
        let output = Output::new(shared);
        Ok(Self {
            running: Mutex::new(Self::made(&output, filter, settings, size)?),
            output,
            settings,
        })
    }

    /// A stream of what `filter` shows, not started.
    fn made(
        output: &Output,
        filter: &SCContentFilter,
        settings: Settings,
        size: (u32, u32),
    ) -> Result<Retained<SCStream>, CaptureError> {
        let queue = DispatchQueue::new("fr.buudevoff.openrecord.screen", None);
        // SAFETY: a filter and a configuration made for this stream. The
        // stream does not keep its delegate, which this value does until
        // the stream has stopped.
        let stream = unsafe {
            SCStream::initWithFilter_configuration_delegate(
                SCStream::alloc(),
                filter,
                &settings.configuration(size),
                Some(ProtocolObject::from_ref(output)),
            )
        };
        // SAFETY: a serial queue, so the output gets one sample at a time.
        unsafe {
            stream.addStreamOutput_type_sampleHandlerQueue_error(
                ProtocolObject::from_ref(output),
                SCStreamOutputType::Screen,
                Some(&queue),
            )
        }
        .map_err(|error| stream_error("preparing the capture", error.code()))?;
        Ok(stream)
    }

    fn running(&self) -> Retained<SCStream> {
        self.running
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Start a new stream of `size` in place of one macOS ended.
    pub(super) fn restart(
        &self,
        filter: &SCContentFilter,
        size: (u32, u32),
    ) -> Result<(), CaptureError> {
        let made = Self::made(&self.output, filter, self.settings, size)?;
        *self.running.lock().unwrap_or_else(PoisonError::into_inner) = made;
        self.start()
    }

    /// Start, and wait for macOS to say whether it did.
    fn start(&self) -> Result<(), CaptureError> {
        let (answer, answered) = crossbeam_channel::bounded(1);
        let handler = RcBlock::new(move |error: *mut NSError| {
            // SAFETY: null or a live error for the length of this call.
            let _ = answer.try_send(unsafe { error.as_ref() }.map(NSError::code));
        });
        // SAFETY: the block only uses a channel, which any thread may.
        unsafe {
            self.running()
                .startCaptureWithCompletionHandler(Some(&handler));
        };
        match answered.recv_timeout(ANSWER_WAIT) {
            Ok(None) => Ok(()),
            Ok(Some(code)) => Err(stream_error("starting the capture", code)),
            Err(_) => Err(CaptureError::InitializationFailed(
                "macOS did not start the capture".into(),
            )),
        }
    }

    /// Ask for frames of `size` from now on.
    pub(super) fn resize(&self, size: (u32, u32)) {
        // SAFETY: a configuration made for this call.
        unsafe {
            self.running()
                .updateConfiguration_completionHandler(&self.settings.configuration(size), None);
        }
    }

    /// Stop. The stream and its output live until macOS is done with them.
    fn stop(&self) {
        let kept = (self.running(), self.output.clone());
        let held = kept.clone();
        let handler = RcBlock::new(move |_: *mut NSError| {
            let _ = &held;
        });
        // SAFETY: the block owns what it keeps; a stream that already
        // stopped answers with an error, which changes nothing.
        unsafe {
            kept.0.stopCaptureWithCompletionHandler(Some(&handler));
        };
    }
}

/// A live ScreenCaptureKit capture of one display or window.
pub struct MacOsCaptureSession {
    pub(super) shared: Arc<Shared>,
    pub(super) stream: Arc<Stream>,
    pub(super) watch: Option<SourceWatch>,
}

impl fmt::Debug for MacOsCaptureSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MacOsCaptureSession")
            .field("source", &self.shared.descriptor.id)
            .finish_non_exhaustive()
    }
}

impl MacOsCaptureSession {
    fn shutdown(&mut self) {
        if !self.shared.lifecycle.stop() {
            return;
        }
        if let Some(mut watch) = self.watch.take() {
            watch.stop();
        }
        self.stream.stop();
        // Ends the frame stream now, whoever still holds the output.
        self.shared.frames.close();
        self.shared.emit(CaptureEvent::Stopped);
        info!(source = %self.shared.descriptor.id, "screen capture stopped");
    }
}

impl VideoCaptureSession for MacOsCaptureSession {
    fn start(&mut self) -> Result<(), CaptureError> {
        if self.shared.lifecycle.start()? {
            if let Err(error) = self.stream.start() {
                self.shutdown();
                return Err(error);
            }
            self.shared.emit(CaptureEvent::Started);
            info!(source = %self.shared.descriptor.id, "screen capture started");
        }
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        self.shutdown();
        Ok(())
    }

    fn descriptor(&self) -> &VideoCaptureSourceDescriptor {
        &self.shared.descriptor
    }

    fn metrics(&self) -> VideoCaptureMetricsSnapshot {
        VideoCaptureMetricsSnapshot {
            frames_delivered: self.shared.frames.delivered(),
            frames_dropped: self.shared.frames.dropped(),
            signal_losses: self.shared.signal_losses.load(Ordering::Relaxed),
        }
    }
}

impl Drop for MacOsCaptureSession {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use crossbeam_channel::{bounded, Receiver};
    use openrecord_application::ports::capture::{CaptureSourceId, VideoSourceKind};

    use super::*;

    fn shared_with(region: Option<RegionTracker>) -> (Shared, Receiver<CaptureEvent>) {
        let (frames, _) = bounded(1);
        let (events, received) = bounded(16);
        let shared = Shared {
            descriptor: VideoCaptureSourceDescriptor {
                id: CaptureSourceId::new("macos.display:KEY"),
                kind: VideoSourceKind::Display,
                display_name: "test".into(),
                native_resolution: Some((64, 48)),
                max_frame_rate: None,
                supports_hdr: false,
                has_audio: false,
            },
            lifecycle: Lifecycle::default(),
            frames: DropNewestProducer::new(frames),
            events,
            host_offset_nanos: 0,
            source_closed_reported: AtomicBool::new(false),
            interrupted: AtomicBool::new(false),
            region: region.map(Mutex::new),
            signal_losses: AtomicU64::new(0),
        };
        (shared, received)
    }

    fn info(content: Option<(f64, f64, f64, f64)>, scale: Option<f64>) -> FrameInfo {
        FrameInfo {
            status: Some(SCFrameStatus::Complete),
            content: content.map(|(x, y, width, height)| {
                CGRect::new(CGPoint::new(x, y), CGSize::new(width, height))
            }),
            scale,
        }
    }

    #[test]
    fn a_display_turned_off_interrupts_and_the_users_stop_ends() {
        let (shared, events) = shared_with(None);
        shared.stream_ended(SCStreamErrorCode::NoCaptureSource.0);
        shared.stream_ended(SCStreamErrorCode::NoCaptureSource.0);
        assert!(shared.is_interrupted());
        // The display still sleeps: nothing more is said.
        shared.resume(|| Err(CaptureError::SourceClosed));
        assert!(shared.is_interrupted());
        // A stream ended as it started did not take over.
        shared.resume(|| {
            shared.stream_ended(SCStreamErrorCode::NoCaptureSource.0);
            Ok(())
        });
        assert!(shared.is_interrupted());
        shared.resume(|| Ok(()));
        assert!(!shared.is_interrupted());
        shared.stream_ended(SCStreamErrorCode::UserStopped.0);
        assert!(!shared.is_interrupted());
        assert_eq!(
            events.try_iter().collect::<Vec<_>>(),
            [
                CaptureEvent::SignalLost,
                CaptureEvent::SignalLost,
                CaptureEvent::SignalRestored,
                CaptureEvent::SourceClosed
            ]
        );
    }

    #[test]
    fn only_the_part_of_a_picture_that_shows_the_window_is_kept() {
        // A window that shrank to 200 x 100 points on a Retina display.
        let shrunk = info(Some((0.0, 0.0, 200.0, 100.0)), Some(2.0));
        assert_eq!(
            shrunk.content_in((800, 600)),
            CaptureRegion::new(0, 0, 400, 200)
        );
        // Rounded past the edge.
        let over = info(Some((0.0, 0.0, 400.4, 300.4)), Some(2.0));
        assert_eq!(over.content_in((800, 600)), CaptureRegion::whole(800, 600));
        // Nothing said, or nothing inside.
        for all in [
            info(None, Some(2.0)),
            info(Some((900.0, 0.0, 10.0, 10.0)), Some(1.0)),
            info(Some((0.0, 0.0, 0.0, 0.0)), None),
        ] {
            assert_eq!(all.content_in((800, 600)), CaptureRegion::whole(800, 600));
        }
    }

    #[test]
    fn a_region_leaving_the_source_is_said_and_said_again_when_it_is_back() {
        let region = CaptureRegion::new(16, 8, 32, 24);
        let (shared, events) = shared_with(Some(RegionTracker::new(region, (64, 48)).unwrap()));
        assert_eq!(shared.region_of((64, 48)), Some(region));
        assert_eq!(shared.region_of((10, 10)), None);
        assert_eq!(shared.region_of((64, 48)), Some(region));
        assert_eq!(
            events.try_iter().collect::<Vec<_>>(),
            vec![CaptureEvent::SignalLost, CaptureEvent::SignalRestored]
        );
        assert_eq!(shared.signal_losses.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn a_closed_source_is_reported_once_whoever_notices_first() {
        let (shared, events) = shared_with(None);
        shared.report_source_closed();
        shared.report_source_closed();
        assert_eq!(
            events.try_iter().collect::<Vec<_>>(),
            vec![CaptureEvent::SourceClosed]
        );
    }

    /// Objective-C checks a class against its protocols when it is first
    /// used.
    #[test]
    fn the_output_answers_to_both_protocols() {
        let (shared, _) = shared_with(None);
        let output = Output::new(Arc::new(shared));
        assert!(output.respondsToSelector(sel!(stream:didOutputSampleBuffer:ofType:)));
        assert!(output.respondsToSelector(sel!(stream:didStopWithError:)));
    }
}

//! Capturing cameras and capture cards through an `AVCaptureSession`
//! (ADR-0385).
//!
//! [`AvFoundationVideoCapture::open`] finds the device, sets the format and
//! the frame rate of the chosen mode, and asks for BGRA pictures of that
//! size: AVFoundation decodes Motion JPEG and converts the rest. Each
//! picture is copied on the session's queue and handed to the thread that
//! reads the stream; one that comes while two wait is dropped.
//!
//! The camera permission is asked for here, when a source opens a device,
//! and nowhere before (`permissions`).

use std::time::Duration;

use crossbeam_channel::{bounded, Receiver, RecvTimeoutError, Sender};
use dispatch2::DispatchQueue;
use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{define_class, msg_send, AnyThread, DefinedClass};
use objc2_av_foundation::{
    AVCaptureConnection, AVCaptureDevice, AVCaptureDeviceInput, AVCaptureInput, AVCaptureOutput,
    AVCaptureSession, AVCaptureVideoDataOutput, AVCaptureVideoDataOutputSampleBufferDelegate,
};
use objc2_core_media::CMSampleBuffer;
use objc2_core_video::{
    kCVPixelBufferHeightKey, kCVPixelBufferPixelFormatTypeKey, kCVPixelBufferWidthKey,
    kCVPixelFormatType_32BGRA,
};
use objc2_foundation::{NSDictionary, NSNumber, NSString};
use openrecord_application::ports::capture::CaptureRegion;
use openrecord_application::ports::video_devices::capture::{
    VideoDeviceCapture, VideoDeviceStream,
};
use openrecord_application::ports::video_devices::{
    VideoDeviceError, VideoDeviceId, VideoDeviceMode,
};
use openrecord_media_core::{Timestamp, VideoFrame};
use tracing::warn;

use super::video_devices::{device_error, find, offered, BACKEND};
use super::{permissions, pixels};

/// How long a read waits for a picture before it says there is none.
const READ_WAIT: Duration = Duration::from_millis(250);

/// How long closing a stream waits for the device to stop.
const CLOSE_WAIT: Duration = Duration::from_secs(1);

/// Pictures that may wait to be read.
const WAITING: usize = 2;

/// Opens cameras and capture cards with AVFoundation.
#[derive(Debug, Default, Clone, Copy)]
pub struct AvFoundationVideoCapture;

impl AvFoundationVideoCapture {
    /// A capture backend. Nothing is started, and nothing asked of the
    /// user, until a device is opened.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl VideoDeviceCapture for AvFoundationVideoCapture {
    fn backend_id(&self) -> &'static str {
        BACKEND
    }

    fn open(
        &self,
        id: &VideoDeviceId,
        mode: VideoDeviceMode,
    ) -> Result<Box<dyn VideoDeviceStream>, VideoDeviceError> {
        autoreleasepool(|_| {
            let device = find(id)?;
            if !permissions::ask_for_camera() {
                return Err(VideoDeviceError::AccessDenied);
            }
            let stream = AvDeviceStream::open(device, mode)?;
            Ok(Box::new(stream) as Box<dyn VideoDeviceStream>)
        })
    }
}

define_class!(
    // SAFETY: NSObject asks nothing of its subclasses, and `Handover` has
    // no `Drop`.
    #[unsafe(super(NSObject))]
    #[name = "OpenRecordCameraOutput"]
    #[ivars = Sender<VideoFrame>]
    struct Handover;

    // SAFETY: nothing more is asked of an object.
    unsafe impl NSObjectProtocol for Handover {}

    // SAFETY: the method has the signature of the protocol.
    unsafe impl AVCaptureVideoDataOutputSampleBufferDelegate for Handover {
        #[unsafe(method(captureOutput:didOutputSampleBuffer:fromConnection:))]
        fn on_sample(&self, _: &AVCaptureOutput, sample: &CMSampleBuffer, _: &AVCaptureConnection) {
            if !self.ivars().is_full() {
                if let Some(frame) = frame_of(sample) {
                    let _ = self.ivars().try_send(frame);
                }
            }
        }
    }
);

impl Handover {
    fn new(frames: Sender<VideoFrame>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(frames);
        // SAFETY: the initialiser of NSObject.
        unsafe { msg_send![super(this), init] }
    }
}

/// The picture of `sample`, stamped with the device's time.
fn frame_of(sample: &CMSampleBuffer) -> Option<VideoFrame> {
    // SAFETY: a live sample for the length of this call.
    let (buffer, time) = unsafe { (sample.image_buffer()?, sample.presentation_time_stamp()) };
    let (width, height) = pixels::size_of(&buffer);
    let pts = Timestamp::from_nanos(pixels::nanos(time).unwrap_or(0));
    pixels::copy(&buffer, CaptureRegion::whole(width, height), pts)
}

/// A capture session that hands the pictures of one input over.
struct Session {
    running: Retained<AVCaptureSession>,
    output: Retained<AVCaptureVideoDataOutput>,
    // Kept: the output does not.
    _handover: Retained<Handover>,
}

// SAFETY: a capture session and its output take calls from any thread, one
// at a time, which owning them ensures.
unsafe impl Send for Session {}

impl Session {
    /// A session, not started, that gives the pictures of `input` in the
    /// size of `mode`.
    fn of(
        input: &AVCaptureInput,
        mode: VideoDeviceMode,
        frames: Sender<VideoFrame>,
    ) -> Result<Self, VideoDeviceError> {
        let handover = Handover::new(frames);
        let queue = DispatchQueue::new("fr.buudevoff.openrecord.camera", None);
        // SAFETY: objects of this call's own, used on this thread; each is
        // added only once the session says it can be, and the output gets a
        // serial queue.
        unsafe {
            let session = AVCaptureSession::new();
            let output = AVCaptureVideoDataOutput::new();
            if !session.canAddInput(input) || !session.canAddOutput(&output) {
                return Err(failed("the device cannot be read"));
            }
            session.beginConfiguration();
            session.addInput(input);
            session.addOutput(&output);
            output.setVideoSettings(Some(&settings(mode)));
            output.setSampleBufferDelegate_queue(
                Some(ProtocolObject::from_ref(&*handover)),
                Some(&queue),
            );
            session.commitConfiguration();
            Ok(Self {
                running: session,
                output,
                _handover: handover,
            })
        }
    }

    /// Start, and wait until the session runs or gave up.
    fn start(&self) -> Result<(), VideoDeviceError> {
        // SAFETY: a session with its input and output.
        let runs = unsafe {
            self.running.startRunning();
            self.running.isRunning()
        };
        if runs {
            Ok(())
        } else {
            Err(failed("the device did not start"))
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: no picture is handed over past the first call, and the
        // session lets the device go before the second returns.
        unsafe {
            self.output.setSampleBufferDelegate_queue(None, None);
            self.running.stopRunning();
        }
    }
}

/// The running session of one device.
struct Running {
    session: Session,
    device: Retained<AVCaptureDevice>,
}

// SAFETY: a device takes calls from any thread, one at a time, which owning
// it ensures.
unsafe impl Send for Running {}

impl Running {
    /// Open `device` and start it in `mode`. The device stays locked until
    /// the session runs, or macOS would choose the format itself.
    fn start(
        device: Retained<AVCaptureDevice>,
        mode: VideoDeviceMode,
        frames: Sender<VideoFrame>,
    ) -> Result<Self, VideoDeviceError> {
        let offered = offered(&device)
            .into_iter()
            .find(|offered| offered.mode == mode)
            .ok_or_else(|| failed("the device no longer offers the mode"))?;
        // SAFETY: a live device.
        let input = unsafe { AVCaptureDeviceInput::deviceInputWithDevice_error(&device) }
            .map_err(|error| device_error("opening the device", error.code()))?;
        let session = Session::of(&input, mode, frames)?;
        // SAFETY: a format of this very device and a frame time inside one
        // of its ranges, set while the device is locked, which it is until
        // the last call.
        let started = unsafe {
            device
                .lockForConfiguration()
                .map_err(|error| device_error("setting the mode", error.code()))?;
            device.setActiveFormat(&offered.format);
            device.setActiveVideoMinFrameDuration(offered.frame);
            device.setActiveVideoMaxFrameDuration(offered.frame);
            let started = session.start();
            device.unlockForConfiguration();
            started
        };
        started.map(|()| Self { session, device })
    }
}

/// Pictures in BGRA, of the size of `mode`. AVFoundation keeps the shape of
/// what it is given: were a device to send another than its mode says, the
/// picture would be smaller on one side.
fn settings(mode: VideoDeviceMode) -> Retained<NSDictionary<NSString, AnyObject>> {
    // SAFETY: constant strings of Core Video.
    let (format, width, height) = unsafe {
        (
            kCVPixelBufferPixelFormatTypeKey,
            kCVPixelBufferWidthKey,
            kCVPixelBufferHeightKey,
        )
    };
    let keys: [&NSString; 3] = [format.as_ref(), width.as_ref(), height.as_ref()];
    let values = [kCVPixelFormatType_32BGRA, mode.width, mode.height].map(NSNumber::new_u32);
    let values: [&AnyObject; 3] = [values[0].as_ref(), values[1].as_ref(), values[2].as_ref()];
    NSDictionary::from_slices(&keys, &values)
}

fn failed(message: &str) -> VideoDeviceError {
    VideoDeviceError::Backend {
        backend: BACKEND,
        message: message.to_owned(),
    }
}

/// A running stream of one device.
struct AvDeviceStream {
    /// Present until the stream is dropped.
    running: Option<Running>,
    frames: Receiver<VideoFrame>,
}

impl AvDeviceStream {
    fn open(
        device: Retained<AVCaptureDevice>,
        mode: VideoDeviceMode,
    ) -> Result<Self, VideoDeviceError> {
        let (sender, frames) = bounded(WAITING);
        Ok(Self {
            running: Some(Running::start(device, mode, sender)?),
            frames,
        })
    }
}

impl VideoDeviceStream for AvDeviceStream {
    fn next_frame(&mut self) -> Result<Option<VideoFrame>, VideoDeviceError> {
        if let Ok(frame) = self.frames.recv_timeout(READ_WAIT) {
            return Ok(Some(frame));
        }
        let Some(running) = &self.running else {
            return Ok(None);
        };
        // SAFETY: reads of a live device and session.
        let (connected, runs) = unsafe {
            (
                running.device.isConnected(),
                running.session.running.isRunning(),
            )
        };
        if !connected {
            Err(VideoDeviceError::NotFound)
        } else if !runs {
            Err(failed("the device's stream stopped"))
        } else {
            Ok(None)
        }
    }
}

impl Drop for AvDeviceStream {
    fn drop(&mut self) {
        // Stopping waits for the device: not on this thread, which other
        // sources and the exit wait for.
        let running = self.running.take();
        let (done, ended) = bounded::<()>(0);
        let closing = std::thread::Builder::new()
            .name("openrecord-video-device-close".to_owned())
            .spawn(move || {
                drop(running);
                drop(done);
            });
        if closing.is_ok() && ended.recv_timeout(CLOSE_WAIT) == Err(RecvTimeoutError::Timeout) {
            warn!("a video device is slow to close");
        }
    }
}

#[cfg(test)]
mod tests {
    use objc2::sel;
    use objc2_av_foundation::AVCaptureScreenInput;
    use openrecord_application::ports::video_devices::DevicePixelFormat;
    use openrecord_media_core::FrameRate;

    use super::*;

    const MODE: VideoDeviceMode = VideoDeviceMode {
        width: 1280,
        height: 720,
        frame_rate: FrameRate::FPS_30,
        format: DevicePixelFormat::Nv12,
    };

    #[test]
    fn a_device_that_is_not_there_is_not_asked_for() {
        let opened = AvFoundationVideoCapture::new().open(&VideoDeviceId::new("nothing"), MODE);
        assert_eq!(opened.err(), Some(VideoDeviceError::NotFound));
    }

    /// Objective-C checks a class against its protocol when it is first
    /// used.
    #[test]
    fn the_output_answers_to_its_protocol() {
        let (frames, _waiting) = bounded(1);
        let handover = Handover::new(frames);
        assert!(
            handover.respondsToSelector(sel!(captureOutput:didOutputSampleBuffer:fromConnection:))
        );
        assert_eq!(settings(MODE).len(), 3);
    }

    /// The screen in place of a camera, which the machines this runs on do
    /// not have: the same session, output and conversion.
    #[test]
    #[ignore = "records the screen; run with --ignored"]
    fn a_session_gives_pictures_of_the_size_asked_for_live() {
        use std::time::Instant;

        // SAFETY: the main display's number, and an input of this test's
        // own.
        #[allow(deprecated)]
        let screen = unsafe {
            AVCaptureScreenInput::initWithDisplayID(
                AVCaptureScreenInput::alloc(),
                objc2_core_graphics::CGMainDisplayID(),
            )
        }
        .expect("the main display");
        let (sender, frames) = bounded(WAITING);
        // Half the screen, in its own shape.
        let (width, height) = super::super::displays::enumerate()[0].pixels;
        let mode = VideoDeviceMode {
            width: width / 2,
            height: height / 2,
            ..MODE
        };
        let session = Session::of(&screen, mode, sender).expect("a session");
        let started = Instant::now();
        session.start().expect("starting");
        let frame = frames
            .recv_timeout(Duration::from_secs(20))
            .expect("a picture");
        println!("first picture after {:?}", started.elapsed());
        let VideoFrame::Cpu {
            width,
            height,
            stride,
            data,
            pts,
            ..
        } = frame
        else {
            panic!("a picture on the CPU");
        };
        assert_eq!((width, height), (mode.width, mode.height));
        assert_eq!(stride, width * 4);
        assert_eq!(data.len(), (stride * height) as usize);
        assert!(data.iter().any(|byte| *byte != data[0]), "a flat picture");
        let late = pixels::host_nanos().unwrap() - pts.ticks;
        assert!((0..20_000_000_000).contains(&late), "{late} ns late");
        let stopping = Instant::now();
        drop(session);
        println!("closed in {:?}", stopping.elapsed());
        while frames.try_recv().is_ok() {}
        assert!(frames.recv_timeout(READ_WAIT).is_err(), "still running");
    }
}

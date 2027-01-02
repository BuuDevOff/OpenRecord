//! Windows: Windows.Graphics.Capture, else DXGI Desktop Duplication.

use std::sync::{Arc, OnceLock};

use openrecord_application::ports::capture::{RegionCapturePort, VideoCapturePort};
use openrecord_capture::windows::duplication::DxgiDuplicationPort;
use openrecord_capture::windows::WindowsCapturePort;
use openrecord_media_core::MediaClock;
use tracing::info;

use crate::recording::graphics::{AdapterPreference, Device};

/// The port the previews open their displays and windows through, and the
/// card whose shared device its sessions are on.
struct OfThePreviews {
    port: Arc<dyn VideoCapturePort>,
    card: AdapterPreference,
}

impl OfThePreviews {
    /// The port, when `device` is the one its sessions are on.
    fn on(&self, device: &Arc<Device>) -> Option<Arc<dyn VideoCapturePort>> {
        Device::shared_now(self.card)
            .is_some_and(|shared| shared.id() == device.id())
            .then(|| Arc::clone(&self.port))
    }
}

static OF_THE_PREVIEWS: OnceLock<OfThePreviews> = OnceLock::new();

/// Have what is recorded or streamed on the shared device of `card` open
/// its displays and windows through `port`, the one the previews open
/// theirs through: a display shown and recorded is captured once
/// (ADR-0475). Said once, when the previews are wired.
pub(crate) fn share_with_previews(port: Arc<dyn VideoCapturePort>, card: AdapterPreference) {
    // A second wiring, which only tests make, keeps the first.
    let _ = OF_THE_PREVIEWS.set(OfThePreviews { port, card });
}

/// The previews' port, when `device` is the one their captures are on.
fn of_the_previews(device: &Arc<Device>) -> Option<Arc<dyn VideoCapturePort>> {
    OF_THE_PREVIEWS.get()?.on(device)
}

/// What captures the displays (ADR-0140).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::recording) enum DisplayBackend {
    /// Windows.Graphics.Capture: displays and windows, the frames kept on
    /// the GPU when the pipeline runs on one.
    Wgc,
    /// DXGI Desktop Duplication, where this Windows build lacks WGC:
    /// displays only, the pointer drawn in, the frames copied to the CPU
    /// and uploaded by the compositor on a GPU pipeline. Its displays
    /// carry WGC's ids, so a scene's display source opens on either.
    Duplication,
}

impl DisplayBackend {
    /// The backend of a test, which captures nothing.
    #[cfg(test)]
    pub(in crate::recording) const IN_TESTS: Self = Self::Duplication;

    /// The backend of this system.
    pub(in crate::recording) fn of_system() -> Self {
        let backend = Self::choose(WindowsCapturePort::is_supported());
        if backend == Self::Duplication {
            info!("Windows.Graphics.Capture is not supported: displays are captured through DXGI Desktop Duplication");
        }
        backend
    }

    /// WGC when `wgc_supported`, duplication otherwise.
    pub(in crate::recording) fn choose(wgc_supported: bool) -> Self {
        if wgc_supported {
            Self::Wgc
        } else {
            Self::Duplication
        }
    }

    /// The name logs give it.
    pub(in crate::recording) fn name(self) -> &'static str {
        match self {
            Self::Wgc => WindowsCapturePort::BACKEND,
            Self::Duplication => DxgiDuplicationPort::BACKEND,
        }
    }

    /// A port of this backend stamping frames on `clock`, delivering them
    /// on `device` when WGC can and one is given: the previews' own port
    /// when their captures are on that device ([`share_with_previews`]).
    pub(in crate::recording) fn port(
        self,
        clock: &Arc<dyn MediaClock>,
        device: Option<&Arc<Device>>,
    ) -> Box<dyn VideoCapturePort> {
        match (self, device) {
            (Self::Wgc, Some(device)) => match of_the_previews(device) {
                Some(port) => Box::new(port),
                None => Box::new(WindowsCapturePort::with_gpu(
                    Arc::clone(clock),
                    Arc::clone(device),
                )),
            },
            (Self::Wgc, None) => Box::new(WindowsCapturePort::new(Arc::clone(clock))),
            (Self::Duplication, _) => Box::new(DxgiDuplicationPort::new(Arc::clone(clock))),
        }
    }

    /// The region capture of this backend (ADR-0107, ADR-0196), made as
    /// [`port`](Self::port) makes its capture: it lists the same
    /// displays, and crops each to the region a display source keeps.
    pub(in crate::recording) fn region_port(
        self,
        clock: &Arc<dyn MediaClock>,
        device: Option<&Arc<Device>>,
    ) -> Arc<dyn RegionCapturePort> {
        match (self, device) {
            (Self::Wgc, Some(device)) => Arc::new(WindowsCapturePort::with_gpu(
                Arc::clone(clock),
                Arc::clone(device),
            )),
            (Self::Wgc, None) => Arc::new(WindowsCapturePort::new(Arc::clone(clock))),
            (Self::Duplication, _) => Arc::new(DxgiDuplicationPort::new(Arc::clone(clock))),
        }
    }
}

#[cfg(test)]
mod tests {
    use openrecord_media_core::SystemMediaClock;

    use super::*;

    #[test]
    fn only_what_is_recorded_on_the_previews_device_opens_through_their_port() {
        let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
        // Listed, never opened.
        let port: Arc<dyn VideoCapturePort> = Arc::new(WindowsCapturePort::new(clock));
        let previews = OfThePreviews {
            port: Arc::clone(&port),
            card: AdapterPreference::Warp,
        };
        let own = Device::create(AdapterPreference::Warp).expect("WARP ships with Windows");
        assert!(
            previews.on(&own).is_none(),
            "a device of its own cannot read the previews' textures"
        );
        let shared = Device::shared(AdapterPreference::Warp).expect("WARP ships with Windows");
        let through = previews.on(&shared).expect("the previews' device");
        assert!(Arc::ptr_eq(&through, &port));
    }

    /// The textures of the size of a display alive on `device`: the buffers
    /// WGC lends, and the copies made of the frames it could not lend.
    fn of_captures(device: &Arc<Device>) -> (usize, usize) {
        let alive = openrecord_gpu::d3d11::live_textures();
        let on = |owner: &str| {
            alive
                .iter()
                .filter(|texture| texture.device == device.id() && texture.owner.contains(owner))
                .count()
        };
        (on("lent by its owner"), on("gpu_delivery.rs"))
    }

    #[test]
    #[ignore = "captures the primary display for about 8 s on this computer's card, with no window; run by hand"]
    fn a_display_shown_and_recorded_keeps_the_buffers_of_one_capture() {
        use openrecord_application::ports::capture::{
            VideoCaptureConfig, VideoCaptureOpenResult, VideoSourceKind,
        };
        use openrecord_application::services::studio::shared_capture::SharedCapturePort;
        use openrecord_media_core::FrameRate;
        use std::collections::VecDeque;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::time::Duration;

        let card = AdapterPreference::Default;
        let Ok(device) = Device::shared(card) else {
            println!("SKIPPED: no graphics card");
            return;
        };
        if !WindowsCapturePort::is_supported() {
            println!("SKIPPED: no Windows.Graphics.Capture");
            return;
        }
        let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
        let wgc = || -> Arc<dyn VideoCapturePort> {
            Arc::new(WindowsCapturePort::with_gpu(
                Arc::clone(&clock),
                Arc::clone(&device),
            ))
        };
        let previews = OfThePreviews {
            port: Arc::new(SharedCapturePort::new(wgc())),
            card,
        };
        let display = futures::executor::block_on(previews.port.enumerate())
            .expect("listed")
            .into_iter()
            .find(|source| source.kind == VideoSourceKind::Display)
            .expect("a display");
        // What a scene's input asks for, shown or recorded at 60 a second.
        let config = VideoCaptureConfig {
            frame_rate: FrameRate::FPS_60,
            capture_cursor: true,
            frame_queue_capacity: 2,
            event_queue_capacity: 8,
        };
        let done = Arc::new(AtomicBool::new(false));
        // A reader that keeps three frames, as an input does (ADR-0359),
        // and takes them off its queue every `tick`.
        let read = |port: &Arc<dyn VideoCapturePort>, tick: Duration| {
            let mut opened: VideoCaptureOpenResult =
                futures::executor::block_on(port.open(&display, config.clone()))
                    .expect("the display opens");
            opened.session.start().expect("the capture starts");
            let done = Arc::clone(&done);
            std::thread::spawn(move || {
                let mut held = VecDeque::new();
                while !done.load(Ordering::Relaxed) {
                    while let Ok(frame) = opened.frames.try_recv() {
                        held.push_back(frame);
                        if held.len() > 3 {
                            held.pop_front();
                        }
                    }
                    std::thread::sleep(tick);
                }
                drop(held);
                drop(opened);
            })
        };
        let settle = || std::thread::sleep(Duration::from_secs(2));
        let sixtieth = Duration::from_micros(16_667);

        // The preview alone.
        let shown = read(&previews.port, sixtieth);
        settle();
        let one = of_captures(&device);
        assert!(one.0 > 0, "a capture lends its buffers");

        // Recorded through the previews' port, read at another pace.
        let theirs = previews.on(&device).expect("the previews' device");
        let recorded = read(&theirs, sixtieth * 2);
        settle();
        let shared = of_captures(&device);

        // Recorded through a port of its own as well, as before.
        let apart = read(&wgc(), sixtieth * 2);
        settle();
        let twice = of_captures(&device);
        println!(
            "(buffers, copies) of one capture: {one:?}; shown and recorded: {shared:?}; \
             with a capture of its own beside: {twice:?}"
        );
        done.store(true, Ordering::Relaxed);
        for reader in [shown, recorded, apart] {
            reader.join().expect("a reader ends");
        }
        // A session that lends has four buffers (ADR-0439), each listed
        // once it was lent.
        assert!(shared.0 <= 4, "{shared:?}");
        assert!(twice.0 > 4, "{twice:?}");
        assert!(
            shared.0 + shared.1 < twice.0 + twice.1,
            "{shared:?} {twice:?}"
        );
    }
}

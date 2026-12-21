//! The program preview (ADR-0028): the active scene drawn at the size of
//! the preview well, on a thread of its own.
//!
//! The thread runs only between [`ProgramPreview::start`] and
//! [`ProgramPreview::stop`], which the preview stage calls as it is shown
//! and hidden. It wakes at the frame rate to take the newest frame of
//! every input, and at once when the scenes change, so an edit is drawn
//! as soon as the frame being drawn is done. It draws one frame at a time;
//! edits made meanwhile are drawn together in the next. It draws again
//! only when the scenes, the size or an input changed, so a still scene
//! costs nothing after its first frame, and wakes the subscribers of
//! [`ProgramPreview::subscribe`] with each frame. Captures are opened for
//! the sources the active scene shows, and closed as soon as it stops
//! showing them.

mod inputs;
mod layers;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, Wake, Waker};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use futures::channel::mpsc;
use futures::{Stream, StreamExt};
use openrecord_domain::canvas::Size;
use openrecord_domain::ids::SourceId;
use openrecord_domain::source::CaptureTarget;
use openrecord_media_core::FrameRate;
use tracing::warn;

use self::inputs::{InputPorts, Inputs};
use self::layers::preview_scene;
use crate::ports::capture::{VideoCapturePort, VideoSourceKind};
use crate::ports::program::{
    CaptureTargets, DrawnFrame, FrameSubscription, NotDrawn, PreviewFrame, PreviewRenderer,
    PreviewStatus, ProgramPreview, StillImageLoader,
};
use crate::services::scene::SceneService;

/// How the preview draws.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PreviewConfig {
    /// Size of the program canvas the scenes are laid out on.
    pub canvas: Size,
    /// Largest preview drawn; larger requests are scaled down to fit.
    pub max_size: Size,
    /// Frame rate of the preview and of the captures it opens.
    pub frame_rate: FrameRate,
    /// R'G'B' under every layer.
    pub background: [u8; 3],
}

impl PreviewConfig {
    /// A 1920 × 1080 canvas, previewed at up to 1920 × 1080 and 30 frames
    /// per second, over black.
    pub const DEFAULT: Self = Self {
        canvas: Size::new(1920, 1080),
        max_size: Size::new(1920, 1080),
        frame_rate: FrameRate::FPS_30,
        background: [0, 0, 0],
    };
}

/// What the preview is built from.
pub struct PreviewPorts {
    /// Display capture, if this build has it.
    pub capture: Option<Arc<dyn VideoCapturePort>>,
    /// Why there is no display capture, in one sentence for the user.
    pub capture_unavailable: String,
    /// Still images.
    pub images: Arc<dyn StillImageLoader>,
    /// Draws the layers.
    pub renderer: Arc<dyn PreviewRenderer>,
}

impl std::fmt::Debug for PreviewPorts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreviewPorts")
            .field("capture", &self.capture.is_some())
            .finish_non_exhaustive()
    }
}

/// What the stage reads, under a short lock.
struct Shared {
    status: PreviewStatus,
    /// The newest frame and what it was drawn from.
    drawn: Option<DrawnFrame>,
    size: Size,
    sequence: u64,
    /// Woken with every frame published.
    subscribers: Vec<mpsc::Sender<()>>,
}

struct Worker {
    stop: Sender<()>,
    thread: JoinHandle<()>,
}

struct Inner {
    scenes: Arc<SceneService>,
    capture: Option<Arc<dyn VideoCapturePort>>,
    capture_unavailable: String,
    images: Arc<dyn StillImageLoader>,
    renderer: Arc<dyn PreviewRenderer>,
    config: PreviewConfig,
    shared: Mutex<Shared>,
}

/// The program preview.
pub struct ProgramPreviewService {
    inner: Arc<Inner>,
    worker: Mutex<Option<Worker>>,
}

impl std::fmt::Debug for ProgramPreviewService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProgramPreviewService")
            .field("config", &self.inner.config)
            .finish_non_exhaustive()
    }
}

impl ProgramPreviewService {
    /// A stopped preview of the active scene of `scenes`.
    #[must_use]
    pub fn new(scenes: Arc<SceneService>, ports: PreviewPorts, config: PreviewConfig) -> Self {
        Self {
            inner: Arc::new(Inner {
                scenes,
                capture: ports.capture,
                capture_unavailable: ports.capture_unavailable,
                images: ports.images,
                renderer: ports.renderer,
                config,
                shared: Mutex::new(Shared {
                    status: PreviewStatus::Stopped,
                    drawn: None,
                    size: Size::new(0, 0),
                    sequence: 0,
                    subscribers: Vec::new(),
                }),
            }),
            worker: Mutex::new(None),
        }
    }

    fn worker(&self) -> MutexGuard<'_, Option<Worker>> {
        self.worker.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for ProgramPreviewService {
    fn drop(&mut self) {
        self.stop();
    }
}

impl ProgramPreview for ProgramPreviewService {
    fn status(&self) -> PreviewStatus {
        self.inner.shared().status.clone()
    }

    fn start(&self, width: u32, height: u32) {
        let size = fit(Size::new(width, height), self.inner.config.max_size);
        self.inner.shared().size = size;
        let mut worker = self.worker();
        if worker
            .as_ref()
            .is_some_and(|running| !running.thread.is_finished())
        {
            return;
        }
        let (stop, stopped) = crossbeam_channel::bounded(1);
        let inner = Arc::clone(&self.inner);
        let spawned = std::thread::Builder::new()
            .name("openrecord-preview".into())
            .spawn(move || inner.run(&stopped));
        match spawned {
            Ok(thread) => {
                self.inner.shared().status = PreviewStatus::Running {
                    not_drawn: Vec::new(),
                    problem: None,
                };
                *worker = Some(Worker { stop, thread });
            }
            Err(error) => {
                warn!(%error, "could not start the preview thread");
                self.inner.shared().status = PreviewStatus::Unavailable {
                    reason: "The preview could not start.".into(),
                };
            }
        }
    }

    fn stop(&self) {
        // The worker lock is held until the thread is joined and the state
        // reset, so a start that comes meanwhile waits and is not undone.
        let mut worker = self.worker();
        let Some(running) = worker.take() else {
            return;
        };
        let _ = running.stop.send(());
        if running.thread.join().is_err() {
            warn!("the preview thread panicked");
        }
        let mut shared = self.inner.shared();
        shared.status = PreviewStatus::Stopped;
        shared.drawn = None;
        drop(shared);
        drop(worker);
    }

    fn latest(&self) -> Option<Arc<PreviewFrame>> {
        self.inner
            .shared()
            .drawn
            .as_ref()
            .map(|drawn| Arc::clone(&drawn.frame))
    }

    fn source_sizes(&self) -> Arc<HashMap<SourceId, Size>> {
        self.inner
            .shared()
            .drawn
            .as_ref()
            .map_or_default(|drawn| Arc::clone(&drawn.sizes))
    }

    fn drawn(&self) -> Option<DrawnFrame> {
        self.inner.shared().drawn.clone()
    }

    fn subscribe(&self) -> FrameSubscription {
        let (sender, subscription) = FrameSubscription::channel();
        self.inner.shared().subscribers.push(sender);
        subscription
    }
}

impl CaptureTargets for ProgramPreviewService {
    fn displays(&self) -> Result<Vec<CaptureTarget>, String> {
        self.targets(VideoSourceKind::Display, "displays")
    }

    fn windows(&self) -> Result<Vec<CaptureTarget>, String> {
        self.targets(VideoSourceKind::Window, "windows")
    }
}

impl ProgramPreviewService {
    /// The capture sources of `kind`, in the adapter's order. `what` names
    /// them in the log and the message; labels are never logged.
    fn targets(&self, kind: VideoSourceKind, what: &str) -> Result<Vec<CaptureTarget>, String> {
        let Some(capture) = &self.inner.capture else {
            return Err(self.inner.capture_unavailable.clone());
        };
        let sources = futures::executor::block_on(capture.enumerate()).map_err(|error| {
            warn!(%error, what, "listing capture sources failed");
            format!("The {what} could not be listed.")
        })?;
        Ok(sources
            .into_iter()
            .filter(|source| source.kind == kind)
            .map(|source| CaptureTarget {
                key: source.id.as_str().to_owned(),
                label: source.display_name,
            })
            .collect())
    }
}

/// What the last drawn frame was drawn from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Drawn {
    revision: u64,
    size: Size,
    generation: u64,
}

impl Inner {
    fn shared(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The preview thread: draw what changed, then wait for the next tick
    /// of the frame rate or a change of the scenes, until told to stop.
    fn run(&self, stop: &crossbeam_channel::Receiver<()>) {
        let mut inputs = Inputs::new(InputPorts {
            capture: self.capture.clone(),
            capture_unavailable: self.capture_unavailable.clone(),
            images: Arc::clone(&self.images),
            frame_rate: self.config.frame_rate,
        });
        let interval = frame_interval(self.config.frame_rate);
        let (wake, woken) = crossbeam_channel::bounded(1);
        let waker = Waker::from(Arc::new(ChannelWaker(wake)));
        let mut context = Context::from_waker(&waker);
        let mut changes = scene_changes(&self.scenes);
        let mut drawn: Option<Drawn> = None;
        let mut tick = Instant::now();
        loop {
            // Take the changes so far; the next one wakes this thread.
            while let Poll::Ready(Some(())) = changes.poll_next_unpin(&mut context) {}
            inputs.poll();
            let wanted = Drawn {
                revision: self.scenes.revision(),
                size: self.shared().size,
                generation: inputs.generation(),
            };
            if drawn != Some(wanted) {
                self.draw(&mut inputs, wanted.size, wanted.revision);
                drawn = Some(Drawn {
                    generation: inputs.generation(),
                    ..wanted
                });
            }
            let now = Instant::now();
            if tick <= now {
                tick += interval;
                if tick <= now {
                    tick = now + interval;
                }
            }
            crossbeam_channel::select! {
                recv(stop) -> _ => break,
                recv(woken) -> _ => {}
                default(tick.saturating_duration_since(now)) => {}
            }
        }
        inputs.close_all();
    }

    /// Draw the active scene at `size` and publish it. `revision` is the
    /// revision of the scenes read before this call.
    fn draw(&self, inputs: &mut Inputs, size: Size, revision: u64) {
        let collection = self.scenes.snapshot();
        let mut not_drawn = Vec::new();
        let mut problem = None;
        let scale = scale_of(size, self.config.canvas);
        let mut scene = crate::ports::compositor::Scene {
            background: self.config.background,
            layers: Vec::new(),
        };
        let mut frames = Vec::new();
        let mut sizes = HashMap::new();
        let active = self.scenes.active();
        match active {
            None => inputs.reconcile(&collection, &HashSet::new()),
            Some(active) => {
                let list = openrecord_domain::scene::render_list(
                    &collection,
                    active,
                    self.config.canvas,
                    &|source| inputs.size_of(source),
                );
                match list {
                    Err(error) => {
                        warn!(%error, "the active scene could not be laid out");
                        problem = Some("The scene could not be laid out.".to_owned());
                    }
                    Ok(list) => {
                        sizes.extend(
                            list.layers
                                .iter()
                                .map(|layer| (layer.source, layer.source_size)),
                        );
                        let needed: HashSet<SourceId> = list
                            .layers
                            .iter()
                            .map(|layer| layer.source)
                            .chain(list.unsized_sources.iter().copied())
                            .collect();
                        inputs.reconcile(&collection, &needed);
                        let (sources, infos) = inputs.frames();
                        let (built, skipped) =
                            preview_scene(&list, scale, self.config.background, &|source| {
                                infos.get(&source).copied()
                            });
                        scene = built;
                        frames = sources;
                        not_drawn = reasons(inputs, skipped);
                    }
                }
            }
        }
        let bgra = match self
            .renderer
            .render(&scene, &frames, size.width, size.height)
        {
            Ok(bgra) => Some(bgra),
            Err(error) => {
                warn!(%error, "the preview could not be drawn");
                problem = Some("The preview could not be drawn.".to_owned());
                None
            }
        };
        let mut shared = self.shared();
        let published = bgra.is_some();
        if let Some(bgra) = bgra {
            // The same sizes keep the same allocation.
            let sizes = match &shared.drawn {
                Some(drawn) if *drawn.sizes == sizes => Arc::clone(&drawn.sizes),
                _ => Arc::new(sizes),
            };
            shared.sequence += 1;
            shared.drawn = Some(DrawnFrame {
                frame: Arc::new(PreviewFrame {
                    width: size.width,
                    height: size.height,
                    bgra: Arc::from(bgra.into_boxed_slice()),
                    sequence: shared.sequence,
                }),
                collection,
                scene: active,
                sizes,
                revision,
            });
        }
        shared.status = PreviewStatus::Running { not_drawn, problem };
        if published {
            shared
                .subscribers
                .retain_mut(|subscriber| match subscriber.try_send(()) {
                    Ok(()) => true,
                    // Full: a wake is pending already.
                    Err(error) => !error.is_disconnected(),
                });
        }
    }
}

/// Wakes the preview thread through a channel with one slot: wakes that
/// come while one is pending merge into it.
struct ChannelWaker(Sender<()>);

impl Wake for ChannelWaker {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        let _ = self.0.try_send(());
    }
}

/// The changes of `scenes`, one item each wake, until the service is
/// gone; polled after that, it stays ended.
fn scene_changes(scenes: &SceneService) -> Pin<Box<dyn Stream<Item = ()>>> {
    Box::pin(
        futures::stream::unfold(scenes.subscribe(), |mut subscription| async move {
            subscription.changed().await.map(|_| ((), subscription))
        })
        .fuse(),
    )
}

/// The sources that are not drawn: those whose input reports a problem,
/// then the layers that could not be drawn for another reason than a
/// missing first frame. One entry per source, in source order.
fn reasons(inputs: &Inputs, skipped: Vec<(SourceId, layers::Skipped)>) -> Vec<NotDrawn> {
    let mut by_source: HashMap<SourceId, String> = inputs
        .problems()
        .map(|(source, reason)| (source, reason.to_owned()))
        .collect();
    for (source, why) in skipped {
        if why != layers::Skipped::NoFrame {
            by_source
                .entry(source)
                .or_insert_with(|| why.reason().to_owned());
        }
    }
    let mut not_drawn: Vec<NotDrawn> = by_source
        .into_iter()
        .map(|(source, reason)| NotDrawn { source, reason })
        .collect();
    not_drawn.sort_by_key(|entry| entry.source);
    not_drawn
}

/// `size` scaled down, keeping its aspect ratio, to fit `max`; at least
/// 2 × 2.
fn fit(size: Size, max: Size) -> Size {
    let width = size.width.max(2);
    let height = size.height.max(2);
    if width <= max.width && height <= max.height {
        return Size::new(width, height);
    }
    let scale =
        (f64::from(max.width) / f64::from(width)).min(f64::from(max.height) / f64::from(height));
    Size::new(scaled(width, scale), scaled(height, scale))
}

/// `value · scale`, floored, at least 2.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn scaled(value: u32, scale: f64) -> u32 {
    ((f64::from(value) * scale).floor() as u32).max(2)
}

/// How much smaller than the canvas the preview is drawn: the largest
/// scale at which the canvas fits in `size`.
fn scale_of(size: Size, canvas: Size) -> f64 {
    let x = f64::from(size.width) / f64::from(canvas.width.max(1));
    let y = f64::from(size.height) / f64::from(canvas.height.max(1));
    x.min(y)
}

/// Time between two frames at `rate`; 30 fps for an invalid rate.
fn frame_interval(rate: FrameRate) -> Duration {
    if rate.is_valid() {
        Duration::from_secs_f64(f64::from(rate.den) / f64::from(rate.num))
    } else {
        Duration::from_secs(1) / 30
    }
}

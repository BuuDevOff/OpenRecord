//! The figures of the statistics (ADR-0368, ADR-0369), read from what the
//! Stats panel reads: the pipelines, the media figures, a resource monitor
//! that lives as long as a session, and the graphics cards; and from the
//! services, what the scenes hold and what else is on.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::clips::{ClipState, ClipStatus};
use openrecord_application::ports::destinations::DestinationRepository;
use openrecord_application::ports::instant_delay::InstantDelayControl;
use openrecord_application::ports::performance_reports::{
    Features, Figure, Machine, SceneCounts, StreamedTo,
};
use openrecord_application::ports::preferences::{AppearanceTheme, ClipLength, PreferencesStore};
use openrecord_application::ports::resources::{MediaMeters, ResourceMonitor};
use openrecord_application::ports::streaming::{LinkStatus, StreamStatusPort};
use openrecord_application::services::encoder_settings::encoder_choice::CardRefusal;
use openrecord_application::services::plugin_catalog::PluginCatalog;
use openrecord_application::services::scene::SceneService;
use openrecord_application::services::studio::StudioService;
use openrecord_domain::ids::SceneId;
use openrecord_domain::platform;
use openrecord_domain::scene::{Scene, SceneCollection};
use openrecord_domain::source::SourceKindTag;
use openrecord_domain::studio::StudioCanvas;
use openrecord_platform::{Computer, SystemResourceMonitor};
use openrecord_telemetry::media::RunningNow;
use openrecord_telemetry::MediaMetrics;
use openrecord_ui::media::ReplaySaver;
use openrecord_ui::UiServices;

use super::{Activity, Destination, Readings, Running, Totals};
use crate::stats::Pipelines;

/// What of the services is read, and nothing more of them.
pub struct Parts {
    meters: Arc<dyn MediaMeters>,
    streams: Arc<dyn StreamStatusPort>,
    destinations: Arc<dyn DestinationRepository>,
    scenes: Arc<SceneService>,
    studio: Option<Arc<StudioService>>,
    delay: Option<Arc<dyn InstantDelayControl>>,
    clips: Option<Arc<dyn ClipStatus>>,
    plugins: Option<Arc<PluginCatalog>>,
    preferences: Arc<dyn PreferencesStore>,
    saved: Arc<AtomicU64>,
    startup: Option<Duration>,
}

impl Parts {
    /// Those of `services`, whose clips are counted from now on. The window
    /// is about to open `startup` after the program began.
    pub fn of(services: &mut UiServices, startup: Option<Duration>) -> Self {
        let saved = Arc::new(AtomicU64::new(0));
        services.media.replay = services.media.replay.take().map(|inner| {
            Arc::new(CountedClips {
                inner,
                saved: Arc::clone(&saved),
            }) as _
        });
        Self {
            meters: Arc::clone(&services.media_meters),
            streams: Arc::clone(&services.stream_status),
            destinations: Arc::clone(&services.destinations),
            scenes: Arc::clone(&services.scenes.service),
            studio: services.studio.service.clone(),
            delay: services.instant_delay.clone(),
            clips: services.media.clips.clone(),
            plugins: services.plugins.clone(),
            preferences: Arc::clone(&services.preferences),
            saved,
            startup,
        }
    }
}

/// Saves clips through `inner` and counts those saved.
struct CountedClips {
    inner: Arc<dyn ReplaySaver>,
    saved: Arc<AtomicU64>,
}

impl ReplaySaver for CountedClips {
    fn save(&self, length: ClipLength) -> Result<PathBuf, String> {
        let saved = self.inner.save(length);
        self.saved
            .fetch_add(u64::from(saved.is_ok()), Ordering::Relaxed);
        saved
    }
}

/// [`Readings`] of this program.
pub struct AppReadings {
    pipelines: Pipelines,
    metrics: Arc<MediaMetrics>,
    parts: Parts,
    monitor: Option<SystemResourceMonitor>,
}

impl AppReadings {
    /// Those of `pipelines`, whose figures the meters of `parts` read into
    /// `metrics`. Reads nothing yet.
    pub fn new(pipelines: Pipelines, metrics: Arc<MediaMetrics>, parts: Parts) -> Self {
        Self {
            pipelines,
            metrics,
            parts,
            monitor: None,
        }
    }
}

impl Readings for AppReadings {
    fn activity(&mut self) -> Activity {
        let Some(all) = self.pipelines.now() else {
            return Activity::Unknown;
        };
        // The clips alone keep a pipeline running: nothing is recorded.
        let active: Vec<_> = all
            .iter()
            .filter(|pipeline| pipeline.recording || pipeline.streaming)
            .collect();
        let Some(video) = active.iter().find_map(|pipeline| pipeline.video.clone()) else {
            return Activity::Idle;
        };
        Activity::Running(Running {
            video,
            encodes: all
                .iter()
                .filter(|pipeline| pipeline.video.is_some())
                .count(),
            recording: active.iter().any(|pipeline| pipeline.recording),
            streaming: active.iter().any(|pipeline| pipeline.streaming),
            paused: active
                .iter()
                .all(|pipeline| pipeline.paused && !pipeline.streaming),
        })
    }

    #[allow(clippy::cast_precision_loss)]
    fn figures(&mut self) -> Vec<(Figure, f64)> {
        const MIB: f64 = 1024.0 * 1024.0;

        let monitor = self.monitor.get_or_insert_with(SystemResourceMonitor::new);
        let read = monitor.sample();
        let mebibytes = |bytes: Option<u64>| bytes.map(|bytes| bytes as f64 / MIB);
        let mut figures = vec![
            (Figure::Cpu, read.process_cpu_percent.map(f64::from)),
            (Figure::SystemCpu, read.system_cpu_percent.map(f64::from)),
            (Figure::Memory, mebibytes(read.process_memory_bytes)),
            (Figure::Resident, mebibytes(read.process_resident_bytes)),
            (
                Figure::SystemMemory,
                read.system_memory_used_bytes
                    .zip(read.system_memory_total_bytes)
                    .filter(|(_, total)| *total > 0)
                    .map(|(used, total)| used as f64 * 100.0 / total as f64),
            ),
            (
                Figure::Handles,
                monitor.open_handles().map(|open| open as f64),
            ),
            (Figure::Gpu, read.process_gpu_percent.map(f64::from)),
            (Figure::SystemGpu, read.system_gpu_percent.map(f64::from)),
            (
                Figure::VideoMemory,
                mebibytes(read.process_gpu_memory_bytes),
            ),
        ];
        if let Some(engines) = monitor.gpu_engines() {
            figures.extend([
                (Figure::GpuThreeD, Some(f64::from(engines.three_d))),
                (Figure::GpuCopy, Some(f64::from(engines.copy))),
                (Figure::GpuEncode, Some(f64::from(engines.video_encode))),
                (Figure::GpuDecode, Some(f64::from(engines.video_decode))),
            ]);
        }
        figures
            .into_iter()
            .filter_map(|(figure, value)| Some((figure, value?)))
            .collect()
    }

    fn totals(&mut self) -> Totals {
        // Reads the audio engine and the destinations into the figures.
        let _ = self.parts.meters.sample();
        let encoders = self.pipelines.progress();
        let mut running = RunningNow::default();
        for encoder in &encoders {
            running.encode.merge(encoder);
        }
        for (capture, pacing) in self.pipelines.counters() {
            running.add_counters(capture.frames_dropped, &pacing);
        }
        let page_faults = self
            .monitor
            .get_or_insert_with(SystemResourceMonitor::new)
            .page_faults();
        Totals {
            run: self.metrics.counts_with(&running),
            // With a recording on a pipeline of its own beside others, the
            // first encoder may not be the one of the video told.
            first_frames: encoders
                .first()
                .filter(|_| encoders.len() == 1 || !self.pipelines.any_own())
                .map(|encoder| encoder.frames_encoded),
            page_faults,
        }
    }

    fn destinations(&mut self) -> Vec<Destination> {
        let statuses = self.parts.streams.statuses();
        if statuses.is_empty() {
            return Vec::new();
        }
        let known = self.parts.destinations.list().unwrap_or_default();
        statuses
            .iter()
            .filter_map(|seen| {
                let destination = known.iter().find(|known| known.id == seen.destination)?;
                let counters = &seen.counters;
                Some(Destination {
                    id: seen.destination,
                    live: matches!(seen.status, LinkStatus::Live { .. }),
                    queued: Duration::from_millis(counters.queued_ms),
                    so_far: StreamedTo {
                        protocol: destination.protocol,
                        platform: platform::find(&destination.platform).map(|of| of.category),
                        bytes: counters.bytes_sent,
                        frames: counters.video_frames_sent,
                        frames_dropped: counters.dropped_frames(),
                        congestions: counters.congestion_events,
                        reconnects: counters.reconnects,
                        failed: matches!(seen.status, LinkStatus::Failed { .. }),
                    },
                })
            })
            .collect()
    }

    fn machine(&mut self) -> Machine {
        let memory = self
            .monitor
            .as_ref()
            .and_then(|monitor| monitor.sample().system_memory_total_bytes);
        let computer = Computer::read();
        let machine = Machine {
            cpu: openrecord_platform::processor_name(),
            threads: std::thread::available_parallelism()
                .ok()
                .and_then(|threads| u32::try_from(threads.get()).ok()),
            memory_bytes: memory,
            cores: computer.cores,
            on_mains: computer.on_mains,
            remote: computer.remote,
            displays: computer.displays,
            refresh_hz: computer.refresh_hz,
            ..Machine::default()
        };
        with_graphics_card(machine)
    }

    fn scene(&mut self) -> Option<SceneCounts> {
        let (on_air, scenes, _) = self.parts.studio.as_ref().map_or_else(
            || self.parts.scenes.on_air(),
            |studio| studio.now_on_air(StudioCanvas::Pc),
        );
        Some(counted(&scenes, on_air))
    }

    fn features(&mut self) -> Features {
        let parts = &self.parts;
        Features {
            clips: parts
                .clips
                .as_ref()
                .map(|clips| clips.state() == ClipState::On),
            delay: Some(
                parts
                    .delay
                    .as_ref()
                    .map_or(Duration::ZERO, |delay| delay.readout().target.duration()),
            ),
            plugins: parts
                .plugins
                .as_ref()
                .and_then(|plugins| plugins.installed().ok())
                .and_then(|installed| u32::try_from(installed.len()).ok()),
        }
    }

    fn card_refused(&mut self) -> Option<CardRefusal> {
        crate::recording::card_refusal()
    }

    fn startup(&mut self) -> Option<Duration> {
        self.parts.startup
    }

    fn thread_time(&mut self) -> Option<Duration> {
        openrecord_platform::thread_time()
    }

    fn clips(&mut self) -> u64 {
        self.parts.saved.load(Ordering::Relaxed)
    }

    fn look_chosen(&mut self) -> (Option<String>, Option<bool>) {
        let preferences = &self.parts.preferences;
        let theme = preferences.appearance().ok().flatten();
        (
            preferences.interface_language().ok().flatten(),
            theme.map(|look| look.theme == AppearanceTheme::Dark),
        )
    }

    fn rest(&mut self) {
        self.monitor = None;
    }
}

/// What `scenes` hold, and the items of the scene `on_air`, on both
/// canvases once the Mobile one has its own (ADR-0419). Counts only.
fn counted(scenes: &SceneCollection, on_air: Option<SceneId>) -> SceneCounts {
    let count = |all: usize| u32::try_from(all).unwrap_or(u32::MAX);
    let mut found = SceneCounts {
        scenes: count(scenes.scenes().len()),
        sources: SceneCounts::KINDS.map(|kind| (kind, 0)).to_vec(),
        ..SceneCounts::default()
    };
    for source in scenes.sources() {
        let kind = kind_name(source.kind.tag());
        if let Some((_, count)) = found.sources.iter_mut().find(|(known, _)| *known == kind) {
            *count += 1;
        }
    }
    let on_air = on_air.and_then(|scene| scenes.scene(scene));
    for item in on_air.into_iter().flat_map(Scene::walk) {
        found.items += 1;
        found.hidden += u32::from(!item.visible);
        found.filters += count(item.filters.len());
    }
    found
}

/// The name of a kind of source in a report.
const fn kind_name(kind: SourceKindTag) -> &'static str {
    match kind {
        SourceKindTag::Display => "display",
        SourceKindTag::Window => "window",
        SourceKindTag::VideoDevice => "camera",
        SourceKindTag::Image | SourceKindTag::Slideshow => "image",
        SourceKindTag::VideoFile | SourceKindTag::MediaPlaylist | SourceKindTag::Network => "video",
        SourceKindTag::Browser => "browser",
        SourceKindTag::Text => "text",
        SourceKindTag::Color => "color",
        SourceKindTag::ChatWidget
        | SourceKindTag::AlertWidget
        | SourceKindTag::AudioFile
        | SourceKindTag::Plugin => "other",
    }
}

/// `machine` with the first graphics card, and how many there are.
#[cfg(windows)]
fn with_graphics_card(machine: Machine) -> Machine {
    use openrecord_gpu::d3d11::{driver_version, enumerate_adapters};

    let cards: Vec<_> = enumerate_adapters()
        .unwrap_or_default()
        .into_iter()
        .filter(|card| !card.software)
        .collect();
    let Some(first) = cards.first() else {
        return machine;
    };
    Machine {
        gpu: Some(first.description.clone()),
        gpu_memory_bytes: Some(first.dedicated_video_memory),
        driver: driver_version(first.luid),
        gpus: u32::try_from(cards.len()).ok(),
        ..machine
    }
}

/// The same through Vulkan or Metal, which do not tell the card's memory.
#[cfg(not(windows))]
fn with_graphics_card(machine: Machine) -> Machine {
    let mut cards = openrecord_gpu::portable::enumerate_adapters();
    cards.retain(|card| !card.software);
    let Some(first) = cards.first() else {
        return machine;
    };
    Machine {
        gpu: Some(first.description.clone()),
        driver: (!first.driver.is_empty()).then(|| first.driver.clone()),
        gpus: u32::try_from(cards.len()).ok(),
        ..machine
    }
}

#[cfg(test)]
mod tests {
    use openrecord_domain::ids::SceneItemId;
    use openrecord_domain::scene::{ItemContent, SceneItem};

    use super::*;

    #[test]
    fn a_scene_is_told_by_counts_alone() {
        let empty = SceneId::from_raw(8);
        let group_of = |id, inside| {
            let inside = SceneItem {
                visible: false,
                ..SceneItem::new(SceneItemId::from_raw(inside), ItemContent::Scene(empty))
            };
            SceneItem::new(SceneItemId::from_raw(id), ItemContent::Group(vec![inside]))
        };
        let id = SceneId::from_raw(9);
        let mut scene = Scene::new(id, "my secret scene");
        scene.items = vec![group_of(1, 2)];
        scene.items[0].name = Some("my secret group".into());
        let mut scenes = SceneCollection::empty("Mine").unwrap();
        scenes.insert_scene(0, Scene::new(empty, "Empty")).unwrap();
        scenes.insert_scene(1, scene).unwrap();
        let found = counted(&scenes, Some(id));
        assert_eq!((found.items, found.hidden, found.filters), (2, 1, 0));
        assert_eq!(found.sources.len(), SceneCounts::KINDS.len());
        assert!(!format!("{found:?}").contains("secret"));
        assert_eq!(counted(&scenes, None).items, 0);

        // The items the Mobile canvas has of its own are counted too.
        scenes
            .replace_mobile_items(id, Some(vec![group_of(3, 4)]))
            .unwrap();
        let found = counted(&scenes, Some(id));
        assert_eq!((found.items, found.hidden), (4, 2));
    }

    #[test]
    fn every_kind_of_source_has_a_name_the_server_knows() {
        for kind in SourceKindTag::ALL {
            assert!(SceneCounts::KINDS.contains(&kind_name(kind)), "{kind:?}");
        }
    }
}

//! The Stats panel's wiring over fakes (ADR-0240, ADR-0267): wiring
//! samples nothing, starts no pipeline and reads no resource counter,
//! the GPU's included; a sample reads the destinations and the engine
//! without waiting for one still starting, and starts nothing either.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use crossbeam_channel::Receiver;
use openrecord_application::ports::resources::{
    FreeSpace, MediaMeters, ResourceMonitor, ResourceSnapshot,
};
use openrecord_application::ports::streaming::{DestinationStatus, LinkStatus, OutputCounters};
use openrecord_application::ports::volume_space::SpaceLevel;
use openrecord_application::services::program_output::{
    ProgramLauncher, ProgramPipeline, ProgramRate,
};
use openrecord_domain::ids::DestinationId;
use openrecord_muxing::Muxer;

use super::*;
use crate::sound::AudioEncoders;

/// Counts its samples: the Performance panel's process, memory and GPU
/// figures, whose first sample opens the GPU engine query.
#[derive(Default)]
struct CountingResources {
    samples: AtomicUsize,
}

impl ResourceMonitor for CountingResources {
    fn sample(&self) -> ResourceSnapshot {
        self.samples.fetch_add(1, Ordering::SeqCst);
        ResourceSnapshot::default()
    }
}

/// Counts what is asked of it and starts nothing.
#[derive(Default)]
struct CountingLauncher {
    setups: AtomicUsize,
    launches: AtomicUsize,
}

impl ProgramLauncher for CountingLauncher {
    fn setup(&self) -> Result<String, String> {
        self.setups.fetch_add(1, Ordering::SeqCst);
        Err("Nothing to capture in a test.".to_owned())
    }

    fn launch(&self, _rate: ProgramRate) -> Result<ProgramPipeline, String> {
        self.launches.fetch_add(1, Ordering::SeqCst);
        Err("Nothing to capture in a test.".to_owned())
    }
}

/// Statuses set by the test.
#[derive(Default)]
struct Statuses(Mutex<Vec<DestinationStatus>>);

impl StreamStatusPort for Statuses {
    fn statuses(&self) -> Vec<DestinationStatus> {
        self.0.lock().unwrap().clone()
    }

    fn subscribe(&self) -> Receiver<DestinationStatus> {
        crossbeam_channel::never()
    }
}

fn outputs(launcher: &Arc<CountingLauncher>) -> Arc<ProgramOutputs> {
    Arc::new(ProgramOutputs::new(
        Arc::clone(launcher) as _,
        Arc::new(Muxer::default()),
    ))
}

/// `outputs` with no canvas beside them.
fn alone(outputs: &Arc<ProgramOutputs>) -> Pipelines {
    Pipelines {
        program: Arc::clone(outputs),
        beside: None,
        own: Arc::default(),
    }
}

/// An engine that never finishes starting: a read that waited for it
/// would never return.
fn starting_audio() -> Arc<AppAudio> {
    Arc::new(AppAudio::still_starting(AudioEncoders::platform()))
}

#[test]
fn wiring_and_sampling_the_stats_panel_start_nothing_and_probe_no_gpu() {
    let resources = Arc::new(CountingResources::default());
    let launcher = Arc::new(CountingLauncher::default());
    let outputs = outputs(&launcher);
    let mut services = UiServices::in_memory();
    services.resources = Arc::clone(&resources) as _;
    with_media_meters(&mut services, &starting_audio(), &outputs, None);
    // Wiring samples nothing.
    assert_eq!(resources.samples.load(Ordering::SeqCst), 0);
    assert_eq!(launcher.setups.load(Ordering::SeqCst), 0);
    assert_eq!(launcher.launches.load(Ordering::SeqCst), 0);
    // A sample of the media figures, as the open panel takes each
    // second, reads no resource counter and starts no pipeline either.
    let _ = services.media_meters.sample();
    let _ = services.media_meters.sample();
    assert_eq!(resources.samples.load(Ordering::SeqCst), 0);
    assert_eq!(launcher.setups.load(Ordering::SeqCst), 0);
    assert_eq!(launcher.launches.load(Ordering::SeqCst), 0);
    // The outputs' stopped pipelines report to the panel's figures: no
    // other hook can take them.
    assert!(!outputs.on_pipeline_stopped(Arc::new(|_: &PipelineReport| {})));
}

#[test]
fn a_sample_reads_what_the_destinations_dropped_and_no_running_pipeline() {
    let launcher = Arc::new(CountingLauncher::default());
    let statuses = Arc::new(Statuses::default());
    let reader = meter_reader(
        Arc::new(MediaMetrics::new()),
        &starting_audio(),
        Arc::clone(&statuses) as _,
        &alone(&outputs(&launcher)),
    );
    let first = reader.sample();
    assert_eq!(first.drops.network, 0);
    assert_eq!(first.audio_underruns, 0, "the engine is still starting");
    *statuses.0.lock().unwrap() = vec![DestinationStatus {
        destination: DestinationId::from_raw(1),
        status: LinkStatus::Connecting,
        counters: OutputCounters {
            bytes_sent: 250_000,
            dropped_gop: 3,
            ..OutputCounters::default()
        },
        live_for: None,
    }];
    let second = reader.sample();
    assert_eq!(second.drops.network, 3);
    // No pipeline runs: nothing is lost before the encoder.
    assert_eq!(
        (
            second.drops.capture,
            second.drops.canvas,
            second.drops.encoder
        ),
        (0, 0, 0)
    );
    // No render producer ran and nothing was encoded: those figures are
    // dashes in the panel.
    assert_eq!(second.frame_time.count, 0);
    assert_eq!(second.encode.count, 0);
    assert_eq!(second.capture_to_preview.count, 0);
    assert_eq!(launcher.launches.load(Ordering::SeqCst), 0);
}

/// A recorder whose watch read this much space.
const SPACE: FreeSpace = FreeSpace {
    available: 5,
    total: 10,
    level: SpaceLevel::Low,
};

struct WatchedSpace;

impl OutputMeters for WatchedSpace {
    fn sample(&self) -> OutputSnapshot {
        OutputSnapshot {
            free_space: Some(SPACE),
            ..OutputSnapshot::default()
        }
    }
}

#[test]
fn the_bars_meters_keep_the_free_space_and_count_no_frames_without_a_pipeline() {
    let launcher = Arc::new(CountingLauncher::default());
    let mut services = UiServices::in_memory();
    services.output_meters = Arc::new(WatchedSpace);
    // Not those of the whole run, which other tests record into.
    with_meters_of(
        &mut services,
        &starting_audio(),
        &outputs(&launcher),
        None,
        Arc::default(),
    );
    let read = services.output_meters.sample();
    assert_eq!(read.free_space, Some(SPACE));
    assert_eq!(read.dropped, None, "nothing runs");
    assert_eq!(launcher.launches.load(Ordering::SeqCst), 0);
}

#[test]
fn every_producer_records_into_one_set_of_figures() {
    assert!(Arc::ptr_eq(media_metrics(), media_metrics()));
}

/// One recording on a running program pipeline, rav1e at 160×90 on the
/// CPU from a pattern stamped on the system clock: the panel reads its
/// encode latency while it runs, and once it stops its report reaches the
/// run's figures through the outputs' hook. No display, GPU or device.
mod pipeline {
    use std::sync::atomic::AtomicBool;
    use std::thread::JoinHandle;
    use std::time::Instant;

    use async_trait::async_trait;
    use crossbeam_channel::Sender;
    use openrecord_application::ports::capture::{
        CaptureError, CaptureEvent, CaptureSourceId, CapturedVideoFrame, PermissionKind,
        PermissionState, VideoCaptureConfig, VideoCaptureMetricsSnapshot, VideoCaptureOpenResult,
        VideoCapturePort, VideoCaptureSession, VideoCaptureSourceDescriptor, VideoSourceKind,
    };
    use openrecord_application::ports::compositor::CanvasFormat;
    use openrecord_application::ports::encoding::{
        BackendId, GopConfig, LatencyMode, QualityPreset, RateControlMode, VideoCodec,
        VideoEncoderConfig,
    };
    use openrecord_application::ports::muxing::Container;
    use openrecord_application::ports::streaming::NalFraming;
    use openrecord_application::services::multi_canvas::CanvasRefusal;
    use openrecord_application::services::mux_loop::SyncPolicy;
    use openrecord_application::services::program_output::{ProgramPlan, RecordingTarget};
    use openrecord_application::services::recording::RecordingOutput;
    use openrecord_application::ApplicationError;
    use openrecord_compositor::CpuConverter;
    use openrecord_domain::canvas::CanvasSet;
    use openrecord_domain::ids::CanvasId;
    use openrecord_encoding::{Rav1eBackend, RAV1E_BACKEND_ID};
    use openrecord_media_core::{
        ColorSpace, FrameRate, MediaClock, PixelFormat, SystemMediaClock, VideoFrame,
    };

    use super::*;

    const SIZE: (u32, u32) = (160, 90);

    fn descriptor() -> VideoCaptureSourceDescriptor {
        VideoCaptureSourceDescriptor {
            id: CaptureSourceId::new("test.stats-pattern"),
            kind: VideoSourceKind::SyntheticTest,
            display_name: "Pattern".into(),
            native_resolution: Some(SIZE),
            max_frame_rate: Some(FrameRate::FPS_30),
            supports_hdr: false,
            has_audio: false,
        }
    }

    /// Sends a grey frame about every 20 ms until stopped, stamped on the
    /// clock as it is sent.
    struct Pattern {
        clock: Arc<dyn MediaClock>,
    }

    struct PatternSession {
        clock: Arc<dyn MediaClock>,
        descriptor: VideoCaptureSourceDescriptor,
        sender: Option<Sender<CapturedVideoFrame>>,
        stop: Arc<AtomicBool>,
        producer: Option<JoinHandle<()>>,
    }

    impl std::fmt::Debug for PatternSession {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("PatternSession").finish_non_exhaustive()
        }
    }

    impl VideoCaptureSession for PatternSession {
        fn start(&mut self) -> Result<(), CaptureError> {
            let sender = self.sender.take().ok_or(CaptureError::SourceClosed)?;
            let (clock, stop) = (Arc::clone(&self.clock), Arc::clone(&self.stop));
            let source = self.descriptor.id.clone();
            let pixels: Arc<[u8]> =
                Arc::from(vec![128_u8; (SIZE.0 * SIZE.1 * 4) as usize].into_boxed_slice());
            self.producer = Some(std::thread::spawn(move || {
                while !stop.load(Ordering::Acquire) {
                    let pts = clock.now();
                    let frame = VideoFrame::Cpu {
                        format: PixelFormat::Bgra8,
                        width: SIZE.0,
                        height: SIZE.1,
                        stride: SIZE.0 * 4,
                        data: Arc::clone(&pixels),
                        color_space: ColorSpace::SRGB,
                        pts,
                    };
                    let captured = CapturedVideoFrame {
                        frame,
                        source: source.clone(),
                        capture_pts: pts,
                        dropped_since_last: 0,
                    };
                    if sender.try_send(captured).is_err() && stop.load(Ordering::Acquire) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
            }));
            Ok(())
        }

        fn stop(&mut self) -> Result<(), CaptureError> {
            self.stop.store(true, Ordering::Release);
            if let Some(producer) = self.producer.take() {
                let _ = producer.join();
            }
            Ok(())
        }

        fn descriptor(&self) -> &VideoCaptureSourceDescriptor {
            &self.descriptor
        }

        fn metrics(&self) -> VideoCaptureMetricsSnapshot {
            VideoCaptureMetricsSnapshot::default()
        }
    }

    #[async_trait]
    impl VideoCapturePort for Pattern {
        async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
            Ok(vec![descriptor()])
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
            config: VideoCaptureConfig,
        ) -> Result<VideoCaptureOpenResult, CaptureError> {
            let (frames_tx, frames) = crossbeam_channel::bounded(config.frame_queue_capacity);
            let (_events_tx, events) = crossbeam_channel::bounded::<CaptureEvent>(1);
            Ok(VideoCaptureOpenResult {
                session: Box::new(PatternSession {
                    clock: Arc::clone(&self.clock),
                    descriptor: source.clone(),
                    sender: Some(frames_tx),
                    stop: Arc::new(AtomicBool::new(false)),
                    producer: None,
                }),
                frames,
                events,
            })
        }
    }

    /// The pattern encoded by rav1e on the CPU.
    struct Rav1eProgram {
        clock: Arc<dyn MediaClock>,
    }

    impl ProgramLauncher for Rav1eProgram {
        fn setup(&self) -> Result<String, String> {
            Ok("Pattern, AV1 (software).".into())
        }

        fn launch(&self, _rate: ProgramRate) -> Result<ProgramPipeline, String> {
            let canvas = CanvasFormat {
                width: SIZE.0,
                height: SIZE.1,
                pixel_format: PixelFormat::I420,
                color_space: ColorSpace::BT709_SDR,
            };
            let plan = ProgramPlan {
                source: descriptor(),
                capture: VideoCaptureConfig {
                    frame_rate: FrameRate::FPS_30,
                    frame_queue_capacity: 8,
                    ..VideoCaptureConfig::default()
                },
                encoder_backend: BackendId::new(RAV1E_BACKEND_ID),
                encoder: VideoEncoderConfig {
                    codec: VideoCodec::Av1,
                    input_pixel_format: PixelFormat::I420,
                    width: SIZE.0,
                    height: SIZE.1,
                    frame_rate: FrameRate::FPS_30,
                    color_space: ColorSpace::BT709_SDR,
                    rate_control: RateControlMode::ConstantQuality { quality: 40 },
                    gop: GopConfig {
                        keyframe_interval_frames: 15,
                        max_b_frames: 0,
                        scene_cut_detection: false,
                    },
                    preset: QualityPreset::UltraFast,
                    latency: LatencyMode::ZeroLatency,
                },
                repeat_after: None,
                nal_framing: NalFraming::AnnexB,
                packet_queue_capacity: 64,
                drain_timeout: Duration::from_secs(300),
            };
            let converter = CpuConverter::new(canvas).map_err(|error| error.to_string())?;
            let capture = Pattern {
                clock: Arc::clone(&self.clock),
            };
            futures::executor::block_on(ProgramPipeline::start(
                plan,
                Arc::clone(&self.clock),
                &capture,
                &Rav1eBackend,
                Box::new(converter),
            ))
            .map_err(|error| error.to_string())
        }
    }

    /// A canvas beside the program, whose outputs were made.
    struct Beside(Arc<ProgramOutputs>);

    impl CanvasOutputs for Beside {
        fn canvas_set(&self) -> Option<CanvasSet> {
            Some(CanvasSet::standard())
        }

        fn primary(&self) -> Option<CanvasId> {
            CanvasSet::standard()
                .canvases()
                .first()
                .map(openrecord_domain::canvas::ConfiguredCanvas::id)
        }

        fn outputs(&self, _canvas: CanvasId) -> Result<Arc<ProgramOutputs>, CanvasRefusal> {
            Ok(Arc::clone(&self.0))
        }

        fn beside(&self) -> Vec<Arc<ProgramOutputs>> {
            vec![Arc::clone(&self.0)]
        }

        fn on_pipelines_stopped(&self, hook: Arc<PipelineReports>) -> bool {
            self.0.on_pipeline_stopped(hook)
        }
    }

    #[test]
    fn a_running_pipeline_reads_its_encode_latency_and_its_stop_adds_its_report() {
        read_live_then_once_stopped(|running| Pipelines {
            program: running,
            beside: None,
            own: Arc::default(),
        });
    }

    #[test]
    fn a_canvas_beside_an_idle_program_is_read_and_counted_the_same_way() {
        read_live_then_once_stopped(|running| Pipelines {
            program: outputs(&Arc::default()),
            beside: Some(Arc::new(Beside(running))),
            own: Arc::default(),
        });
    }

    /// Record on a pipeline `placed` among the panel's, reading the panel
    /// while it runs and after it stopped.
    fn read_live_then_once_stopped(placed: impl Fn(Arc<ProgramOutputs>) -> Pipelines) {
        let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
        let outputs = Arc::new(ProgramOutputs::new(
            Arc::new(Rav1eProgram { clock }),
            Arc::new(Muxer::default()),
        ));
        let metrics = Arc::new(MediaMetrics::new());
        let pipelines = placed(Arc::clone(&outputs));
        feed_stopped_pipelines(&pipelines.program, pipelines.beside.as_deref(), &metrics);
        let reader = meter_reader(
            Arc::clone(&metrics),
            &starting_audio(),
            Arc::new(Statuses::default()),
            &pipelines,
        );
        outputs
            .start_recording(RecordingTarget {
                container: Container::FMp4,
                sync_policy: SyncPolicy::Never,
                output: RecordingOutput {
                    sink: Box::new(Vec::<u8>::new()),
                    journal: None,
                },
            })
            .expect("the recording starts on the program");
        // While it runs, the panel reads the encoder's latency so far;
        // nothing has reached the run's figures yet.
        let deadline = Instant::now() + Duration::from_secs(120);
        let live = loop {
            let encode = reader.sample().encode;
            if encode.count >= 3 {
                break encode.count;
            }
            assert!(Instant::now() < deadline, "no encode latency read live");
            std::thread::sleep(Duration::from_millis(20));
        };
        assert_eq!(metrics.snapshot().frames_encoded, 0, "not stopped yet");
        // So does the transport bar, the frames so far and those lost.
        let bar = ProgramMeters {
            recorder: Arc::new(WatchedSpace),
            pipelines: pipelines.clone(),
        };
        let counted = bar.sample();
        let dropped = counted.dropped.expect("the pipeline counts its frames");
        assert!(dropped.frames > 0, "{live} encoded, {dropped:?}");
        assert!(dropped.lost < dropped.frames, "{dropped:?}");
        assert_eq!(counted.free_space, Some(SPACE));
        let report = outputs.stop_recording().expect("the recording stops");
        let pipeline = report.pipeline.expect("the pipeline stopped with it");
        // Its report reached the figures once, through the hook.
        let figures = metrics.snapshot();
        assert_eq!(figures.frames_encoded, pipeline.encode.frames_encoded);
        assert_eq!(
            figures.encode_latency.count,
            pipeline.encode.feed_to_packet.count()
        );
        assert!(figures.encode_latency.count >= live);
        assert_eq!(bar.sample().dropped, None, "no pipeline runs");
        // Stopped, the panel reads the report alone: nothing counted twice.
        assert_eq!(reader.sample().encode.count, figures.encode_latency.count);
    }
}

/// The performance statistics read what this computer says of itself, and
/// start no pipeline (ADR-0368).
#[test]
fn the_performance_statistics_read_idle_outputs_as_idle() {
    use openrecord_application::ports::performance_reports::Figure;

    use crate::performance::{Activity, AppReadings, Parts, Readings};

    let launcher = Arc::new(CountingLauncher::default());
    let mut readings = AppReadings::new(
        alone(&outputs(&launcher)),
        Arc::new(MediaMetrics::new()),
        Parts::of(&mut UiServices::in_memory(), None),
    );
    assert_eq!(readings.activity(), Activity::Idle);
    assert_eq!(readings.destinations(), []);
    let totals = readings.totals();
    assert_eq!((totals.first_frames, totals.run.bytes_sent), (None, 0));
    assert_eq!(readings.scene().map(|scene| scene.items), Some(0));
    assert_eq!(readings.clips(), 0);
    assert_eq!(launcher.launches.load(Ordering::SeqCst), 0);
    let figures = readings.figures();
    let machine = readings.machine();
    assert!(machine.threads.is_some_and(|threads| threads > 0));
    if cfg!(any(windows, target_os = "linux")) {
        assert!(figures
            .iter()
            .any(|(figure, value)| *figure == Figure::Resident && *value > 1.0));
        assert!(machine
            .memory_bytes
            .is_some_and(|bytes| bytes > 512 * 1024 * 1024));
    }
    readings.rest();
}

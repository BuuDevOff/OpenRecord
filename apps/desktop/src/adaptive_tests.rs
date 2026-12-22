//! The adaptive resource policy as the composition root wires it, over
//! in-memory services, fake previews, a fake monitor and a program
//! pipeline that launches nothing: nothing here opens a window, a device
//! or the user's config directory.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::preferences::{AdaptivePolicyPreferences, PreferencesStore};
use openrecord_application::ports::program::PreviewFrame;
use openrecord_application::ports::resources::ResourceSnapshot;
use openrecord_application::services::adaptive_policy::{AdaptiveChange, PreviewLevel};
use openrecord_application::services::program_output::ProgramPipeline;
use openrecord_application::services::program_output::{ProgramLauncher, ProgramRate};

use super::*;

/// A program pipeline that launches nothing.
struct NoProgram;

impl ProgramLauncher for NoProgram {
    fn setup(&self) -> Result<String, String> {
        Err("no program in this test".into())
    }

    fn launch(&self, _rate: ProgramRate) -> Result<ProgramPipeline, String> {
        Err("no program in this test".into())
    }
}

/// A preview that runs when the test says and counts what it is asked.
#[derive(Default)]
struct FakePreview {
    running: AtomicBool,
    asked: AtomicU64,
}

impl ProgramPreview for FakePreview {
    fn status(&self) -> PreviewStatus {
        self.asked.fetch_add(1, Ordering::SeqCst);
        if self.running.load(Ordering::SeqCst) {
            PreviewStatus::Running {
                not_drawn: Vec::new(),
                problem: None,
            }
        } else {
            PreviewStatus::Stopped
        }
    }

    fn start(&self, _width: u32, _height: u32) {}

    fn stop(&self) {}

    fn latest(&self) -> Option<Arc<PreviewFrame>> {
        None
    }
}

/// A resource monitor that reports what the test sets and counts its
/// samples.
#[derive(Default)]
struct FakeMonitor {
    cpu: Mutex<Option<f32>>,
    samples: AtomicU64,
}

impl ResourceMonitor for FakeMonitor {
    fn sample(&self) -> ResourceSnapshot {
        self.samples.fetch_add(1, Ordering::SeqCst);
        ResourceSnapshot {
            system_cpu_percent: *self.cpu.lock().unwrap_or_else(PoisonError::into_inner),
            ..ResourceSnapshot::default()
        }
    }
}

struct Rig {
    services: UiServices,
    store: Arc<InMemoryPreferencesStore>,
    stage: Arc<FakePreview>,
    program: Arc<FakePreview>,
    monitor: Arc<FakeMonitor>,
    made: Arc<AtomicU64>,
    outputs: Arc<ProgramOutputs>,
    service: Arc<AdaptiveService>,
}

fn rig() -> Rig {
    let store = Arc::new(InMemoryPreferencesStore::default());
    let stage = Arc::new(FakePreview::default());
    let program = Arc::new(FakePreview::default());
    let mut services = UiServices::in_memory();
    services.preferences = Arc::clone(&store) as Arc<dyn PreferencesStore>;
    services.preview = Arc::clone(&stage) as Arc<dyn ProgramPreview>;
    services.studio.program = Arc::clone(&program) as Arc<dyn ProgramPreview>;
    let outputs = Arc::new(ProgramOutputs::new(
        Arc::new(NoProgram),
        Arc::new(openrecord_muxing::Muxer::default()),
    ));
    let monitor = Arc::new(FakeMonitor::default());
    let made = Arc::new(AtomicU64::new(0));
    let factory: MonitorFactory = {
        let monitor = Arc::clone(&monitor);
        let made = Arc::clone(&made);
        Box::new(move || {
            made.fetch_add(1, Ordering::SeqCst);
            Arc::clone(&monitor) as Arc<dyn ResourceMonitor>
        })
    };
    let service = wire(&mut services, Arc::clone(&outputs), factory);
    Rig {
        services,
        store,
        stage,
        program,
        monitor,
        made,
        outputs,
        service,
    }
}

const ON: AdaptivePolicyPreferences = AdaptivePolicyPreferences {
    enabled: true,
    may_lower_recording: false,
    stream_floor_percent: 50,
};

#[test]
fn off_at_startup_its_thread_makes_samples_and_asks_nothing() {
    let rig = rig();
    let wired = rig
        .services
        .adaptive
        .as_ref()
        .expect("the views get the policy");
    assert!(Arc::ptr_eq(wired, &rig.service));
    assert_eq!(
        rig.service.preferences(),
        AdaptivePolicyPreferences::DEFAULT
    );
    *rig.monitor
        .cpu
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some(100.0);
    rig.stage.running.store(true, Ordering::SeqCst);

    let running = rig
        .service
        .start(Duration::from_millis(2))
        .expect("a thread");
    std::thread::sleep(Duration::from_millis(150));
    drop(running);

    assert_eq!(rig.made.load(Ordering::SeqCst), 0, "no monitor was made");
    assert_eq!(rig.monitor.samples.load(Ordering::SeqCst), 0);
    assert_eq!(
        rig.stage.asked.load(Ordering::SeqCst),
        0,
        "no preview was asked"
    );
    assert_eq!(rig.program.asked.load(Ordering::SeqCst), 0);
    assert_eq!(rig.service.board().preview_level(), PreviewLevel::Full);
    assert_eq!(rig.service.board().take(), Vec::<AdaptiveChange>::new());
    assert_eq!(rig.store.adaptive_policy().expect("readable"), None);
    assert!(!rig.outputs.is_streaming() && !rig.outputs.is_recording());
}

#[test]
fn turned_on_it_reads_the_previews_and_lowers_only_what_runs() {
    let rig = rig();
    rig.service.set_preferences(ON).expect("saved");
    assert_eq!(rig.store.adaptive_policy().expect("readable"), Some(ON));
    *rig.monitor
        .cpu
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some(99.0);

    // Nothing previewed, nothing streamed: loaded readings lower nothing.
    for _ in 0..9 {
        rig.service.read_once();
    }
    assert_eq!(rig.made.load(Ordering::SeqCst), 1);
    assert_eq!(rig.service.board().preview_level(), PreviewLevel::Full);

    // The studio's Program view draws: the preview gives way first.
    rig.program.running.store(true, Ordering::SeqCst);
    for _ in 0..3 {
        rig.service.read_once();
    }
    assert_eq!(rig.service.board().preview_level(), PreviewLevel::Reduced);
    let told = rig.service.board().take();
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].lowers());

    // No stream runs on the program pipeline: past the preview's lowest
    // level, nothing more is lowered.
    for _ in 0..30 {
        rig.service.read_once();
    }
    assert_eq!(rig.service.board().preview_level(), PreviewLevel::Lowest);
    assert!(!rig.outputs.is_streaming());

    // Turned off in Settings: the preview is drawn as chosen again.
    let back = rig
        .service
        .set_preferences(AdaptivePolicyPreferences {
            enabled: false,
            ..ON
        })
        .expect("saved");
    assert_eq!(back.len(), 1);
    assert_eq!(rig.service.board().preview_level(), PreviewLevel::Full);
    assert!(
        !rig.store
            .adaptive_policy()
            .expect("readable")
            .expect("kept")
            .enabled
    );
}

#[test]
fn the_loop_reads_the_load_once_turned_on_and_stops_when_dropped() {
    let rig = rig();
    rig.service.set_preferences(ON).expect("saved");
    let running = rig
        .service
        .start(Duration::from_millis(2))
        .expect("a thread");
    // Generous: a loaded machine may run the thread late.
    let deadline = Instant::now() + Duration::from_secs(20);
    while rig.monitor.samples.load(Ordering::SeqCst) < 3 {
        assert!(Instant::now() < deadline, "the loop took no reading");
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(running);
    let stopped = rig.monitor.samples.load(Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(rig.monitor.samples.load(Ordering::SeqCst), stopped);
}

/// A program pipeline whose start waits until the test lets it go.
struct SlowProgram {
    starting: std::sync::mpsc::Sender<()>,
    release: Mutex<std::sync::mpsc::Receiver<()>>,
}

impl ProgramLauncher for SlowProgram {
    fn setup(&self) -> Result<String, String> {
        let _ = self.starting.send(());
        let _ = self
            .release
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .recv();
        Err("no program in this test".into())
    }

    fn launch(&self, _rate: ProgramRate) -> Result<ProgramPipeline, String> {
        Err("no program in this test".into())
    }
}

#[test]
fn what_runs_now_is_read_while_a_start_holds_the_outputs() {
    const LONG: Duration = Duration::from_secs(60);
    let (starting, on_start) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel();
    let outputs = Arc::new(ProgramOutputs::new(
        Arc::new(SlowProgram {
            starting,
            release: Mutex::new(released),
        }),
        Arc::new(openrecord_muxing::Muxer::default()),
    ));
    let start = std::thread::spawn({
        let outputs = Arc::clone(&outputs);
        move || {
            outputs
                .start_stream(None, |_| unreachable!("no pipeline"))
                .is_err()
        }
    });
    on_start.recv_timeout(LONG).expect("the start runs");

    let running = AppOutputs {
        outputs,
        previews: [
            Arc::new(FakePreview::default()),
            Arc::new(FakePreview::default()),
        ],
        last: Mutex::new(AttachedNow {
            streaming: false,
            recording: true,
        }),
    };
    let (answer, answered) = std::sync::mpsc::channel();
    let asking = std::thread::spawn(move || {
        let _ = answer.send(running.now());
        running
    });
    let read = answered.recv_timeout(LONG);
    drop(release);
    assert!(start.join().unwrap(), "nothing starts here");
    let running = asking.join().unwrap();
    // As last read while the start held the outputs, then as they are.
    assert!(read.expect("answered during the start").recording);
    assert_eq!(running.now(), OutputsNow::default());
}

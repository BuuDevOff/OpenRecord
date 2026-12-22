//! The engine is told whether a recording runs and whether the program is
//! live, from the controls' statuses (ADR-0200).

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use openrecord_application::in_memory::NoAudioMeters;
use openrecord_application::ports::audio::{AudioDeviceError, AudioEndpointInfo};
use openrecord_application::ports::audio_engine::{
    AudioEngineError, AudioEngineMetrics, AudioEnginePort, AudioMeterSource, AudioTapStream,
    MixPlan, RoutingCondition, TapConfig, TapId,
};
use openrecord_application::ports::live::{GoLive, LiveError, LiveStatus};
use openrecord_application::ports::recorder::{
    RecordedFile, Recorder, RecorderError, RecorderStatus,
};
use openrecord_domain::ids::DestinationId;

use super::{follow_conditions, live_runs, recording_runs, Conditions};

/// An engine that reports each condition it is given.
struct Engine {
    told: Mutex<mpsc::Sender<(RoutingCondition, bool)>>,
}

impl Engine {
    fn new() -> (Arc<Self>, Receiver<(RoutingCondition, bool)>) {
        let (told, heard) = mpsc::channel();
        (
            Arc::new(Self {
                told: Mutex::new(told),
            }),
            heard,
        )
    }
}

impl AudioEnginePort for Engine {
    fn apply(&self, _plan: MixPlan) -> Result<(), AudioEngineError> {
        Ok(())
    }

    fn open_tap(
        &self,
        _tap: TapId,
        _config: TapConfig,
    ) -> Result<AudioTapStream, AudioEngineError> {
        Err(AudioEngineError::Stopped)
    }

    fn meters(&self) -> Arc<dyn AudioMeterSource> {
        Arc::new(NoAudioMeters)
    }

    fn metrics(&self) -> AudioEngineMetrics {
        AudioEngineMetrics::default()
    }

    fn endpoints(&self) -> Result<Vec<AudioEndpointInfo>, AudioDeviceError> {
        Ok(Vec::new())
    }

    fn set_condition(&self, condition: RoutingCondition, active: bool) {
        let _ = self.told.lock().unwrap().send((condition, active));
    }
}

/// Everything `heard` holds now.
fn drain(heard: &Receiver<(RoutingCondition, bool)>) -> Vec<(RoutingCondition, bool)> {
    heard.try_iter().collect()
}

fn recording() -> RecorderStatus {
    RecorderStatus::Recording {
        path: PathBuf::from("take.mp4"),
        recorded: Duration::ZERO,
        note: None,
        paused: false,
    }
}

fn ready() -> RecorderStatus {
    RecorderStatus::Ready {
        setup: String::new(),
        last: None,
        problem: None,
    }
}

#[test]
fn a_recording_runs_until_its_file_is_closed_and_a_stream_until_it_drained() {
    assert!(!recording_runs(&ready()));
    assert!(!recording_runs(&RecorderStatus::Starting));
    assert!(recording_runs(&recording()));
    assert!(recording_runs(&RecorderStatus::Recording {
        path: PathBuf::from("take.mp4"),
        recorded: Duration::ZERO,
        note: None,
        paused: true,
    }));
    assert!(recording_runs(&RecorderStatus::Stopping {
        path: PathBuf::from("take.mp4"),
    }));
    assert!(!live_runs(&LiveStatus::Ready { problem: None }));
    assert!(!live_runs(&LiveStatus::Starting));
    assert!(live_runs(&LiveStatus::Live { destinations: 2 }));
    assert!(live_runs(&LiveStatus::Stopping));
}

#[test]
fn only_changes_are_told_and_a_new_engine_is_told_everything() {
    let (engine, heard) = Engine::new();
    let mut conditions = Conditions::default();
    // No engine yet: nothing to tell.
    conditions.step(None, true, false);
    assert_eq!(drain(&heard), []);

    conditions.step(Some(Arc::clone(&engine) as _), true, false);
    assert_eq!(
        drain(&heard),
        [
            (RoutingCondition::Recording, true),
            (RoutingCondition::Live, false)
        ]
    );
    conditions.step(Some(Arc::clone(&engine) as _), true, false);
    assert_eq!(drain(&heard), [], "nothing changed");
    conditions.step(Some(Arc::clone(&engine) as _), false, true);
    assert_eq!(
        drain(&heard),
        [
            (RoutingCondition::Recording, false),
            (RoutingCondition::Live, true)
        ]
    );

    // An engine started again begins with every condition off.
    let (again, heard_again) = Engine::new();
    conditions.step(Some(Arc::clone(&again) as _), false, true);
    assert_eq!(
        drain(&heard_again),
        [
            (RoutingCondition::Recording, false),
            (RoutingCondition::Live, true)
        ]
    );
    assert_eq!(drain(&heard), []);
}

/// A Record control whose status the test sets.
struct Record(Mutex<RecorderStatus>);

impl Recorder for Record {
    fn status(&self) -> RecorderStatus {
        self.0.lock().unwrap().clone()
    }

    fn start(&self) -> Result<PathBuf, RecorderError> {
        Err(RecorderError::Busy)
    }

    fn stop(&self) -> Result<RecordedFile, RecorderError> {
        Err(RecorderError::NotRecording)
    }
}

/// A Go Live control whose status the test sets.
struct Live(Mutex<LiveStatus>);

impl GoLive for Live {
    fn status(&self) -> LiveStatus {
        self.0.lock().unwrap().clone()
    }

    fn start(&self) -> Result<usize, LiveError> {
        Err(LiveError::Busy)
    }

    fn stop(&self) -> Result<(), LiveError> {
        Err(LiveError::NotLive)
    }

    fn retry(&self, _destination: DestinationId) -> Result<(), LiveError> {
        Err(LiveError::NotLive)
    }
}

/// The next condition the engine hears, waiting for the thread.
fn next(heard: &Receiver<(RoutingCondition, bool)>) -> (RoutingCondition, bool) {
    heard
        .recv_timeout(Duration::from_secs(30))
        .expect("the engine is told")
}

#[test]
fn the_engine_follows_a_recording_that_ends_on_its_own() {
    let (engine, heard) = Engine::new();
    let record = Arc::new(Record(Mutex::new(ready())));
    let live = Arc::new(Live(Mutex::new(LiveStatus::Ready { problem: None })));
    let given: Arc<dyn AudioEnginePort> = engine;
    let watch = follow_conditions(
        Arc::clone(&record) as _,
        Arc::clone(&live) as _,
        Box::new(move || Some(Arc::clone(&given))),
        Duration::from_millis(5),
    );
    assert_eq!(next(&heard), (RoutingCondition::Recording, false));
    assert_eq!(next(&heard), (RoutingCondition::Live, false));

    *record.0.lock().unwrap() = recording();
    assert_eq!(next(&heard), (RoutingCondition::Recording, true));
    *live.0.lock().unwrap() = LiveStatus::Live { destinations: 1 };
    assert_eq!(next(&heard), (RoutingCondition::Live, true));
    // The space watch stopped it: no Stop was pressed.
    *record.0.lock().unwrap() = ready();
    assert_eq!(next(&heard), (RoutingCondition::Recording, false));

    drop(watch);
    *live.0.lock().unwrap() = LiveStatus::Ready { problem: None };
    assert!(
        heard.recv_timeout(Duration::from_millis(50)).is_err(),
        "a dropped watch tells nothing more"
    );
}

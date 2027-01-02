//! A block reaches those who read a tap when the mixer has rendered it,
//! not at the tap pump's next turn (ADR-0479): the end of a recording
//! waits for the sound of its last picture, and every millisecond a block
//! waits in its ring is one the Stop waits too.

use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::ports::audio::NoRealtimeThreads;
use openrecord_application::ports::audio_engine::{AudioEnginePort, TapConfig, TapId};
use openrecord_audio::testing::fake_backend::FakeDeviceBackend;
use openrecord_audio::{AudioEngine, AudioEngineConfig};
use openrecord_media_core::{MediaClock, SystemMediaClock};

#[test]
fn a_block_reaches_its_tap_without_waiting_for_the_pumps_period() {
    // A period no test would wait for: only the mixer's wake moves a block
    // sooner.
    let config = AudioEngineConfig {
        tap_period: Duration::from_secs(30),
        ..AudioEngineConfig::default()
    };
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let engine = AudioEngine::start(
        &config,
        Arc::new(FakeDeviceBackend::new()),
        clock,
        Arc::new(NoRealtimeThreads),
    )
    .unwrap();
    let tap = engine
        .open_tap(TapId::Master, TapConfig::default())
        .unwrap();
    let began = Instant::now();
    let mut last = None;
    // Twenty blocks are 200 ms of sound.
    for block in 0..20 {
        let frame = tap
            .frames
            .recv_timeout(Duration::from_secs(5))
            .unwrap_or_else(|_| panic!("block {block} did not reach the tap"));
        let pts = frame.frame.pts.ticks;
        if let Some(last) = last {
            assert_eq!(pts - last, 480, "the blocks follow one another");
        }
        last = Some(pts);
    }
    assert!(
        began.elapsed() < Duration::from_secs(5),
        "twenty blocks took {:?}",
        began.elapsed()
    );
    // The pump sleeps for its whole period: the shutdown wakes it.
    let stopping = Instant::now();
    engine.shutdown();
    assert!(
        stopping.elapsed() < Duration::from_secs(5),
        "the shutdown took {:?}",
        stopping.elapsed()
    );
}

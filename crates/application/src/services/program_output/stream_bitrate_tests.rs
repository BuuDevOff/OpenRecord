//! The stream's bitrate lowered and raised while it runs (ADR-0220), over
//! fake ports: a recording that shares the encoder is never lowered
//! without leave, and one that joins a lowered stream starts at the
//! configured bitrate.

use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32};
use std::sync::Arc;
use std::time::Duration;

use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::Protocol;

use super::fakes::{fake_rate, streaming, wait_until, FakeLauncher, KeepingMuxing, LaneTransport};
use super::*;
use crate::ports::destinations::Secret;
use crate::ports::encoding::VideoCodec;
use crate::services::adaptive_policy::StreamRateControl;
use crate::services::destinations::{PublishTarget, ResolvedTarget};
use crate::services::streaming::StreamingService;

const CONFIGURED: u32 = 4_500;

fn target() -> ResolvedTarget {
    let id = DestinationId::from_raw(1);
    (
        id,
        Ok(PublishTarget {
            destination: id,
            platform: PlatformId::custom(),
            protocol: Protocol::Rtmp,
            server_url: "rtmp://127.0.0.1/live".into(),
            stream_key: Some(Secret::new("test-key")),
            srt_passphrase: None,
        }),
    )
}

struct Rig {
    launcher: Arc<FakeLauncher>,
    muxing: Arc<KeepingMuxing>,
    outputs: ProgramOutputs,
    service: StreamingService,
}

impl Rig {
    fn over(launcher: FakeLauncher) -> Self {
        let launcher = Arc::new(launcher);
        let muxing = Arc::new(KeepingMuxing::default());
        let outputs = ProgramOutputs::new(
            Arc::clone(&launcher) as Arc<dyn ProgramLauncher>,
            Arc::clone(&muxing) as Arc<dyn MuxingPort>,
        );
        Self {
            launcher,
            muxing,
            outputs,
            service: streaming(Arc::new(LaneTransport::default())),
        }
    }

    fn new() -> Self {
        Self::over(FakeLauncher::new(VideoCodec::H264))
    }

    fn record(&self) -> Result<RecordingClock, OutputError> {
        self.outputs.start_recording(RecordingTarget {
            container: Container::FMp4,
            sync_policy: SyncPolicy::Never,
            output: RecordingOutput {
                sink: Box::new(Vec::<u8>::new()),
                journal: None,
            },
        })
    }

    fn go_live(&self) {
        self.outputs
            .start_stream(Some(CONFIGURED), |layout| {
                self.service.start(vec![target()], layout)
            })
            .expect("the stream starts");
    }

    /// Run `action` while frames are fed one at a time, as a capture
    /// delivers them, so that a rate switch it waits for meets a frame.
    fn while_feeding<T>(&self, action: impl FnOnce() -> T) -> T {
        let done = AtomicBool::new(false);
        let fed = AtomicI64::new(0);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                while !done.load(Ordering::SeqCst) {
                    if self.launcher.capture.feed(1) == 1 {
                        fed.fetch_add(1, Ordering::SeqCst);
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
            });
            let result = action();
            done.store(true, Ordering::SeqCst);
            result
        })
    }

    fn modes(&self) -> Vec<RateControlMode> {
        self.launcher
            .encoding
            .switched()
            .into_iter()
            .map(|switched| switched.mode)
            .collect()
    }
}

fn cbr(kbps: u32) -> RateControlMode {
    fake_rate(ProgramRate::Stream {
        max_kbps: Some(kbps),
    })
}

#[test]
fn a_stream_alone_is_lowered_within_its_bitrate_and_raised_back() {
    let rig = Rig::new();
    assert_eq!(rig.outputs.stream_bitrate(), None);
    assert_eq!(
        rig.outputs.set_stream_percent(70, false),
        Err(StreamBitrateError::NotStreaming)
    );
    rig.go_live();
    assert_eq!(
        rig.outputs.stream_bitrate(),
        Some(StreamBitrate {
            configured_kbps: CONFIGURED,
            current_kbps: CONFIGURED,
        })
    );
    let lowered = rig
        .while_feeding(|| rig.outputs.set_stream_percent(70, false))
        .expect("the stream is lowered");
    assert_eq!(lowered.current_kbps, 3_150);
    assert_eq!(rig.modes(), [cbr(3_150)]);
    assert_eq!(rig.outputs.stream_bitrate(), Some(lowered));

    // Asking for more than the configured bitrate gives the configured
    // one, never more.
    let raised = rig
        .while_feeding(|| rig.outputs.set_stream_percent(u8::MAX, false))
        .expect("the stream is raised");
    assert_eq!(raised.current_kbps, CONFIGURED);
    assert_eq!(rig.modes(), [cbr(3_150), cbr(CONFIGURED)]);
    // The same share again switches nothing.
    assert_eq!(rig.outputs.set_stream_percent(100, false), Ok(raised));
    assert_eq!(rig.modes().len(), 2);
    rig.outputs.stop_stream().expect("the stream stops");
}

#[test]
fn without_leave_a_stream_shared_with_a_recording_is_never_lowered() {
    let rig = Rig::new();
    rig.record().expect("the recording starts");
    rig.while_feeding(|| rig.go_live());
    let joined = rig.modes();
    assert_eq!(joined, [cbr(CONFIGURED)], "the stream's own switch");
    for percent in [99, 85, 50, 25, 1, 0] {
        assert_eq!(
            rig.outputs.set_stream_percent(percent, false),
            Err(StreamBitrateError::RecordingShares)
        );
        assert_eq!(
            StreamRateControl::set_stream_percent(&rig.outputs, percent, false),
            Err(StreamBitrateError::RecordingShares.to_string())
        );
    }
    rig.launcher.capture.feed(10);
    assert_eq!(rig.modes(), joined, "the encoder was never switched");
    assert_eq!(
        rig.outputs
            .stream_bitrate()
            .map(|bitrate| bitrate.current_kbps),
        Some(CONFIGURED)
    );
    rig.outputs.stop_stream().expect("the stream stops");
    rig.outputs.stop_recording().expect("the recording stops");
}

#[test]
fn a_recording_that_joins_a_lowered_stream_starts_at_the_configured_bitrate() {
    let rig = Rig::new();
    rig.go_live();
    rig.while_feeding(|| rig.outputs.set_stream_percent(55, false))
        .expect("the stream is lowered");
    assert_eq!(rig.modes(), [cbr(2_475)]);

    rig.while_feeding(|| rig.record())
        .expect("the recording starts");
    // The start waited for the encoder to switch back before the
    // recording was attached: the switch is there as soon as it returns.
    let switched = rig.modes();
    assert_eq!(switched, [cbr(2_475), cbr(CONFIGURED)]);
    assert_eq!(
        rig.outputs
            .stream_bitrate()
            .map(|bitrate| bitrate.current_kbps),
        Some(CONFIGURED)
    );
    rig.launcher.capture.feed(40);
    wait_until("recorded packets", || rig.muxing.len(0) > 0);
    assert_eq!(rig.modes(), switched, "no switch while it records");
    rig.outputs.stop_recording().expect("the recording stops");
    rig.outputs.stop_stream().expect("the stream stops");
}

#[test]
fn with_leave_the_recording_follows_the_lowered_stream() {
    let rig = Rig::new();
    rig.go_live();
    rig.while_feeding(|| rig.outputs.set_stream_percent(85, true))
        .expect("the stream is lowered");
    rig.while_feeding(|| rig.record())
        .expect("the recording starts");
    assert_eq!(
        rig.modes(),
        [cbr(3_825)],
        "no switch back: the user allowed it"
    );
    let lowered = rig
        .while_feeding(|| rig.outputs.set_stream_percent(70, true))
        .expect("lowered with the recording");
    assert_eq!(lowered.current_kbps, 3_150);
    rig.outputs.stop_recording().expect("the recording stops");
    rig.outputs.stop_stream().expect("the stream stops");
}

#[test]
fn a_leave_taken_back_before_a_recording_joins_restores_the_stream_first() {
    let rig = Rig::new();
    rig.go_live();
    rig.while_feeding(|| rig.outputs.set_stream_percent(70, true))
        .expect("the stream is lowered with leave");
    // The same share again, now without leave: nothing switches, but the
    // leave is no longer there for a recording that joins.
    assert_eq!(
        rig.outputs
            .set_stream_percent(70, false)
            .map(|bitrate| bitrate.current_kbps),
        Ok(3_150)
    );
    assert_eq!(rig.modes(), [cbr(3_150)]);
    rig.while_feeding(|| rig.record())
        .expect("the recording starts");
    assert_eq!(rig.modes(), [cbr(3_150), cbr(CONFIGURED)]);
    rig.outputs.stop_recording().expect("the recording stops");
    rig.outputs.stop_stream().expect("the stream stops");
}

#[test]
fn a_new_stream_starts_at_its_configured_bitrate() {
    let rig = Rig::new();
    rig.go_live();
    rig.while_feeding(|| rig.outputs.set_stream_percent(50, false))
        .expect("the stream is lowered");
    rig.outputs.stop_stream().expect("the stream stops");
    assert_eq!(rig.outputs.stream_bitrate(), None);
    rig.go_live();
    assert_eq!(
        rig.outputs.stream_bitrate(),
        Some(StreamBitrate {
            configured_kbps: CONFIGURED,
            current_kbps: CONFIGURED,
        })
    );
    rig.outputs.stop_stream().expect("the stream stops");
}

#[test]
fn an_encoder_that_cannot_switch_keeps_its_bitrate() {
    let mut launcher = FakeLauncher::new(VideoCodec::H264);
    launcher.switches = false;
    let rig = Rig::over(launcher);
    rig.go_live();
    assert_eq!(
        rig.outputs.set_stream_percent(70, false),
        Err(StreamBitrateError::CannotSwitch)
    );
    assert_eq!(rig.modes(), Vec::<RateControlMode>::new());
    rig.outputs.stop_stream().expect("the stream stops");

    let rig = Rig::new();
    rig.launcher
        .encoding
        .refuse_switch
        .store(true, Ordering::SeqCst);
    rig.go_live();
    let refused = rig.while_feeding(|| rig.outputs.set_stream_percent(70, false));
    assert!(
        matches!(refused, Err(StreamBitrateError::Switch(_))),
        "{refused:?}"
    );
    assert_eq!(
        rig.outputs
            .stream_bitrate()
            .map(|bitrate| bitrate.current_kbps),
        Some(CONFIGURED)
    );
    rig.outputs.stop_stream().expect("the stream stops");
}

/// A launcher whose stream bitrate is the one saved now, as the app's
/// is, kept under the limit asked for.
#[derive(Debug)]
struct SavedLauncher {
    inner: FakeLauncher,
    saved_kbps: AtomicU32,
}

impl SavedLauncher {
    fn settled(&self, rate: ProgramRate) -> ProgramRate {
        let saved = self.saved_kbps.load(Ordering::SeqCst);
        match rate {
            ProgramRate::Recording => rate,
            ProgramRate::Stream { max_kbps } => ProgramRate::Stream {
                max_kbps: Some(max_kbps.map_or(saved, |max| max.min(saved))),
            },
        }
    }
}

impl ProgramLauncher for SavedLauncher {
    fn setup(&self) -> Result<String, String> {
        self.inner.setup()
    }

    fn launch(&self, rate: ProgramRate) -> Result<ProgramPipeline, String> {
        self.inner.launch(self.settled(rate))
    }

    fn rate_control(&self, rate: ProgramRate) -> Option<RateControlMode> {
        self.inner.rate_control(self.settled(rate))
    }
}

#[test]
fn a_bitrate_saved_while_live_never_raises_the_running_stream() {
    let launcher = Arc::new(SavedLauncher {
        inner: FakeLauncher::new(VideoCodec::H264),
        saved_kbps: AtomicU32::new(6_000),
    });
    let outputs = ProgramOutputs::new(
        Arc::clone(&launcher) as Arc<dyn ProgramLauncher>,
        Arc::new(KeepingMuxing::default()) as Arc<dyn MuxingPort>,
    );
    let service = streaming(Arc::new(LaneTransport::default()));
    outputs
        .start_stream(None, |layout| service.start(vec![target()], layout))
        .expect("the stream starts");
    launcher.saved_kbps.store(9_000, Ordering::SeqCst);
    assert_eq!(
        outputs.stream_bitrate().map(|rate| rate.configured_kbps),
        Some(6_000)
    );

    let set = |percent| {
        let done = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                while !done.load(Ordering::SeqCst) {
                    launcher.inner.capture.feed(1);
                    std::thread::sleep(Duration::from_millis(5));
                }
            });
            let set = outputs.set_stream_percent(percent, false);
            done.store(true, Ordering::SeqCst);
            set.expect("the bitrate changes").current_kbps
        })
    };
    assert_eq!(set(85), 5_100, "85 % of the bitrate it started at");
    assert_eq!(set(100), 6_000, "back to the bitrate it started at");
    let switched: Vec<RateControlMode> = launcher
        .inner
        .encoding
        .switched()
        .into_iter()
        .map(|switched| switched.mode)
        .collect();
    assert_eq!(switched, [cbr(5_100), cbr(6_000)]);

    // The next stream starts at the saved bitrate.
    outputs.stop_stream().expect("the stream stops");
    outputs
        .start_stream(None, |layout| service.start(vec![target()], layout))
        .expect("the stream starts again");
    assert_eq!(
        outputs.stream_bitrate().map(|rate| rate.configured_kbps),
        Some(9_000)
    );
    outputs.stop_stream().expect("the stream stops");
}

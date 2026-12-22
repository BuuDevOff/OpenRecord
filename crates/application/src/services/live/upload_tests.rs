//! Go Live through the relay, and the upload check before a start, over
//! fake ports, in-memory stores and a fake transport: nothing here opens
//! a socket or measures a real network.

use std::sync::Arc;

use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::Protocol;

use super::relay::UploadService;
use super::*;
use crate::in_memory::{InMemoryCredentialStore, InMemoryDestinationRepository};
use crate::ports::destinations::{CredentialStore, Secret};
use crate::ports::live::upload::{
    CapacitySource, InMemoryUploadSettings, MeterError, UploadMeter, UploadSettings,
    UploadSettingsStore,
};
use crate::ports::live::GoLive;
use crate::ports::muxing::{Container, MuxingPort};
use crate::ports::streaming::{LinkStatus, StreamStatusPort, Track};
use crate::services::destinations::{DestinationDraft, StreamKeyChange};
use crate::services::mux_loop::SyncPolicy;
use crate::services::program_output::fakes::{
    streaming, wait_until, FakeLauncher, KeepingMuxing, LaneTransport,
};
use crate::services::program_output::{ProgramLauncher, ProgramRate, RecordingTarget};
use crate::services::recording::RecordingOutput;
use crate::services::recording_audio::STREAM_BITRATE_KBPS;
use crate::services::streaming::StreamingService;

/// A meter that answers what it was given and counts its calls.
#[derive(Default)]
struct FakeMeter {
    answer: Option<u32>,
    calls: std::sync::atomic::AtomicUsize,
}

impl UploadMeter for FakeMeter {
    fn measure(&self) -> Result<u32, MeterError> {
        self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.answer
            .ok_or_else(|| MeterError("No answer from the test server.".into()))
    }
}

struct Rig {
    launcher: Arc<FakeLauncher>,
    outputs: Arc<ProgramOutputs>,
    destinations: Arc<DestinationService>,
    upload: Arc<UploadService>,
    transport: Arc<LaneTransport>,
    streaming: Arc<StreamingService>,
    live: LiveService,
}

fn rig(launcher: FakeLauncher, transport: LaneTransport, meter: Option<Arc<FakeMeter>>) -> Rig {
    let launcher = Arc::new(launcher);
    let outputs = Arc::new(ProgramOutputs::new(
        Arc::clone(&launcher) as Arc<dyn ProgramLauncher>,
        Arc::new(KeepingMuxing::default()) as Arc<dyn MuxingPort>,
    ));
    let credentials: Arc<dyn CredentialStore> = Arc::new(InMemoryCredentialStore::default());
    let destinations = Arc::new(DestinationService::new(
        Arc::new(InMemoryDestinationRepository::default()),
        Arc::clone(&credentials),
    ));
    let mut upload = UploadService::new(
        Arc::new(InMemoryUploadSettings::default()) as Arc<dyn UploadSettingsStore>,
        credentials,
        Arc::clone(&destinations),
    );
    if let Some(meter) = meter {
        upload = upload.with_meter(meter);
    }
    let upload = Arc::new(upload);
    let transport = Arc::new(transport);
    let streaming = Arc::new(streaming(Arc::clone(&transport)));
    let live = LiveService::new(
        Arc::clone(&outputs),
        Arc::clone(&streaming),
        Arc::clone(&destinations),
    )
    .with_upload(Arc::clone(&upload));
    Rig {
        launcher,
        outputs,
        destinations,
        upload,
        transport,
        streaming,
        live,
    }
}

fn h264() -> Rig {
    rig(
        FakeLauncher::new(VideoCodec::H264),
        LaneTransport::default(),
        None,
    )
}

fn draft(platform: &str, url: Option<&str>) -> DestinationDraft {
    DestinationDraft {
        platform: PlatformId::new(platform),
        channel: "test_channel".into(),
        protocol: Protocol::Rtmp,
        ingest_url: url.map(str::to_owned),
        enabled: true,
    }
}

/// A Twitch channel and a custom server, both on.
fn two_channels(rig: &Rig) -> (DestinationId, DestinationId) {
    let twitch = rig
        .destinations
        .add(&draft("twitch", None), Some(Secret::new("key-one")))
        .unwrap();
    let custom = rig
        .destinations
        .add(
            &draft("custom", Some("rtmp://127.0.0.1/own")),
            Some(Secret::new("key-two")),
        )
        .unwrap();
    (twitch, custom)
}

fn set_relay(rig: &Rig) {
    rig.upload
        .set_relay(
            "rtmp://127.0.0.1/relay",
            true,
            StreamKeyChange::Replace(Secret::new("relay-key")),
        )
        .unwrap();
}

fn status_of(rig: &Rig, id: DestinationId) -> LinkStatus {
    rig.streaming
        .statuses()
        .into_iter()
        .find(|status| status.destination == id)
        .map(|status| status.status)
        .expect("the destination has a status")
}

fn recording() -> RecordingTarget {
    RecordingTarget {
        container: Container::FMp4,
        sync_policy: SyncPolicy::Never,
        output: RecordingOutput {
            sink: Box::new(Vec::<u8>::new()),
            journal: None,
        },
    }
}

#[test]
fn without_an_upload_service_nothing_is_checked() {
    let launcher = Arc::new(FakeLauncher::new(VideoCodec::H264));
    let outputs = Arc::new(ProgramOutputs::new(
        Arc::clone(&launcher) as Arc<dyn ProgramLauncher>,
        Arc::new(KeepingMuxing::default()) as Arc<dyn MuxingPort>,
    ));
    let live = LiveService::new(
        outputs,
        Arc::new(streaming(Arc::new(LaneTransport::default()))),
        Arc::new(DestinationService::new(
            Arc::new(InMemoryDestinationRepository::default()),
            Arc::new(InMemoryCredentialStore::default()),
        )),
    );
    assert_eq!(
        live.upload_check(),
        UploadCheck::Unknown {
            need: None,
            capacity: None
        }
    );
    assert_eq!(live.upload_estimate(), None);
}

#[test]
fn the_check_sums_every_channel_and_warns_past_the_entered_upload_less_its_margin() {
    let rig = h264();
    two_channels(&rig);
    // No upload known: nothing to compare.
    assert!(matches!(
        rig.live.upload_check(),
        UploadCheck::Unknown {
            need: Some(_),
            capacity: None
        }
    ));
    // Twitch documents 6000 kb/s: the stream would encode at it, and
    // each channel uploads its own copy of the video and the assumed
    // streaming mix.
    let estimate = rig.live.upload_estimate().expect("an estimate");
    let per_channel = 6_000 + STREAM_BITRATE_KBPS;
    assert_eq!(estimate.need.media_kbps, 2 * per_channel);
    assert_eq!(estimate.need.overhead_kbps, 2 * 247);
    assert_eq!(estimate.need.connections, 2);
    assert_eq!(estimate.need.fan_out, FanOut::Direct);
    assert!(estimate.need.audio_assumed);
    assert_eq!(estimate.encodes[0].track, Track::Video);
    assert_eq!(estimate.encodes[0].connections, 2);

    rig.upload.set_upload(Some(10_000)).unwrap();
    let check = rig.live.upload_check();
    let warning = check.warning().expect("a warning");
    assert!(warning.exceeds_capacity());
    assert_eq!(warning.capacity.source, CapacitySource::Entered);
    assert_eq!(warning.usable_kbps, 7_500);
    let sentence = warning.to_string();
    assert!(sentence.contains("2 channels"), "{sentence}");
    assert!(!sentence.contains("127.0.0.1"), "{sentence}");
    assert!(!sentence.contains("key"), "{sentence}");

    // 12 814 kb/s fits 20 000 less a quarter.
    rig.upload.set_upload(Some(20_000)).unwrap();
    assert!(matches!(rig.live.upload_check(), UploadCheck::Fits { .. }));
    // Checking started nothing.
    assert_eq!(rig.launcher.launches(), Vec::<ProgramRate>::new());
    assert_eq!(rig.live.status(), LiveStatus::Ready { problem: None });
}

#[test]
fn a_bitrate_chosen_for_a_channel_is_the_one_estimated() {
    use openrecord_domain::canvas::CanvasSet;
    use openrecord_domain::stream::profile::DestinationProfile;

    let rig = h264();
    let (_, custom) = two_channels(&rig);
    let profile = DestinationProfile {
        video_kbps: Some(3_000),
        ..DestinationProfile::default()
    };
    rig.destinations
        .set_profile(custom, &profile, &CanvasSet::standard())
        .unwrap();
    // One encoder for both here: the lowest bitrate of the two.
    let estimate = rig.live.upload_estimate().expect("an estimate");
    assert_eq!(estimate.need.media_kbps, 2 * (3_000 + STREAM_BITRATE_KBPS));
}

#[test]
fn an_encoder_that_cannot_switch_its_rate_is_estimated_at_the_one_it_starts_at() {
    // As the software encoder: 1000 kb/s at most, said before it opens.
    let software = FakeLauncher::that_never_switches(Some(1_000));
    let rig = rig(software, LaneTransport::default(), None);
    two_channels(&rig);
    let estimate = rig.live.upload_estimate().expect("an estimate");
    assert_eq!(estimate.need.media_kbps, 2 * (1_000 + STREAM_BITRATE_KBPS));
    rig.upload.set_upload(Some(2_000)).unwrap();
    let check = rig.live.upload_check();
    assert!(check.warning().is_some(), "{check:?}");
    // A bitrate chosen above it is a limit there, not what is sent.
    assert_eq!(rig.outputs.own_encode_kbps(6_000), 1_000);
    assert_eq!(rig.outputs.own_encode_kbps(700), 700);
    assert_eq!(rig.launcher.launches(), Vec::<ProgramRate>::new());

    // One that says nothing leaves the estimate unknown.
    let silent = FakeLauncher::that_never_switches(None);
    let rig = self::rig(silent, LaneTransport::default(), None);
    two_channels(&rig);
    assert_eq!(rig.live.upload_estimate(), None);
    // One that switches streams the bitrate chosen, whatever it is.
    assert_eq!(h264().outputs.own_encode_kbps(9_000), 9_000);
}

#[test]
fn a_channel_switched_off_is_not_counted() {
    let rig = h264();
    let (_, custom) = two_channels(&rig);
    rig.destinations.set_enabled(custom, false).unwrap();
    let estimate = rig.live.upload_estimate().unwrap();
    assert_eq!(estimate.need.connections, 1);
    assert_eq!(estimate.need.media_kbps, 6_000 + STREAM_BITRATE_KBPS);
}

#[test]
fn a_measured_upload_lower_than_the_entered_one_warns() {
    let meter = Arc::new(FakeMeter {
        answer: Some(15_000),
        ..FakeMeter::default()
    });
    let rig = rig(
        FakeLauncher::new(VideoCodec::H264),
        LaneTransport::default(),
        Some(Arc::clone(&meter)),
    );
    // No channel on: nothing to send, so nothing is measured.
    rig.upload.set_upload(Some(100_000)).unwrap();
    assert!(matches!(
        rig.live.upload_check(),
        UploadCheck::Unknown { .. }
    ));
    assert_eq!(meter.calls.load(std::sync::atomic::Ordering::SeqCst), 0);

    two_channels(&rig);
    let check = rig.live.upload_check();
    let warning = check.warning().expect("a warning");
    assert_eq!(warning.capacity.kbps, 15_000);
    assert_eq!(warning.capacity.source, CapacitySource::Measured);
    assert!(!warning.exceeds_capacity());
    assert_eq!(meter.calls.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[test]
fn a_running_recording_gives_the_codec_and_the_tracks() {
    // AV1: only the custom server would take it, so only it counts.
    let rig = rig(
        FakeLauncher::new(VideoCodec::Av1),
        LaneTransport::default(),
        None,
    );
    let (_, custom) = two_channels(&rig);
    rig.outputs
        .start_recording(recording())
        .expect("the recording starts");
    let estimate = rig.live.upload_estimate().unwrap();
    assert!(!estimate.need.audio_assumed);
    assert_eq!(estimate.connections.len(), 1);
    assert_eq!(estimate.connections[0].sender.destination, custom);
    // The fake pipeline has no sound: the video alone.
    assert_eq!(estimate.need.media_kbps, 6_000);
    rig.outputs.stop_recording().unwrap();
}

#[test]
fn a_relay_takes_the_stream_once_instead_of_every_channel() {
    let rig = h264();
    let (twitch, custom) = two_channels(&rig);
    set_relay(&rig);

    let estimate = rig.live.upload_estimate().unwrap();
    assert_eq!(estimate.need.fan_out, FanOut::Relay);
    assert_eq!(estimate.need.connections, 1);
    assert_eq!(estimate.need.media_kbps, 6_000 + STREAM_BITRATE_KBPS);
    assert_eq!(
        estimate.connections[0].sender.destination,
        RELAY_DESTINATION
    );

    assert_eq!(rig.live.start(), Ok(1));
    assert_eq!(rig.live.status(), LiveStatus::Live { destinations: 1 });
    // The relay forwards to Twitch: its documented limit still caps the
    // stream.
    assert_eq!(
        rig.launcher.launches(),
        [ProgramRate::Stream {
            max_kbps: Some(6_000)
        }]
    );
    wait_until("the relay to go live", || {
        matches!(status_of(&rig, RELAY_DESTINATION), LinkStatus::Live { .. })
    });
    assert_eq!(rig.launcher.capture.feed(5), 5);
    wait_until("5 frames on the relay", || {
        rig.transport.received(RELAY_DESTINATION.get()).len() == 5
    });
    assert_eq!(rig.transport.connects(RELAY_DESTINATION.get()), 1);
    assert_eq!(rig.transport.connects(twitch.get()), 0, "no direct send");
    assert_eq!(rig.transport.connects(custom.get()), 0, "no direct send");
    assert_eq!(rig.live.stop(), Ok(()));

    // Off again: the channels are streamed to directly.
    rig.upload.set_relay_enabled(false).unwrap();
    assert_eq!(rig.live.start(), Ok(2));
    assert_eq!(rig.live.stop(), Ok(()));
}

#[test]
fn a_relay_goes_live_with_no_channel_on() {
    let rig = h264();
    set_relay(&rig);
    assert_eq!(rig.live.start(), Ok(1));
    // Nothing documents a limit: the launcher's own stream rate.
    assert_eq!(
        rig.launcher.launches(),
        [ProgramRate::Stream { max_kbps: None }]
    );
    assert_eq!(rig.live.stop(), Ok(()));
}

#[test]
fn a_relay_takes_only_a_codec_every_channel_it_forwards_to_takes() {
    let rig = rig(
        FakeLauncher::new(VideoCodec::Av1),
        LaneTransport::default(),
        None,
    );
    two_channels(&rig);
    set_relay(&rig);
    assert_eq!(rig.live.start(), Ok(1));
    assert_eq!(
        status_of(&rig, RELAY_DESTINATION),
        LinkStatus::Failed {
            reason: StreamFailure::UnsupportedCodec
        }
    );
    assert_eq!(rig.transport.connects(RELAY_DESTINATION.get()), 0);
    assert_eq!(rig.live.stop(), Ok(()));

    // Forwarding to no channel, the relay is a custom server: AV1 goes.
    let rig = rig_av1_relay_alone();
    assert_eq!(rig.live.start(), Ok(1));
    wait_until("the relay to go live", || {
        matches!(status_of(&rig, RELAY_DESTINATION), LinkStatus::Live { .. })
    });
    assert_eq!(rig.live.stop(), Ok(()));
}

fn rig_av1_relay_alone() -> Rig {
    let rig = rig(
        FakeLauncher::new(VideoCodec::Av1),
        LaneTransport::default(),
        None,
    );
    set_relay(&rig);
    rig
}

#[test]
fn a_failed_relay_is_retried_with_its_settings_read_again() {
    let transport = LaneTransport {
        refusing: [RELAY_DESTINATION.get()].into_iter().collect(),
        ..LaneTransport::default()
    };
    let rig = rig(FakeLauncher::new(VideoCodec::H264), transport, None);
    set_relay(&rig);
    assert_eq!(rig.live.start(), Ok(1));
    wait_until("the relay to fail", || {
        matches!(
            status_of(&rig, RELAY_DESTINATION),
            LinkStatus::Failed { .. }
        )
    });
    let connects = rig.transport.connects(RELAY_DESTINATION.get());
    assert!(connects >= 1);
    assert_eq!(rig.live.retry(RELAY_DESTINATION), Ok(()));
    wait_until("the retry to connect again", || {
        rig.transport.connects(RELAY_DESTINATION.get()) > connects
    });
    assert_eq!(rig.live.stop(), Ok(()));
}

#[test]
fn unreadable_relay_settings_refuse_go_live_without_naming_anything() {
    struct Broken;
    impl UploadSettingsStore for Broken {
        fn load(&self) -> Result<UploadSettings, crate::errors::ApplicationError> {
            Err(crate::errors::ApplicationError::Adapter(
                "C:/Users/someone/upload.json is locked".into(),
            ))
        }
        fn save(&self, _: &UploadSettings) -> Result<(), crate::errors::ApplicationError> {
            unreachable!("nothing saves here")
        }
    }
    let base = h264();
    two_channels(&base);
    let upload = Arc::new(UploadService::new(
        Arc::new(Broken),
        Arc::new(InMemoryCredentialStore::default()),
        Arc::clone(&base.destinations),
    ));
    let live = LiveService::new(
        Arc::clone(&base.outputs),
        Arc::clone(&base.streaming),
        Arc::clone(&base.destinations),
    )
    .with_upload(upload);
    assert_eq!(
        live.start(),
        Err(LiveError::Failed(RELAY_UNREADABLE.to_owned()))
    );
    assert_eq!(base.launcher.launches(), Vec::<ProgramRate>::new());
    assert_eq!(live.upload_estimate(), None);
    assert!(matches!(live.upload_check(), UploadCheck::Unknown { .. }));
}

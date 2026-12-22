//! Go Live and the platforms' terms on streaming elsewhere at the same
//! time, and the titles set at a start (ADR-0190), over fake ports,
//! in-memory stores and a fake transport: nothing here opens a socket.

use std::sync::{Arc, Mutex};

use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::metadata::StreamMetadata;
use openrecord_domain::stream::Protocol;

use super::relay::UploadService;
use super::*;
use crate::in_memory::{InMemoryCredentialStore, InMemoryDestinationRepository};
use crate::ports::destinations::metadata::{MetadataError, ProviderMetadata};
use crate::ports::destinations::{CredentialStore, Secret};
use crate::ports::live::upload::{InMemoryUploadSettings, UploadSettingsStore};
use crate::ports::live::GoLive;
use crate::ports::muxing::MuxingPort;
use crate::services::destinations::{DestinationDraft, StreamKeyChange};
use crate::services::program_output::fakes::{
    streaming, FakeLauncher, KeepingMuxing, LaneTransport,
};
use crate::services::program_output::{ProgramLauncher, ProgramRate};

/// Twitch must be streamed to alone; every other platform allowed. A
/// stand-in for terms the owner would have read, never the catalog.
fn twitch_alone(platform: &PlatformId) -> SimultaneousStreams {
    if platform.as_str() == "twitch" {
        SimultaneousStreams::Alone
    } else {
        SimultaneousStreams::Allowed
    }
}

/// Records each call with the number of pipeline launches made before
/// it, and answers with `answer`.
struct FakeProvider {
    launcher: Arc<FakeLauncher>,
    calls: Mutex<Vec<(DestinationId, usize)>>,
    answer: Result<(), MetadataError>,
}

impl ProviderMetadata for FakeProvider {
    fn apply(
        &self,
        destination: DestinationId,
        _platform: &PlatformId,
        _metadata: &StreamMetadata,
    ) -> Result<(), MetadataError> {
        let launches = self.launcher.launches().len();
        self.calls.lock().unwrap().push((destination, launches));
        self.answer
    }
}

struct Rig {
    launcher: Arc<FakeLauncher>,
    destinations: Arc<DestinationService>,
    upload: Arc<UploadService>,
    live: LiveService,
}

fn rig(policy: SimultaneousPolicy) -> Rig {
    let launcher = Arc::new(FakeLauncher::new(VideoCodec::H264));
    let outputs = Arc::new(ProgramOutputs::new(
        Arc::clone(&launcher) as Arc<dyn ProgramLauncher>,
        Arc::new(KeepingMuxing::default()) as Arc<dyn MuxingPort>,
    ));
    let credentials: Arc<dyn CredentialStore> = Arc::new(InMemoryCredentialStore::default());
    let destinations = Arc::new(DestinationService::new(
        Arc::new(InMemoryDestinationRepository::default()),
        Arc::clone(&credentials),
    ));
    let upload = Arc::new(UploadService::new(
        Arc::new(InMemoryUploadSettings::default()) as Arc<dyn UploadSettingsStore>,
        credentials,
        Arc::clone(&destinations),
    ));
    let live = LiveService::new(
        outputs,
        Arc::new(streaming(Arc::new(LaneTransport::default()))),
        Arc::clone(&destinations),
    )
    .with_upload(Arc::clone(&upload))
    .with_simultaneous_policy(policy);
    Rig {
        launcher,
        destinations,
        upload,
        live,
    }
}

fn add(rig: &Rig, platform: &str, url: Option<&str>) -> DestinationId {
    add_to(&rig.destinations, platform, url)
}

fn add_to(destinations: &DestinationService, platform: &str, url: Option<&str>) -> DestinationId {
    destinations
        .add(
            &DestinationDraft {
                platform: PlatformId::new(platform),
                channel: "test_channel".into(),
                protocol: Protocol::Rtmp,
                ingest_url: url.map(str::to_owned),
                enabled: true,
            },
            Some(Secret::new("key")),
        )
        .unwrap()
}

const REFUSAL: &str =
    "Twitch does not allow streaming anywhere else at the same time: turn off the other channels.";

#[test]
fn a_platform_streamed_alone_refuses_a_start_with_another_channel_before_anything_opens() {
    let rig = rig(twitch_alone);
    add(&rig, "twitch", None);
    let custom = add(&rig, "custom", Some("rtmp://127.0.0.1/own"));

    assert_eq!(rig.live.start(), Err(LiveError::Failed(REFUSAL.to_owned())));
    assert_eq!(rig.launcher.launches(), Vec::<ProgramRate>::new());
    assert_eq!(
        rig.live.status(),
        LiveStatus::Ready {
            problem: Some(format!("Could not go live: {REFUSAL}"))
        }
    );

    // Alone, it goes live.
    rig.destinations.set_enabled(custom, false).unwrap();
    assert_eq!(rig.live.start(), Ok(1));
    rig.live.stop().unwrap();
}

#[test]
fn a_channel_that_cannot_resolve_still_counts_against_the_terms() {
    let rig = rig(twitch_alone);
    add(&rig, "twitch", None);
    // Without its stream key, the YouTube channel cannot resolve now; but a retry after
    // the key is pasted again could bring it in, so the start is refused.
    let youtube = add(&rig, "youtube", Some("rtmp://127.0.0.1/yt"));
    rig.destinations
        .update(
            youtube,
            &DestinationDraft {
                platform: PlatformId::new("youtube"),
                channel: "test_channel".into(),
                protocol: Protocol::Rtmp,
                ingest_url: Some("rtmp://127.0.0.1/yt".into()),
                enabled: true,
            },
            StreamKeyChange::Remove,
        )
        .unwrap();
    assert!(rig.destinations.resolve_publish_target(youtube).is_err());
    assert_eq!(rig.live.start(), Err(LiveError::Failed(REFUSAL.to_owned())));
}

#[test]
fn the_relay_does_not_get_around_the_terms() {
    let rig = rig(twitch_alone);
    add(&rig, "twitch", None);
    add(&rig, "custom", Some("rtmp://127.0.0.1/own"));
    rig.upload
        .set_relay(
            "rtmp://127.0.0.1/relay",
            true,
            StreamKeyChange::Replace(Secret::new("relay-key")),
        )
        .unwrap();
    assert_eq!(rig.live.start(), Err(LiveError::Failed(REFUSAL.to_owned())));
    assert_eq!(rig.launcher.launches(), Vec::<ProgramRate>::new());
}

#[test]
fn the_shipped_terms_refuse_no_pair_of_channels() {
    let rig = rig(simultaneous_streams);
    add(&rig, "twitch", None);
    add(&rig, "custom", Some("rtmp://127.0.0.1/own"));
    assert_eq!(rig.live.start(), Ok(2));
    rig.live.stop().unwrap();
}

#[test]
fn titles_are_set_before_the_pipeline_opens_and_a_failure_does_not_stop_the_stream() {
    for answer in [Ok(()), Err(MetadataError::SignInExpired)] {
        let rig = rig(simultaneous_streams);
        let twitch = add(&rig, "twitch", None);
        let custom = add(&rig, "custom", Some("rtmp://127.0.0.1/own"));
        rig.destinations
            .set_metadata(twitch, &StreamMetadata::new("Night run", "509658").unwrap())
            .unwrap();
        rig.destinations
            .set_metadata(custom, &StreamMetadata::new("No API", "").unwrap())
            .unwrap();
        let provider = Arc::new(FakeProvider {
            launcher: Arc::clone(&rig.launcher),
            calls: Mutex::default(),
            answer,
        });
        let publisher = Arc::new(MetadataPublisher::new(
            Arc::clone(&rig.destinations),
            Arc::clone(&provider) as Arc<dyn ProviderMetadata>,
        ));
        let live = rig.live.with_metadata(publisher);
        assert_eq!(live.metadata_outcomes(), Vec::new());

        assert_eq!(live.start(), Ok(2));

        // Twitch reached the port before the pipeline launched; the custom
        // server has no API and was not sent.
        assert_eq!(*provider.calls.lock().unwrap(), vec![(twitch, 0)]);
        assert_eq!(
            live.metadata_outcomes(),
            vec![(twitch, answer), (custom, Err(MetadataError::NoApi))]
        );
        live.stop().unwrap();
    }
}

#[test]
fn a_refused_start_sends_no_title_and_forgets_the_last_outcomes() {
    let rig = rig(twitch_alone);
    let twitch = add(&rig, "twitch", None);
    rig.destinations
        .set_metadata(twitch, &StreamMetadata::new("Night run", "").unwrap())
        .unwrap();
    let provider = Arc::new(FakeProvider {
        launcher: Arc::clone(&rig.launcher),
        calls: Mutex::default(),
        answer: Ok(()),
    });
    let live = rig.live.with_metadata(Arc::new(MetadataPublisher::new(
        Arc::clone(&rig.destinations),
        Arc::clone(&provider) as Arc<dyn ProviderMetadata>,
    )));
    assert_eq!(live.start(), Ok(1));
    assert_eq!(live.metadata_outcomes(), vec![(twitch, Ok(()))]);
    live.stop().unwrap();

    add_to(&rig.destinations, "custom", Some("rtmp://127.0.0.1/own"));
    assert_eq!(live.start(), Err(LiveError::Failed(REFUSAL.to_owned())));
    assert_eq!(provider.calls.lock().unwrap().len(), 1, "no second call");
    assert_eq!(live.metadata_outcomes(), Vec::new());
}

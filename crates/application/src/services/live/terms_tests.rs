//! Go Live and the platforms' rules on streaming elsewhere at the same
//! time, and the titles set at a start (ADR-0190, ADR-0341), over fake
//! ports,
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
use crate::services::program_output::ProgramLauncher;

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

fn rig() -> Rig {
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
    .with_upload(Arc::clone(&upload));
    Rig {
        launcher,
        destinations,
        upload,
        live,
    }
}

fn add(rig: &Rig, platform: &str, url: Option<&str>) -> DestinationId {
    rig.destinations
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

/// Douyu forbids streaming to a competing platform, Twitch sets
/// conditions and Facebook's rule is not known: the user is told, and
/// goes live all the same (ADR-0341).
#[test]
fn no_rule_of_a_platform_stops_a_start() {
    let rig = rig();
    add(&rig, "twitch", None);
    add(&rig, "douyu", Some("rtmp://127.0.0.1/douyu"));
    add(&rig, "facebook", Some("rtmp://127.0.0.1/fb"));
    assert_eq!(rig.live.start(), Ok(3));
    rig.live.stop().unwrap();
}

#[test]
fn no_rule_of_a_platform_stops_a_start_through_the_relay() {
    let rig = rig();
    add(&rig, "twitch", None);
    add(&rig, "douyu", Some("rtmp://127.0.0.1/douyu"));
    rig.upload
        .set_relay(
            "rtmp://127.0.0.1/relay",
            true,
            StreamKeyChange::Replace(Secret::new("relay-key")),
        )
        .unwrap();
    assert_eq!(rig.live.start(), Ok(1), "one connection, to the relay");
    rig.live.stop().unwrap();
}

#[test]
fn titles_are_set_before_the_pipeline_opens_and_a_failure_does_not_stop_the_stream() {
    for answer in [Ok(()), Err(MetadataError::SignInExpired)] {
        let rig = rig();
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
fn a_start_forgets_the_last_outcomes() {
    let rig = rig();
    let twitch = add(&rig, "twitch", None);
    let destinations = Arc::clone(&rig.destinations);
    destinations
        .set_metadata(twitch, &StreamMetadata::new("Night run", "").unwrap())
        .unwrap();
    let provider = Arc::new(FakeProvider {
        launcher: Arc::clone(&rig.launcher),
        calls: Mutex::default(),
        answer: Ok(()),
    });
    let live = rig.live.with_metadata(Arc::new(MetadataPublisher::new(
        Arc::clone(&destinations),
        Arc::clone(&provider) as Arc<dyn ProviderMetadata>,
    )));
    assert_eq!(live.start(), Ok(1));
    assert_eq!(live.metadata_outcomes(), vec![(twitch, Ok(()))]);
    live.stop().unwrap();

    destinations
        .set_metadata(twitch, &StreamMetadata::default())
        .unwrap();
    assert_eq!(live.start(), Ok(1));
    assert_eq!(provider.calls.lock().unwrap().len(), 1, "no second call");
    assert_eq!(live.metadata_outcomes(), Vec::new());
    live.stop().unwrap();
}

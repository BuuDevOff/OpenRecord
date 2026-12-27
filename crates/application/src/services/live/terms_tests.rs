//! Go Live and the platforms' rules on streaming elsewhere at the same
//! time, and the titles set once a stream runs (ADR-0190, ADR-0341,
//! ADR-0348), over fake ports, in-memory stores and a fake transport: nothing here opens a socket.

use std::sync::{Arc, Mutex};

use crossbeam_channel::Receiver;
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
use crate::services::destinations::{DestinationDraft, StreamKeyChange, UnsetTitle};
use crate::services::program_output::fakes::{
    streaming, wait_until, FakeLauncher, KeepingMuxing, LaneTransport,
};
use crate::services::program_output::{ProgramLauncher, ProgramPipeline, ProgramRate};

/// Records each call with the number of pipeline launches made before
/// it, and answers with `answer`, once `holds` lets it when it is held.
struct FakeProvider {
    launcher: Arc<FakeLauncher>,
    calls: Mutex<Vec<(DestinationId, usize)>>,
    answer: Result<(), MetadataError>,
    /// Each call waits for a word from here, when set.
    holds: Option<Receiver<()>>,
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
        if let Some(holds) = &self.holds {
            holds
                .recv_timeout(Duration::from_secs(60))
                .expect("the test lets the platform answer");
        }
        self.answer
    }
}

/// A platform of `rig` that answers `answer`, held by `holds` if any.
fn provider(
    rig: &Rig,
    answer: Result<(), MetadataError>,
    holds: Option<Receiver<()>>,
) -> Arc<FakeProvider> {
    Arc::new(FakeProvider {
        launcher: Arc::clone(&rig.launcher),
        calls: Mutex::default(),
        answer,
        holds,
    })
}

/// A publisher of the titles of `rig` through `provider`, and the
/// channels it tells the user of.
fn publisher(
    rig: &Rig,
    provider: &Arc<FakeProvider>,
) -> (Arc<MetadataPublisher>, Arc<Mutex<Vec<UnsetTitle>>>) {
    let told: Arc<Mutex<Vec<UnsetTitle>>> = Arc::default();
    let hook = Arc::clone(&told);
    let publisher = MetadataPublisher::new(
        Arc::clone(&rig.destinations),
        Arc::clone(provider) as Arc<dyn ProviderMetadata>,
    )
    .when_failed(Arc::new(move |unset| hook.lock().unwrap().push(unset)));
    (Arc::new(publisher), told)
}

fn title(rig: &Rig, destination: DestinationId, title: &str) {
    rig.destinations
        .set_metadata(destination, &StreamMetadata::new(title, "").unwrap())
        .unwrap();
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
fn titles_are_set_once_the_stream_runs_and_a_failure_does_not_stop_it() {
    for answer in [Ok(()), Err(MetadataError::SignInExpired)] {
        let rig = rig();
        let twitch = add(&rig, "twitch", None);
        let custom = add(&rig, "custom", Some("rtmp://127.0.0.1/own"));
        title(&rig, twitch, "Night run");
        title(&rig, custom, "No API");
        let provider = provider(&rig, answer, None);
        let (publisher, told) = publisher(&rig, &provider);
        let live = rig.live.with_metadata(publisher);
        assert_eq!(live.metadata_outcomes(), Vec::new());

        assert_eq!(live.start(), Ok(2));
        wait_until("both titles", || live.metadata_outcomes().len() == 2);

        // Twitch was asked after the pipeline launched; the custom server
        // has no API and was not sent.
        assert_eq!(*provider.calls.lock().unwrap(), vec![(twitch, 1)]);
        assert_eq!(
            live.metadata_outcomes(),
            vec![(twitch, answer), (custom, Err(MetadataError::NoApi))]
        );
        // The channel is named; one without an API is not told.
        let unset = answer.err().map(|error| UnsetTitle {
            channel: "test_channel".into(),
            platform: PlatformId::new("twitch"),
            error,
        });
        assert_eq!(*told.lock().unwrap(), Vec::from_iter(unset));
        assert!(matches!(live.status(), LiveStatus::Live { .. }));
        live.stop().unwrap();
    }
}

/// The platform does not answer until the test lets it: the stream is
/// live before.
#[test]
fn a_slow_platform_does_not_hold_the_stream() {
    let rig = rig();
    let twitch = add(&rig, "twitch", None);
    title(&rig, twitch, "Night run");
    let (answer, holds) = crossbeam_channel::unbounded();
    let provider = provider(&rig, Ok(()), Some(holds));
    let (publisher, _) = publisher(&rig, &provider);
    let live = rig.live.with_metadata(publisher);

    assert_eq!(live.start(), Ok(1));
    assert_eq!(live.status(), LiveStatus::Live { destinations: 1 });
    wait_until("the request", || !provider.calls.lock().unwrap().is_empty());
    assert_eq!(live.metadata_outcomes(), Vec::new(), "no answer yet");

    answer.send(()).unwrap();
    wait_until("the answer", || !live.metadata_outcomes().is_empty());
    assert_eq!(live.metadata_outcomes(), vec![(twitch, Ok(()))]);
    live.stop().unwrap();
}

/// A program whose encoder does not open.
struct NoEncoder;

impl ProgramLauncher for NoEncoder {
    fn setup(&self) -> Result<String, String> {
        Ok("Test pattern.".into())
    }

    fn launch(&self, _: ProgramRate) -> Result<ProgramPipeline, String> {
        Err("The encoder did not open.".into())
    }
}

#[test]
fn a_start_that_fails_sets_no_title() {
    let rig = rig();
    let twitch = add(&rig, "twitch", None);
    title(&rig, twitch, "Night run");
    let provider = provider(&rig, Err(MetadataError::Refused), None);
    let (publisher, told) = publisher(&rig, &provider);
    let failing = LiveService::new(
        Arc::new(ProgramOutputs::new(
            Arc::new(NoEncoder),
            Arc::new(KeepingMuxing::default()) as Arc<dyn MuxingPort>,
        )),
        Arc::new(streaming(Arc::new(LaneTransport::default()))),
        Arc::clone(&rig.destinations),
    )
    .with_metadata(Arc::clone(&publisher));
    assert_eq!(
        failing.start(),
        Err(LiveError::Failed("The encoder did not open.".into()))
    );

    // The next stream's title goes through the same publisher: once it is
    // answered, the failed start would have sent its own.
    let live = rig.live.with_metadata(publisher);
    assert_eq!(live.start(), Ok(1));
    wait_until("the title", || !live.metadata_outcomes().is_empty());
    assert_eq!(*provider.calls.lock().unwrap(), vec![(twitch, 1)]);
    wait_until("the notice", || told.lock().unwrap().len() == 1);
    assert_eq!(failing.metadata_outcomes(), Vec::new());
    live.stop().unwrap();
}

/// The first platform answers after the stream was stopped: the next
/// channel's title is not sent, and nothing says that the stream goes on.
/// The titles of the stream started meanwhile come after.
#[test]
fn a_stream_that_was_stopped_sends_no_further_title() {
    let rig = rig();
    let twitch = add(&rig, "twitch", None);
    let other = add(&rig, "twitch", None);
    title(&rig, twitch, "First");
    title(&rig, other, "First");
    let (answer, holds) = crossbeam_channel::unbounded();
    let provider = provider(&rig, Err(MetadataError::Unreachable), Some(holds));
    let (publisher, told) = publisher(&rig, &provider);
    let live = rig.live.with_metadata(publisher);
    let asked = || provider.calls.lock().unwrap().len();

    assert_eq!(live.start(), Ok(2));
    wait_until("the first request", || asked() == 1);
    live.stop().unwrap();
    assert_eq!(live.start(), Ok(2));
    assert_eq!(asked(), 1, "the second stream waits for its turn");
    for _ in 0..3 {
        answer.send(()).unwrap();
    }
    wait_until("the second stream's titles", || {
        live.metadata_outcomes().len() == 2
    });
    let asked: Vec<_> = provider
        .calls
        .lock()
        .unwrap()
        .iter()
        .map(|(channel, _)| *channel)
        .collect();
    assert_eq!(asked, [twitch, twitch, other]);
    wait_until("the notices", || told.lock().unwrap().len() == 2);
    live.stop().unwrap();
}

#[test]
fn a_start_forgets_the_last_outcomes() {
    let rig = rig();
    let twitch = add(&rig, "twitch", None);
    let destinations = Arc::clone(&rig.destinations);
    title(&rig, twitch, "Night run");
    let provider = provider(&rig, Ok(()), None);
    let (publisher, _) = publisher(&rig, &provider);
    let live = rig.live.with_metadata(publisher);
    assert_eq!(live.start(), Ok(1));
    wait_until("the title", || !live.metadata_outcomes().is_empty());
    assert_eq!(live.metadata_outcomes(), vec![(twitch, Ok(()))]);
    live.stop().unwrap();

    destinations
        .set_metadata(twitch, &StreamMetadata::default())
        .unwrap();
    assert_eq!(live.start(), Ok(1));
    assert_eq!(live.metadata_outcomes(), Vec::new());
    assert_eq!(provider.calls.lock().unwrap().len(), 1, "no second call");
    live.stop().unwrap();
}

/// Eight hours on air: a title changed in the middle is set again on that
/// channel alone, and only while the stream reaches it.
#[test]
fn a_title_changed_while_live_is_set_again_on_its_channel_alone() {
    let rig = rig();
    let first = add(&rig, "twitch", None);
    let second = add(&rig, "twitch", None);
    title(&rig, first, "Evening");
    title(&rig, second, "Evening");
    let provider = provider(&rig, Ok(()), None);
    let (publisher, _) = publisher(&rig, &provider);
    let destinations = Arc::clone(&rig.destinations);
    let live = rig.live.with_metadata(publisher);
    let asked = || -> Vec<DestinationId> {
        let calls = provider.calls.lock().unwrap();
        calls.iter().map(|(channel, _)| *channel).collect()
    };
    let save = |channel, title: &str| {
        destinations
            .set_metadata(channel, &StreamMetadata::new(title, "").unwrap())
            .unwrap();
    };
    assert_eq!(live.set_title(second), Err(LiveError::NotLive));
    assert_eq!(live.start(), Ok(2));
    wait_until("both titles", || live.metadata_outcomes().len() == 2);

    save(second, "Night");
    assert_eq!(live.set_title(second), Ok(()));
    wait_until("the new title", || asked().len() == 3);
    assert_eq!(asked(), [first, second, second]);
    // One line per channel, however often its title changes.
    wait_until("its answer", || live.metadata_outcomes().len() == 2);

    // Off, it is not on the air: its title waits until it is back.
    destinations.set_enabled(second, false).unwrap();
    live.stop_destination(second).unwrap();
    save(second, "Late");
    destinations.set_enabled(second, true).unwrap();
    live.start_destination(second).unwrap();
    wait_until("the title of the channel started again", || {
        asked().len() == 4
    });

    // A channel added since is not part of this stream.
    let late = destinations
        .add(
            &DestinationDraft {
                platform: PlatformId::new("twitch"),
                channel: "late".into(),
                protocol: Protocol::Rtmp,
                ingest_url: None,
                enabled: true,
            },
            Some(Secret::new("key")),
        )
        .unwrap();
    save(late, "Too early");
    assert_eq!(
        live.set_title(late),
        Err(LiveError::Failed(NOT_IN_STREAM.to_owned()))
    );
    live.stop().unwrap();
    assert_eq!(asked(), [first, second, second, second]);
}

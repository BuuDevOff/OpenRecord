//! The titles of a stream as the composition root sets them (ADR-0348),
//! over the test program's real pipeline, an account linked in memory and
//! a Twitch played by the test: the stream is live while Twitch has not
//! answered, its refusal reaches the window's inbox with the channel's
//! name, and a start that fails asks Twitch nothing. The stream itself
//! goes to a port of this computer nobody listens to.

use std::net::TcpListener;

use crossbeam_channel::Receiver;
use openrecord_application::ports::destinations::{CredentialKey, CredentialKind, Secret};
use openrecord_application::ports::live::{GoLive, LiveError, LiveStatus};
use openrecord_application::services::destinations::DestinationDraft;
use openrecord_application::services::live::LiveService;
use openrecord_application::services::streaming::{StreamingConfig, StreamingService};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::metadata::StreamMetadata;
use openrecord_domain::stream::Protocol;
use openrecord_streaming::provider_metadata::{
    ApiBases, ExchangeFailed, HttpExchange, HttpReply, MetadataRequest,
};
use openrecord_streaming::{RtmpConfig, RtmpTransport};
use openrecord_ui::UiServices;

use super::*;
use crate::notices::hand_inbox;
use crate::stream_titles::{tests as accounts, with_titles_over};

/// A Twitch that says when it is asked, and refuses once it is let.
struct SlowTwitch {
    asked: Sender<()>,
    answers: Receiver<()>,
}

impl HttpExchange for SlowTwitch {
    fn send(&self, _: &MetadataRequest, _: &Secret) -> Result<HttpReply, ExchangeFailed> {
        self.asked.send(()).map_err(|_| ExchangeFailed)?;
        self.answers
            .recv_timeout(Duration::from_secs(120))
            .map_err(|_| ExchangeFailed)?;
        Ok(HttpReply {
            status: 400,
            body: Vec::new(),
        })
    }
}

/// A linked Twitch channel named "nova", with a title, streaming to a
/// port of this computer nobody listens to.
fn add_channel(services: &UiServices) -> DestinationId {
    let unused = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = unused.local_addr().unwrap().port();
    drop(unused);
    let id = services
        .destination_service
        .add(
            &DestinationDraft {
                platform: PlatformId::new("twitch"),
                channel: "nova".into(),
                protocol: Protocol::Rtmp,
                ingest_url: Some(format!("rtmp://127.0.0.1:{port}/app")),
                enabled: true,
            },
            Some(Secret::new("sample-key")),
        )
        .unwrap();
    services
        .destination_service
        .set_metadata(id, &StreamMetadata::new("Late", "").unwrap())
        .unwrap();
    let key = CredentialKey {
        destination: id,
        kind: CredentialKind::OAuthRefreshToken,
    };
    let token = Secret::new("sample-refresh");
    services.credentials.store(key, &token).unwrap();
    id
}

/// Go Live over `program`, with the titles as `main` sets them.
fn live_over(
    program: impl ProgramLauncher + 'static,
    services: &UiServices,
    twitch: &Arc<SlowTwitch>,
) -> LiveService {
    let live = LiveService::new(
        Arc::new(ProgramOutputs::new(
            Arc::new(program),
            Arc::new(Muxer::default()),
        )),
        Arc::new(StreamingService::new(
            Arc::new(RtmpTransport::new(RtmpConfig::default())),
            StreamingConfig::default(),
        )),
        Arc::clone(&services.destination_service),
    );
    let bases = ApiBases::all_at("https://api.example.test");
    with_titles_over(live, services, Arc::clone(twitch) as _, bases)
}

/// A program whose encoder does not open.
struct NoEncoder;

impl ProgramLauncher for NoEncoder {
    fn setup(&self) -> Result<String, String> {
        Ok("Nothing.".into())
    }

    fn launch(&self, _: ProgramRate) -> Result<ProgramPipeline, String> {
        Err("The encoder did not open.".into())
    }
}

#[test]
fn the_app_is_live_before_twitch_answers_and_names_the_channel_it_refused() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let mut services = accounts::services();
    let inbox = hand_inbox(&mut services);
    let id = add_channel(&services);
    let (asked_tx, asked) = bounded(8);
    let (answer, answers) = bounded(8);
    let twitch = Arc::new(SlowTwitch {
        asked: asked_tx,
        answers,
    });

    let failing = live_over(NoEncoder, &services, &twitch);
    assert_eq!(
        failing.start(),
        Err(LiveError::Failed("The encoder did not open.".into()))
    );

    let live = live_over(TestProgram::new(&clock), &services, &twitch);
    assert_eq!(live.start(), Ok(1));
    assert_eq!(live.status(), LiveStatus::Live { destinations: 1 });
    asked
        .recv_timeout(Duration::from_secs(120))
        .expect("Twitch is asked once the stream runs");
    assert_eq!(live.metadata_outcomes(), [], "it did not answer yet");
    assert!(asked.is_empty(), "the failed start asked nothing");

    answer.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(120);
    while !format!("{inbox:?}").contains(r#"channel: "nova""#) {
        assert!(Instant::now() < deadline, "the refusal is not told");
        std::thread::sleep(Duration::from_millis(5));
    }

    // The title is changed hours later: Twitch is asked again.
    let later = StreamMetadata::new("Later", "").unwrap();
    services
        .destination_service
        .set_metadata(id, &later)
        .unwrap();
    assert_eq!(live.set_title(id), Ok(()));
    asked
        .recv_timeout(Duration::from_secs(120))
        .expect("Twitch is asked while the stream runs");
    answer.send(()).unwrap();
    live.stop().unwrap();
}

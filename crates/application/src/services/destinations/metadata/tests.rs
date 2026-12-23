//! Titles and categories through the destination service, over in-memory
//! ports and a fake provider port.

use std::sync::{Arc, Mutex};

use openrecord_domain::platform::{self, PlatformId};
use openrecord_domain::stream::Protocol;

use super::*;
use crate::in_memory::{InMemoryCredentialStore, InMemoryDestinationRepository};
use crate::ports::destinations::{DestinationRepository, Secret};
use crate::services::destinations::DestinationDraft;

struct Fixture {
    service: Arc<DestinationService>,
    repository: Arc<InMemoryDestinationRepository>,
}

fn fixture() -> Fixture {
    let repository = Arc::new(InMemoryDestinationRepository::default());
    Fixture {
        service: Arc::new(DestinationService::new(
            repository.clone(),
            Arc::new(InMemoryCredentialStore::default()),
        )),
        repository,
    }
}

fn add(fixture: &Fixture, platform: &str, enabled: bool) -> DestinationId {
    let url = (platform != "twitch").then(|| "rtmps://127.0.0.1/live".to_owned());
    fixture
        .service
        .add(
            &DestinationDraft {
                platform: PlatformId::new(platform),
                channel: "nova_plays".into(),
                protocol: Protocol::Rtmps,
                ingest_url: url,
                enabled,
            },
            Some(Secret::new("live_key")),
        )
        .unwrap()
}

fn metadata(title: &str, category: &str) -> StreamMetadata {
    StreamMetadata::new(title, category).unwrap()
}

/// Records each call and answers with `answer`.
struct FakePort {
    calls: Mutex<Vec<(DestinationId, String, StreamMetadata)>>,
    answer: Result<(), MetadataError>,
}

impl FakePort {
    fn answering(answer: Result<(), MetadataError>) -> Arc<Self> {
        Arc::new(Self {
            calls: Mutex::default(),
            answer,
        })
    }

    fn calls(&self) -> Vec<(DestinationId, String, StreamMetadata)> {
        self.calls.lock().unwrap().clone()
    }
}

impl ProviderMetadata for FakePort {
    fn apply(
        &self,
        destination: DestinationId,
        platform: &PlatformId,
        metadata: &StreamMetadata,
    ) -> Result<(), MetadataError> {
        self.calls.lock().unwrap().push((
            destination,
            platform.as_str().to_owned(),
            metadata.clone(),
        ));
        self.answer
    }
}

#[test]
fn every_api_entry_is_a_catalog_platform_with_a_reference() {
    for api in METADATA_APIS {
        let info = platform::find(&PlatformId::new(api.platform)).expect(api.platform);
        assert!(!info.is_custom());
        assert!(api.reference.starts_with("https://"), "{}", api.platform);
        assert!(api.category_hint.ends_with('.'), "{}", api.platform);
        assert!(api.review.ends_with('.'), "{}", api.platform);
        assert!(!api.scope.is_empty(), "{}", api.platform);
        assert!(api.title_max_chars <= TITLE_MAX_CHARS, "{}", api.platform);
        // The user can sign in to it: that is what signs the request.
        assert!(unused_metadata_api(&info.platform_id()).is_none());
        let count = METADATA_APIS
            .iter()
            .filter(|other| other.platform == api.platform)
            .count();
        assert_eq!(count, 1, "{}", api.platform);
    }
    for api in UNUSED_METADATA_APIS {
        platform::find(&PlatformId::new(api.platform)).expect(api.platform);
        assert!(api.reference.starts_with("https://"), "{}", api.platform);
        assert!(api.why.ends_with('.'), "{}", api.platform);
    }
    assert!(metadata_api(&PlatformId::custom()).is_none());
    assert!(metadata_api(&PlatformId::new("tiktok")).is_none());
}

#[test]
fn a_category_must_be_a_number_and_youtube_needs_both() {
    let twitch = metadata_api(&PlatformId::new("twitch")).unwrap();
    let youtube = metadata_api(&PlatformId::new("youtube")).unwrap();
    assert_eq!(twitch.check(&metadata("Night run", "")), Ok(()));
    assert_eq!(twitch.check(&metadata("", "509658")), Ok(()));
    assert_eq!(
        twitch.check(&metadata("Night run", "Just-Chatting")),
        Err(MetadataFormProblem::CategoryNotANumber)
    );
    assert_eq!(youtube.check(&metadata("Night run", "20")), Ok(()));
    assert_eq!(
        youtube.check(&metadata("Night run", "")),
        Err(MetadataFormProblem::BothNeeded)
    );
    assert_eq!(
        youtube.check(&metadata("", "20")),
        Err(MetadataFormProblem::BothNeeded)
    );
    // Nothing to send is always in form.
    assert_eq!(youtube.check(&StreamMetadata::default()), Ok(()));
}

#[test]
fn a_title_keeps_to_what_its_platform_takes() {
    let api = |id: &str| metadata_api(&PlatformId::new(id)).unwrap();
    let hundred = "é".repeat(100);
    assert_eq!(api("youtube").check(&metadata(&hundred, "20")), Ok(()));
    let longer = "é".repeat(101);
    assert_eq!(
        api("youtube").check(&metadata(&longer, "20")),
        Err(MetadataFormProblem::TitleTooLong(100))
    );
    assert_eq!(api("twitch").check(&metadata(&longer, "")), Ok(()));
    for title in ["1 < 2", "a > b"] {
        assert_eq!(
            api("youtube").check(&metadata(title, "20")),
            Err(MetadataFormProblem::TitleRefuses("<>"))
        );
        assert_eq!(api("kick").check(&metadata(title, "")), Ok(()));
    }
    // X names its categories with words.
    assert_eq!(api("x").check(&metadata("Finals", "sports")), Ok(()));
    assert_eq!(api("x").check(&metadata("", "sports")), Ok(()));
}

#[test]
fn metadata_is_saved_read_back_and_emptied() {
    let f = fixture();
    let id = add(&f, "twitch", true);
    assert_eq!(f.service.metadata(id).unwrap(), StreamMetadata::default());
    f.service
        .set_metadata(id, &metadata("Night run", "509658"))
        .unwrap();
    assert_eq!(
        f.service.metadata(id).unwrap(),
        metadata("Night run", "509658")
    );
    // Empty metadata is not stored at all.
    f.service
        .set_metadata(id, &StreamMetadata::default())
        .unwrap();
    assert_eq!(f.repository.metadata(id).unwrap(), None);
    let missing = DestinationId::from_raw(99);
    assert!(matches!(
        f.service.set_metadata(missing, &metadata("x", "")),
        Err(DestinationError::NotFound(id)) if id == missing
    ));
    assert!(matches!(
        f.service.metadata(missing),
        Err(DestinationError::NotFound(_))
    ));
}

#[test]
fn removing_a_destination_forgets_its_metadata() {
    let f = fixture();
    let id = add(&f, "twitch", true);
    f.service
        .set_metadata(id, &metadata("Night run", ""))
        .unwrap();
    f.service.remove(id).unwrap();
    let again = add(&f, "twitch", true);
    assert_eq!(again, id, "the identifier is used again");
    assert_eq!(
        f.service.metadata(again).unwrap(),
        StreamMetadata::default()
    );
}

/// What `publisher` comes to over a stream that runs.
fn published(publisher: &MetadataPublisher) -> Vec<MetadataOutcome> {
    let mut outcomes = Vec::new();
    publisher
        .publish_enabled(&|| true, |outcome| outcomes.push(outcome))
        .unwrap();
    outcomes
}

#[test]
fn only_enabled_destinations_with_metadata_are_published() {
    let f = fixture();
    let twitch = add(&f, "twitch", true);
    let youtube = add(&f, "youtube", true);
    let kick_off = add(&f, "kick", false);
    let tiktok = add(&f, "tiktok", true);
    let bare = add(&f, "kick", true);
    f.service
        .set_metadata(twitch, &metadata("Night run", "509658"))
        .unwrap();
    // Not in YouTube's form: a title without a category.
    f.service
        .set_metadata(youtube, &metadata("Night run", ""))
        .unwrap();
    f.service
        .set_metadata(kick_off, &metadata("Off", "15"))
        .unwrap();
    f.service
        .set_metadata(tiktok, &metadata("No API here", ""))
        .unwrap();
    let port = FakePort::answering(Ok(()));
    let publisher = MetadataPublisher::new(f.service.clone(), port.clone());

    let outcomes = published(&publisher);

    assert_eq!(
        outcomes,
        vec![
            (twitch, Ok(())),
            (youtube, Err(MetadataError::Invalid)),
            (tiktok, Err(MetadataError::NoApi)),
        ]
    );
    // Only Twitch reached the port: the disabled Kick channel, the one
    // without metadata, and the two refused before sending did not.
    assert_eq!(
        port.calls(),
        vec![(twitch, "twitch".to_owned(), metadata("Night run", "509658"))]
    );
    assert!(!outcomes
        .iter()
        .any(|(id, _)| *id == bare || *id == kick_off));
}

#[test]
fn a_failure_is_reported_for_its_destination_and_the_others_still_go() {
    let f = fixture();
    let first = add(&f, "twitch", true);
    let second = add(&f, "kick", true);
    f.service.set_metadata(first, &metadata("One", "")).unwrap();
    f.service
        .set_metadata(second, &metadata("Two", "15"))
        .unwrap();
    let port = FakePort::answering(Err(MetadataError::SignInExpired));
    let publisher = MetadataPublisher::new(f.service.clone(), port.clone());

    let outcomes = published(&publisher);

    assert_eq!(
        outcomes,
        vec![
            (first, Err(MetadataError::SignInExpired)),
            (second, Err(MetadataError::SignInExpired)),
        ]
    );
    assert_eq!(port.calls().len(), 2);
}

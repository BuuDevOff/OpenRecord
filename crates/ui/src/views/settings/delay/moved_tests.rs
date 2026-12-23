use openrecord_application::in_memory::{InMemoryDestinationRepository, InMemoryPreferencesStore};
use openrecord_domain::canvas::CanvasMode;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::profile::DestinationProfile;
use openrecord_domain::stream::Protocol;

use super::*;

fn channel(id: u64, platform: &str) -> Destination {
    Destination {
        id: DestinationId::from_raw(id),
        platform: PlatformId::new(platform),
        channel: format!("channel {id}"),
        protocol: Protocol::Rtmp,
        ingest_url: Some("rtmp://127.0.0.1/live".into()),
        enabled: true,
    }
}

fn moved_of(
    destinations: &InMemoryDestinationRepository,
    set: Option<&CanvasSet>,
) -> Vec<DestinationId> {
    let preferences = InMemoryPreferencesStore::default();
    preferences.save_canvas_set(set).unwrap();
    let listed = destinations.list().unwrap();
    let mut ids: Vec<_> = moved(&listed, destinations, &preferences)
        .into_keys()
        .collect();
    ids.sort_unstable();
    ids
}

/// Twitch takes the PC canvas and Instagram the Mobile one, as Go Live routes
/// them; a profile may choose otherwise, and a canvas alone moves nobody.
#[test]
fn a_channel_of_another_canvas_than_the_program_s_is_moved_by_a_delay() {
    let destinations = InMemoryDestinationRepository::default();
    for channel in [
        channel(1, "twitch"),
        channel(2, "instagram"),
        channel(3, "custom"),
    ] {
        destinations.upsert(channel).unwrap();
    }
    let id = DestinationId::from_raw;
    assert_eq!(moved_of(&destinations, None), [id(2)]);

    let mut set = CanvasSet::standard();
    let mobile = set
        .canvases()
        .iter()
        .find(|canvas| canvas.settings().mode == CanvasMode::Mobile)
        .unwrap()
        .id();
    let on_mobile = DestinationProfile {
        canvas: CanvasChoice::Canvas(mobile),
        ..DestinationProfile::default()
    };
    destinations.set_profile(id(3), Some(on_mobile)).unwrap();
    assert_eq!(moved_of(&destinations, None), [id(2), id(3)]);

    // One that is off does not stream.
    destinations
        .upsert(Destination {
            enabled: false,
            ..channel(3, "custom")
        })
        .unwrap();
    assert_eq!(moved_of(&destinations, None), [id(2)]);

    set.set_enabled(mobile, false).unwrap();
    assert_eq!(moved_of(&destinations, Some(&set)), []);
}

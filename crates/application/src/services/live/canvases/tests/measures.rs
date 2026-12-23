//! The health and the upload of a stream on both canvases.

use super::*;
use crate::services::live::upload::Sender;
use crate::services::recording_audio::STREAM_BITRATE_KBPS;

/// A channel of `platform` on `canvas`.
fn channel(rig: &Rig, platform: &str, canvas: CanvasId) -> DestinationId {
    let draft = DestinationDraft {
        platform: PlatformId::new(platform),
        channel: "test_channel".into(),
        protocol: Protocol::Rtmp,
        ingest_url: Some("rtmp://127.0.0.1/live".into()),
        enabled: true,
    };
    let id = rig
        .destinations
        .add(&draft, Some(Secret::new("key")))
        .unwrap();
    let profile = DestinationProfile {
        canvas: CanvasChoice::Canvas(canvas),
        ..DestinationProfile::default()
    };
    rig.destinations
        .set_profile(id, &profile, &CanvasSet::standard())
        .unwrap();
    id
}

/// Each canvas has an encoder: the one that streams Twitch in portrait at
/// its 6000 kb/s does not lower the landscape one of YouTube.
#[test]
fn each_canvas_uploads_at_the_bitrate_of_its_own_channels() {
    let rig = rig();
    let pc = CanvasSet::standard().canvases()[0].id();
    let youtube = channel(&rig, "youtube", pc);
    let twitch = channel(&rig, "twitch", mobile());
    let estimate = rig.live.upload_estimate().expect("an estimate");
    let sent: Vec<(DestinationId, Option<u32>)> = estimate
        .connections
        .iter()
        .map(|connection| {
            let Sender {
                destination,
                video_kbps,
                ..
            } = connection.sender;
            (destination, video_kbps)
        })
        .collect();
    assert_eq!(sent, [(youtube, None), (twitch, Some(6_000))]);
    let landscape = estimate.need.media_kbps - 6_000 - 2 * STREAM_BITRATE_KBPS;
    assert!(landscape > 6_000, "{landscape}");

    // With a delay both get the program, at the lowest of the two.
    set_delay(&rig, StreamDelay::from_seconds(5).unwrap());
    let estimate = rig.live.upload_estimate().expect("an estimate");
    assert_eq!(estimate.need.media_kbps, 2 * (6_000 + STREAM_BITRATE_KBPS));
    assert_eq!(rig.primary.launches(), Vec::<ProgramRate>::new());
}

/// With every channel on the Mobile canvas the program does not stream,
/// and the stream still has a health to show.
#[test]
fn the_health_of_a_stream_counts_the_canvases_beside_the_program() {
    let rig = rig();
    let vertical = add(&rig, "vertical", Some(mobile()));
    assert_eq!(rig.live.start(), Ok(1));
    wait_live(&rig, &[vertical]);
    assert!(rig.live.health().expect("live").clean());
    assert_eq!(rig.live.stop(), Ok(()));
    assert_eq!(rig.live.health(), None);
}

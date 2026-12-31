use std::sync::mpsc::{sync_channel, Receiver};

use openrecord_application::ports::streaming::{AudioTrackInfo, NalFraming, VideoTrackInfo};
use openrecord_domain::stream::profile::{protocol_carries_codec, StreamCodec};
use openrecord_media_core::FrameRate;

use super::*;
use crate::media::{Outbound, Roles};
use crate::protocol::HostMessage;

const TAKES: Roles = Roles {
    filters: false,
    draws: false,
    sets: false,
    counts: false,
    processes: false,
    receives: true,
    places: false,
    sounds: false,
    sets_again: false,
    plays: false,
    acts: false,
    reads_scenes: false,
};

/// Longer than any test needs, but for one that waits it out.
const LONG: Duration = Duration::from_secs(60);

/// What a process holds of messages it did not read, as the real one.
const ROOM: usize = 512;

fn layout() -> StreamLayout {
    let track = AudioTrackInfo {
        codec: AudioCodec::Aac,
        sample_rate: 48_000,
        channels: 2,
        bitrate_kbps: 160,
        decoder_config: vec![0x11, 0x90].into(),
    };
    StreamLayout {
        video: VideoTrackInfo {
            codec: VideoCodec::H264,
            width: 1920,
            height: 1080,
            frame_rate: FrameRate { num: 60, den: 1 },
            bitrate_kbps: Some(6000),
            decoder_config: vec![1, 0x64, 0xff].into(),
            nal_framing: NalFraming::AnnexB,
        },
        audio: vec![track.clone(), track],
    }
}

fn running() -> (Arc<PluginMedia>, Receiver<Outbound>, u64) {
    let media = Arc::new(PluginMedia::default());
    let (sender, receiver) = sync_channel(ROOM);
    let run = media.open(sender, TAKES);
    (media, receiver, run)
}

fn open(
    media: &Arc<PluginMedia>,
    abort: &AbortSignal,
    stall: Duration,
) -> Result<PluginConnection, PublishError> {
    PluginConnection::open(Arc::clone(media), &layout(), abort, stall)
}

fn encoded(at_ms: i64, is_keyframe: bool, framing: PacketFraming) -> EncodedPacket {
    EncodedPacket {
        video_codec: (framing != PacketFraming::Raw).then_some(VideoCodec::H264),
        framing,
        data: vec![5; 10].into(),
        pts: Timestamp::from_nanos(at_ms * 1_000_000),
        dts: Timestamp::from_nanos(at_ms * 1_000_000),
        is_keyframe,
    }
}

fn picture(at_ms: i64, keyframe: bool) -> StreamPacket {
    StreamPacket::video(encoded(at_ms, keyframe, PacketFraming::AnnexB))
}

fn sound(track: u8, at_ms: i64) -> StreamPacket {
    StreamPacket::audio(track, encoded(at_ms, true, PacketFraming::Raw))
}

/// The messages that wait, a packet as its track, its time in
/// milliseconds and whether it is a keyframe.
fn told(sent: &Receiver<Outbound>) -> Vec<String> {
    sent.try_iter()
        .map(|outbound| match outbound.message {
            HostMessage::StreamStart { video, audio } => {
                format!(
                    "start {} {} {} audio",
                    video.codec,
                    video.framing,
                    audio.len()
                )
            }
            HostMessage::Packet {
                audio_track,
                dts_us,
                keyframe,
                ..
            } => format!("{audio_track:?} {} {keyframe}", dts_us / 1_000),
            HostMessage::StreamEnd {} => "end".to_owned(),
            other => format!("{other:?}"),
        })
        .collect()
}

#[test]
fn a_plugin_is_handed_the_stream_from_a_keyframe_to_its_end() {
    let (media, sent, _) = running();
    let mut connection = open(&media, &AbortSignal::new(), LONG).unwrap();
    for packet in [
        sound(0, 990),
        picture(995, false),
        picture(1_000, true),
        sound(0, 1_005),
        sound(1, 1_006),
        picture(1_016, false),
    ] {
        connection.send(&packet).unwrap();
    }
    assert_eq!(connection.bytes_sent(), 30);
    connection.service().unwrap();
    Box::new(connection).finish().unwrap();
    assert_eq!(
        told(&sent),
        [
            "start h264 annex-b 1 audio",
            "None 0 true",
            "Some(0) 5 true",
            "None 16 false",
            "end"
        ]
    );
}

#[test]
fn the_plugin_learns_the_codecs_and_their_configuration() {
    let (media, sent, _) = running();
    let mut connection = open(&media, &AbortSignal::new(), LONG).unwrap();
    connection.send(&picture(0, true)).unwrap();
    let HostMessage::StreamStart { video, audio } = sent.recv().unwrap().message else {
        panic!("no stream");
    };
    assert_eq!((video.width, video.height), (1920, 1080));
    assert_eq!((video.fps_num, video.fps_den), (60, 1));
    assert_eq!(video.config, "0164ff");
    assert_eq!(audio[0].codec, "aac");
    assert_eq!((audio[0].sample_rate, audio[0].channels), (48_000, 2));
    assert_eq!(audio[0].config, "1190");
}

#[test]
fn packets_laid_out_another_way_start_another_stream_at_a_keyframe() {
    let (media, sent, _) = running();
    let mut connection = open(&media, &AbortSignal::new(), LONG).unwrap();
    let other = |at, key| StreamPacket::video(encoded(at, key, PacketFraming::LengthPrefixed4));
    for packet in [
        picture(0, true),
        other(16, false),
        sound(0, 20),
        other(33, true),
    ] {
        connection.send(&packet).unwrap();
    }
    assert_eq!(
        told(&sent),
        [
            "start h264 annex-b 1 audio",
            "None 0 true",
            "end",
            "start h264 length-prefixed-4 1 audio",
            "None 33 true",
        ]
    );
}

#[test]
fn a_plugin_that_does_not_run_is_tried_again_and_one_without_the_permission_is_not() {
    let abort = AbortSignal::new();
    let media = Arc::new(PluginMedia::default());
    let off = PublishError::retryable(StreamFailure::PluginNotRunning);
    assert_eq!(open(&media, &abort, LONG).unwrap_err(), off);
    let (sender, _receiver) = sync_channel(ROOM);
    let run = media.open(sender, Roles::default());
    let refused = PublishError::fatal(StreamFailure::PluginRefused);
    assert_eq!(open(&media, &abort, LONG).unwrap_err(), refused);
    media.close(run);

    // Before the plugin host is open, and for an address that is none.
    let destinations = PluginDestinations::default();
    let connect = |protocol, server_url: &str| {
        let target = PublishTarget {
            destination: openrecord_domain::ids::DestinationId::from_raw(1),
            platform: openrecord_domain::platform::PLUGIN.platform_id(),
            protocol,
            server_url: server_url.to_owned(),
            stream_key: None,
            srt_passphrase: None,
        };
        destinations
            .connect(&target, &layout(), &abort)
            .unwrap_err()
    };
    assert_eq!(connect(Protocol::Plugin, "plugin://org.example.relay"), off);
    assert_eq!(
        connect(Protocol::Plugin, "plugin://relay").failure,
        StreamFailure::InvalidServerUrl
    );
    assert_eq!(
        connect(Protocol::Rtmp, "rtmp://host/app").failure,
        StreamFailure::UnsupportedProtocol
    );
}

#[test]
fn one_plugin_takes_the_stream_of_one_channel_at_a_time() {
    let (media, _sent, _) = running();
    let abort = AbortSignal::new();
    let first = open(&media, &abort, LONG).unwrap();
    assert_eq!(
        open(&media, &abort, LONG).unwrap_err(),
        PublishError::fatal(StreamFailure::PluginRefused)
    );
    drop(first);
    open(&media, &abort, LONG).unwrap();
}

#[test]
fn a_plugin_that_stops_or_starts_again_is_a_lost_connection() {
    let (media, _sent, run) = running();
    let mut connection = open(&media, &AbortSignal::new(), LONG).unwrap();
    connection.send(&picture(0, true)).unwrap();
    media.close(run);
    let lost = Err(PublishError::retryable(StreamFailure::PluginNotRunning));
    assert_eq!(connection.send(&picture(16, false)), lost);
    assert_eq!(connection.service(), lost);

    // The next process knows of no stream until a new connection.
    let (sender, sent) = sync_channel(ROOM);
    media.open(sender, TAKES);
    assert_eq!(connection.send(&picture(33, false)), lost);
    assert_eq!(connection.service(), lost);
    drop(connection);
    assert_eq!(told(&sent), Vec::<String>::new());
    let mut again = open(&media, &AbortSignal::new(), LONG).unwrap();
    again.send(&picture(50, true)).unwrap();
    assert_eq!(told(&sent).len(), 2);
}

/// Send until `connection` fails, or for ever.
fn fill(connection: &mut PluginConnection) -> (usize, PublishError) {
    connection.send(&picture(0, true)).unwrap();
    let mut taken = 1;
    loop {
        match connection.send(&picture(16, false)) {
            Ok(()) => taken += 1,
            Err(error) => return (taken, error),
        }
    }
}

#[test]
fn a_plugin_that_reads_nothing_is_given_up_with_room_left_for_the_end() {
    let (media, sent, _) = running();
    let mut connection = open(&media, &AbortSignal::new(), Duration::from_millis(50)).unwrap();
    let (taken, error) = fill(&mut connection);
    assert_eq!(error, PublishError::retryable(StreamFailure::PluginBehind));
    assert!(taken < ROOM / 2 + 1, "{taken}");
    drop(connection);
    assert_eq!(told(&sent).last().map(String::as_str), Some("end"));
}

#[test]
fn a_stop_does_not_wait_for_a_plugin_that_reads_nothing() {
    let (media, _sent, _) = running();
    let abort = AbortSignal::new();
    let mut connection = open(&media, &abort, LONG).unwrap();
    let stopper = std::thread::spawn({
        let abort = abort.clone();
        move || {
            std::thread::sleep(Duration::from_millis(50));
            abort.abort();
        }
    });
    let begun = Instant::now();
    fill(&mut connection);
    assert!(begun.elapsed() < LONG / 2);
    stopper.join().unwrap();
}

#[test]
fn a_picture_too_large_is_left_out_up_to_the_next_keyframe() {
    let (media, sent, _) = running();
    let mut connection = open(&media, &AbortSignal::new(), LONG).unwrap();
    connection.send(&picture(0, true)).unwrap();
    let mut large = picture(16, false);
    large.packet.data = vec![0; 8 * 1024 * 1024 + 1].into();
    connection.send(&large).unwrap();
    connection.send(&picture(33, false)).unwrap();
    connection.send(&picture(50, true)).unwrap();
    assert_eq!(told(&sent)[1..], ["None 0 true", "None 50 true"]);
}

/// The form of a destination offers the codecs the domain says.
#[test]
fn a_plugin_is_handed_every_codec_the_form_offers() {
    for (offered, codec) in [
        (StreamCodec::H264, VideoCodec::H264),
        (StreamCodec::Hevc, VideoCodec::Hevc),
        (StreamCodec::Av1, VideoCodec::Av1),
    ] {
        assert!(protocol_carries_codec(Protocol::Plugin, offered));
        assert!(CAPS.supports_video(codec));
    }
}

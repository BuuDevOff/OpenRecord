//! The controller over the shared packet store (17.2a) in memory: the
//! payloads come back whole, the protection holds, the cursor's delay
//! sets the store's retention, and an overrun falls back.

use bytes::Bytes;
use openrecord_media_core::{ColorSpace, FrameRate, Timestamp};

use super::*;
use crate::ports::encoding::{AudioCodec, EncodedPacket, PacketFraming, VideoCodec};
use crate::ports::muxing::{AudioTrackConfig, TrackConfig, VideoTrackConfig};
use crate::services::delay_controller::store_source::{StorePacket, StoreSource};
use crate::services::packet_store::{MemoryMedium, PacketStore, StoreSettings, StoreWriter};

fn tracks() -> Vec<TrackConfig> {
    vec![
        TrackConfig::Video(VideoTrackConfig {
            codec: VideoCodec::H264,
            width: 16,
            height: 16,
            frame_rate: FrameRate::FPS_30,
            timescale: 90_000,
            codec_config: Some(Bytes::from_static(&[1, 0x64, 0, 0x1f])),
            color_space: ColorSpace::BT709_SDR,
        }),
        TrackConfig::Audio(AudioTrackConfig {
            codec: AudioCodec::Aac,
            sample_rate: 48_000,
            channels: 2,
            timescale: 48_000,
            codec_config: Some(Bytes::from_static(&[0x11, 0x90])),
            priming_samples: 0,
            frame_samples: 1024,
            name: "Program".into(),
            language: *b"und",
            default: true,
            avg_bitrate: 160_000,
            max_bitrate: 160_000,
        }),
    ]
}

/// The payload of a packet: its capture time and track, repeated.
fn payload(capture_ns: i64, video: bool) -> Bytes {
    let mut bytes = capture_ns.to_le_bytes().to_vec();
    bytes.push(u8::from(video));
    Bytes::from(bytes.repeat(if video { 40 } else { 4 }))
}

#[derive(Debug, Default)]
struct StoreLane {
    sent: Vec<(i64, Content, StorePacket, i64)>,
}

impl DelayLane<StorePacket> for StoreLane {
    fn protect(&mut self, _change: ProtectionChange) {}

    fn splice(&mut self, _segment: Segment) {}

    fn send(
        &mut self,
        packet: StorePacket,
        content: Content,
        capture_ns: i64,
        now_ns: i64,
    ) -> Result<(), (StorePacket, LaneRefusal)> {
        self.sent.push((now_ns, content, packet, capture_ns));
        Ok(())
    }

    fn slate_ready(&self) -> bool {
        true
    }

    fn slate(&mut self, _until_ns: i64) {}

    fn suspend(&mut self) {}

    fn end(&mut self) {}
}

/// The synthetic encoder of the other tests, appending to the store.
struct Writer {
    writer: StoreWriter,
    feed: Feed,
}

impl Writer {
    fn until(&mut self, now: i64) {
        let scratch = RefCell::new(StoreData::default());
        self.feed.until(&scratch, now);
        for rec in &scratch.borrow().recs {
            let (track, packet) = if rec.video {
                let index = (rec.capture_ns - self.feed.start) / FRAME;
                let pts = Timestamp::new(index * 3_000, 90_000);
                (
                    0,
                    EncodedPacket {
                        video_codec: Some(VideoCodec::H264),
                        framing: PacketFraming::LengthPrefixed4,
                        data: payload(rec.capture_ns, true),
                        pts,
                        dts: pts,
                        is_keyframe: rec.key,
                    },
                )
            } else {
                let at = Timestamp::from_nanos(rec.capture_ns - self.feed.start);
                (
                    1,
                    EncodedPacket {
                        video_codec: None,
                        framing: PacketFraming::Raw,
                        data: payload(rec.capture_ns, false),
                        pts: at,
                        dts: at,
                        is_keyframe: false,
                    },
                )
            };
            self.writer
                .append(track, &packet, Timestamp::from_nanos(rec.capture_ns))
                .unwrap();
        }
    }
}

struct StoreRig {
    ctl: DelayController<StoreSource, StoreLane>,
    mailbox: DelayMailbox,
    store: PacketStore,
    writer: Writer,
    now: i64,
}

impl StoreRig {
    fn new(capacity: u64) -> Self {
        let (store, mut writer) = PacketStore::new(
            Box::new(MemoryMedium::new(capacity)),
            StoreSettings::default(),
        );
        writer.begin_epoch(tracks()).unwrap();
        let mailbox = DelayMailbox::new(true);
        let mut ctl = DelayController::new(
            StoreSource::new(store.clone()),
            StoreLane::default(),
            mailbox.clone(),
            ControllerSettings::default(),
        )
        .unwrap();
        ctl.went_live(START);
        Self {
            ctl,
            mailbox,
            store,
            writer: Writer {
                writer,
                feed: Feed::new(START),
            },
            now: START,
        }
    }

    fn run(&mut self, ns: i64) {
        let end = self.now + ns;
        while self.now < end {
            self.now += 20 * MS;
            self.writer.until(self.now);
            self.ctl.tick(self.now);
        }
    }
}

#[test]
fn the_store_plays_its_payloads_whole_behind_the_protection() {
    let mut rig = StoreRig::new(64 << 20);
    rig.run(20 * S);
    rig.mailbox
        .post_target(TargetCommand::to(delay(10)))
        .unwrap();
    rig.run(20 * MS);
    let boundary = rig.now;
    assert_eq!(rig.ctl.state().output, OutputState::Priming);
    rig.run(15 * S);
    assert_eq!(rig.ctl.state().output, OutputState::Delayed);
    assert_eq!(rig.ctl.state().protection, ProtectionState::Active);
    let lane = rig.ctl.lane();
    assert!(lane
        .sent
        .iter()
        .any(|(_, content, ..)| *content == Content::Replay));
    for (now, content, packet, capture_ns) in &lane.sent {
        let video = packet.packet.video_codec.is_some();
        assert_eq!(packet.track, usize::from(!video));
        assert_eq!(packet.packet.data, payload(*capture_ns, video));
        assert!(
            *capture_ns < boundary || capture_ns + 10 * S <= *now,
            "{content:?}"
        );
    }
    // The cursor's delay keeps the content the delay needs.
    let delays: Vec<u32> = rig
        .store
        .cursors()
        .iter()
        .map(|cursor| cursor.delay.seconds())
        .collect();
    assert!(delays.contains(&10) || delays.contains(&11), "{delays:?}");
    assert!(rig.store.retention() >= Duration::from_secs(10));
}

#[test]
fn an_overrun_in_a_small_store_falls_back_and_never_plays_early() {
    // About 3 s of this stream fit: a 30 s delay cannot be held.
    let mut rig = StoreRig::new(64 << 10);
    rig.mailbox
        .post_target(TargetCommand::to(delay(30)))
        .unwrap();
    rig.run(40 * S);
    let state = rig.ctl.state();
    assert_ne!(state.output, OutputState::Delayed);
    for (now, _, _, capture_ns) in &rig.ctl.lane().sent {
        assert!(capture_ns + 30 * S <= *now);
    }
}

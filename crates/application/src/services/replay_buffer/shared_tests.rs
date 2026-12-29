//! The replay buffer as a cursor of the program's packet store (TASK.md
//! 17.2d): the same window as with a store of its own, nothing copied, and
//! the store shared with a delay.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Instant;

use openrecord_domain::ids::AudioTrackId;
use openrecord_media_core::{ManualMediaClock, MediaClock};

use super::tests::{audio_track, video_track};
use super::*;
use crate::ports::encoding::{PacketFraming, VideoCodec};
use crate::ports::packet_store::{MediumError, PacketMedium, PacketMediumSource, StoreNeeds};
use crate::ports::recorder::RecordedTracks;
use crate::services::packet_store::hook::{Holder, HookSettings, StoreTap};
use crate::services::packet_store::MemoryMedium;

const DELAY_BYTES: u64 = 32 * MIB;
pub(super) const GOP: i64 = 30;
pub(super) const RATES: StoredRates = StoredRates {
    video_kbps: 240,
    frames_per_second: 30,
    extra_kbps: 160,
};

/// Memory of the replay's cap, or a delay's larger storage.
#[derive(Debug)]
struct Media;

impl PacketMediumSource for Media {
    fn open(&self) -> Result<Box<dyn PacketMedium>, MediumError> {
        Err(MediumError::Failed("asked without needs".into()))
    }

    fn open_for(&self, needs: &StoreNeeds) -> Result<Box<dyn PacketMedium>, MediumError> {
        let replay = needs.replay.map_or(0, |replay| replay.max_bytes);
        let bytes = if needs.delay { DELAY_BYTES } else { replay };
        Ok(Box::new(MemoryMedium::new(bytes)))
    }
}

/// The program's pipeline feeding the shared store: the video, the
/// stream's mix (track 1) and one track of the recording alone (track 2).
pub(super) struct Rig {
    pub(super) hook: Arc<StoreHook>,
    clock: Arc<ManualMediaClock>,
    tap: StoreTap,
    frame: i64,
    audio: i64,
    /// Packets offered to the store.
    offered: u64,
    /// How late the packets of a frame reach the store, in 90 kHz ticks.
    pub(super) late: fn(i64) -> i64,
}

impl Rig {
    fn new() -> Self {
        Self::over(Arc::new(Media))
    }

    pub(super) fn over(media: Arc<dyn PacketMediumSource>) -> Self {
        let hook = Arc::new(StoreHook::new(media, HookSettings::default()));
        let clock = Arc::new(ManualMediaClock::new());
        let tap = Self::tap(&hook, &clock);
        Self {
            hook,
            clock,
            tap,
            frame: 0,
            audio: 0,
            offered: 0,
            late: |_| 0,
        }
    }

    fn tap(hook: &Arc<StoreHook>, clock: &Arc<ManualMediaClock>) -> StoreTap {
        StoreTap::new(
            Arc::clone(hook),
            vec![video_track(), audio_track(), audio_track()],
            Arc::clone(clock) as Arc<dyn MediaClock>,
        )
    }

    /// Encode `frames` frames, a keyframe each second, each stored before
    /// the next.
    pub(super) fn run(&mut self, frames: i64) {
        for _ in 0..frames {
            let at = Timestamp::new(self.frame * 3_000, 90_000);
            let late = (self.late)(self.frame);
            let now = Timestamp::new(at.ticks + late, 90_000);
            self.clock.set(now).unwrap();
            while self.audio * 1_024 * 90_000 <= self.frame * 3_000 * 48_000 {
                let at = Timestamp::new(self.audio * 1_024, 48_000);
                let packet = EncodedPacket {
                    video_codec: None,
                    framing: PacketFraming::Raw,
                    data: Bytes::from(self.audio.to_le_bytes().to_vec()),
                    pts: at,
                    dts: at,
                    is_keyframe: true,
                };
                self.tap.offer_audio(0, &packet);
                self.tap.offer_extra(2, &packet);
                self.audio += 1;
                self.offered += 2;
            }
            self.tap.offer_video(&EncodedPacket {
                video_codec: Some(VideoCodec::H264),
                framing: PacketFraming::AnnexB,
                data: Bytes::from(vec![7; 1_000]),
                pts: at,
                dts: at,
                is_keyframe: self.frame % GOP == 0,
            });
            self.frame += 1;
            self.offered += 1;
            // One frame at a time: the hand-off holds a few seconds, not a
            // whole test's.
            self.wait_stored();
        }
    }

    fn wait_stored(&self) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while self
            .hook
            .store()
            .is_none_or(|store| store.stats().packets < self.offered)
        {
            assert!(Instant::now() < deadline, "the store took too long");
            std::thread::sleep(Duration::from_micros(200));
        }
    }
}

/// A replay of `seconds` on the store of `rig`: the video, the recording's
/// own track, then the stream's mix, as a recording may order them.
fn replay(rig: &Rig, seconds: u32) -> ReplayBuffer {
    let replay = ReplayBuffer::new(ReplaySettings::new(seconds, 8 * MIB).unwrap());
    replay
        .begin_shared(
            &rig.hook,
            vec![video_track(), audio_track(), audio_track()],
            vec![0, 2, 1],
            RATES,
        )
        .expect("on the program's store");
    replay
}

#[test]
fn the_window_is_read_from_the_program_s_store_with_the_recording_s_tracks() {
    let mut rig = Rig::new();
    let replay = replay(&rig, 2);
    assert!(rig.hook.status().active, "it keeps the store awake");
    assert!(matches!(replay.snapshot(), Err(ReplayError::Empty)));
    // Twice as fed by hand: nothing is copied into a store of its own.
    replay.push(
        0,
        &EncodedPacket {
            video_codec: Some(VideoCodec::H264),
            framing: PacketFraming::AnnexB,
            data: Bytes::from_static(&[1]),
            pts: Timestamp::new(0, 90_000),
            dts: Timestamp::new(0, 90_000),
            is_keyframe: true,
        },
    );
    rig.run(10 * GOP + 10);
    let status = replay.status();
    assert!(status.active);
    // 2 s and at most one group more, from a keyframe.
    assert!(status.span >= Duration::from_secs(2), "{status:?}");
    assert!(status.span <= Duration::from_secs(3), "{status:?}");
    assert!(status.memory <= 8 * MIB, "{status:?}");
    let clip = replay.snapshot().expect("held");
    assert_eq!(clip.tracks().len(), 3);
    let (track, first) = &clip.packets()[0];
    assert_eq!((*track, first.is_keyframe), (0, true));
    assert_eq!(first.dts.ticks, 0, "from zero");
    let count = |wanted| {
        clip.packets()
            .iter()
            .filter(|(track, _)| *track == wanted)
            .count()
    };
    assert_eq!(count(0), 2 * 30 + 10);
    assert_eq!(count(1), count(2), "both audio tracks");
    assert!(count(1) >= 100);

    drop(replay);
    assert!(!rig.hook.status().active, "the store sleeps again");
}

#[test]
fn a_delay_and_the_replay_share_one_store_and_the_replay_keeps_its_window() {
    let mut rig = Rig::new();
    let replay = replay(&rig, 3);
    rig.run(5 * GOP);
    let before = replay.snapshot().expect("held").duration();
    let delay = rig.hook.hold(Holder::Delay).expect("joins");
    rig.run(2 * GOP);
    let status = rig.hook.status();
    assert_eq!((status.delay_holds, status.replay_holds), (1, 1));
    assert_eq!(status.activations, 1, "one store");
    assert_eq!(status.store.expect("awake").capacity, DELAY_BYTES);
    let held = replay.status();
    assert!(held.span >= before, "{held:?}");
    assert_eq!(held.memory, 0, "on the delay's storage");
    drop(delay);
    rig.run(GOP);
    assert_eq!(rig.hook.status().store.expect("awake").capacity, 8 * MIB);
    assert!(replay.status().span >= Duration::from_secs(3));
}

#[test]
fn a_new_pipeline_begins_a_new_window_and_a_detached_replay_keeps_the_old_one() {
    let mut rig = Rig::new();
    let first = replay(&rig, 5);
    rig.run(2 * GOP);
    first.detach();
    let kept = first.status();
    assert_eq!(kept.gops, 2, "{kept:?}");
    rig.run(GOP);
    assert_eq!(first.status(), kept, "nothing more once detached");

    // The next pipeline: its own encoder session, on the same store.
    rig.tap = Rig::tap(&rig.hook, &rig.clock);
    first
        .begin_shared(
            &rig.hook,
            vec![video_track(), audio_track(), audio_track()],
            vec![0, 2, 1],
            RATES,
        )
        .expect("again");
    assert_eq!(rig.hook.status().activations, 1, "the store stayed awake");
    rig.run(GOP);
    let clip = first.snapshot().expect("held");
    let video = clip.packets().iter().filter(|(track, _)| *track == 0);
    assert_eq!(video.count(), 30, "the new pipeline's alone");
}

#[test]
fn a_length_and_a_cap_changed_reach_the_shared_store() {
    let mut rig = Rig::new();
    let replay = replay(&rig, 1);
    rig.run(4 * GOP);
    replay.set_settings(ReplaySettings::new(10, 16 * MIB).unwrap());
    rig.run(8 * GOP);
    assert_eq!(rig.hook.status().store.expect("awake").capacity, 16 * MIB);
    assert!(replay.status().span >= Duration::from_secs(10));
}

#[test]
fn tracks_without_a_stored_track_each_are_refused() {
    let rig = Rig::new();
    let replay = ReplayBuffer::default();
    for stored in [vec![0], vec![1, 0], vec![]] {
        let refused =
            replay.begin_shared(&rig.hook, vec![video_track(), audio_track()], stored, RATES);
        assert!(matches!(refused, Err(ReplayError::Tracks)));
    }
    assert!(!rig.hook.status().active);
}

/// The packets of each track of `clip`.
fn counts(clip: &ReplayClip) -> Vec<usize> {
    (0..clip.tracks().len())
        .map(|wanted| {
            clip.packets()
                .iter()
                .filter(|(track, _)| *track == wanted)
                .count()
        })
        .collect()
}

fn defaults(clip: &ReplayClip) -> Vec<bool> {
    clip.tracks()[1..]
        .iter()
        .map(|track| matches!(track, TrackConfig::Audio(audio) if audio.default))
        .collect()
}

#[test]
fn a_clip_keeps_the_tracks_chosen_by_name_even_once_the_pipeline_is_gone() {
    let voice = AudioTrackId::from_raw(7);
    let game = AudioTrackId::from_raw(3);
    let mut rig = Rig::new();
    let replay = replay(&rig, 3);
    replay.name_tracks(vec![TapId::Track(voice), TapId::Track(game)]);
    rig.run(5 * GOP);
    // As once clips are turned off: nothing says what the tracks are but
    // the buffer.
    replay.detach();
    let clip = replay.snapshot().expect("held");
    let all = counts(&clip);
    assert_eq!(all.len(), 3);

    let kept = clip.clone().keeping(&RecordedTracks::All);
    assert_eq!(counts(&kept), all, "every track");
    let kept = clip.clone().keeping(&RecordedTracks::only([game]));
    assert_eq!(counts(&kept), [all[0], all[2]]);
    assert_eq!(defaults(&kept), [true], "the one left plays by default");
    assert_eq!(kept.duration(), clip.duration());
    // A choice that names nothing the buffer holds has no sound.
    let silent = clip
        .clone()
        .keeping(&RecordedTracks::only([AudioTrackId::from_raw(99)]));
    assert_eq!(counts(&silent), [all[0]]);

    // Tracks nobody named never go in a choice.
    replay.name_tracks(Vec::new());
    let unnamed = replay
        .snapshot()
        .expect("held")
        .keeping(&RecordedTracks::only([game, voice]));
    assert_eq!(counts(&unnamed), [all[0]]);
}

#[test]
fn a_shorter_clip_is_the_end_of_the_buffer_from_a_keyframe() {
    let mut rig = Rig::new();
    let replay = replay(&rig, 6);
    rig.run(9 * GOP + 10);
    let whole = replay.snapshot().expect("held");
    assert!(whole.duration() >= Duration::from_secs(6));

    let short = whole.clone().last(Duration::from_secs(2));
    // Two seconds, and the third of a second since the last keyframe
    // before them.
    assert!(short.duration() >= Duration::from_secs(2));
    assert!(short.duration() <= Duration::from_secs(3));
    let (track, first) = &short.packets()[0];
    assert_eq!((*track, first.is_keyframe, first.dts.ticks), (0, true, 0));
    let (long, cut) = (counts(&whole), counts(&short));
    assert_eq!(cut[0], 2 * 30 + 10);
    assert_eq!(cut[1], cut[2], "both audio tracks");
    assert!(cut[1] < long[1]);
    assert!(short
        .packets()
        .iter()
        .all(|(_, packet)| packet.pts.ticks >= 0));

    let longer = whole.clone().last(Duration::from_secs(60));
    assert_eq!(counts(&longer), long, "never more than is held");
}

/// Memory that is read as a file is, and counts what was read.
#[derive(Debug, Clone, Default)]
struct Counting(Arc<AtomicU64>);

#[derive(Debug)]
struct Counted(MemoryMedium, Arc<AtomicU64>);

impl PacketMediumSource for Counting {
    fn open(&self) -> Result<Box<dyn PacketMedium>, MediumError> {
        let medium = MemoryMedium::new(8 * MIB);
        Ok(Box::new(Counted(medium, Arc::clone(&self.0))))
    }
}

impl PacketMedium for Counted {
    fn capacity(&self) -> u64 {
        self.0.capacity()
    }

    fn allocated(&self) -> u64 {
        self.0.allocated()
    }

    fn write_at(&self, position: u64, bytes: &[u8]) -> Result<(), MediumError> {
        self.0.write_at(position, bytes)
    }

    fn read_at(&self, position: u64, out: &mut [u8]) -> Result<(), MediumError> {
        self.1.fetch_add(out.len() as u64, Ordering::Relaxed);
        self.0.read_at(position, out)
    }
}

/// Every packet of `clip`: its track, times and bytes.
fn plain(clip: &ReplayClip) -> Vec<(TrackIndex, Timestamp, Timestamp, bool, Bytes)> {
    clip.packets()
        .iter()
        .map(|(track, it)| (*track, it.pts, it.dts, it.is_keyframe, it.data.clone()))
        .collect()
}

/// A key's clip is read alone, not cut out of a copy of the whole buffer.
#[test]
fn the_last_seconds_are_those_of_the_whole_buffer_and_nothing_else_is_read() {
    let media = Counting::default();
    let mut rig = Rig::over(Arc::new(media.clone()));
    // Up to a frame late, as an encoder and a busy computer are: capture
    // times do not follow the times of the packets.
    rig.late = |frame| frame * 7_919 % 2_990;
    let replay = replay(&rig, 12);
    rig.run(17 * GOP + 11);
    let whole = replay.take().expect("held");
    assert!(whole.duration() >= Duration::from_secs(12));
    let lengths = (0..=140).map(|tenths| Duration::from_millis(tenths * 100));
    for length in lengths.chain([whole.duration(), Duration::from_nanos(1)]) {
        let expected = whole.clone().last(length);
        let clip = replay.take_last(Some(length)).expect("held");
        assert_eq!(clip.duration(), expected.duration(), "{length:?}");
        assert!(plain(&clip) == plain(&expected), "{length:?}");
    }

    let read = |length| {
        let before = media.0.load(Ordering::Relaxed);
        replay.take_last(length).expect("held");
        media.0.load(Ordering::Relaxed) - before
    };
    let (all, short) = (read(None), read(Some(Duration::from_secs(1))));
    // Up to two seconds of it, and those before that may hold its audio.
    assert!(short * 2 < all, "{short} of {all} bytes");
}

//! The replay buffer over a store larger than its memory cap (ADR-0404):
//! a save reads it as it writes, and its file follows the encoder's rate.

use std::sync::{Arc, Mutex};

use super::shared_tests::{Rig, GOP, RATES};
use super::tests::{audio_track, video_track};
use super::*;
use crate::ports::muxing::{Checkpoint, ContainerWriter};
use crate::ports::packet_store::{MediumError, PacketMedium, PacketMediumSource, StoreNeeds};
use crate::ports::recorder::RecordedTracks;
use crate::services::packet_store::MemoryMedium;
use openrecord_domain::ids::AudioTrackId;

/// The "disk": `per_kbps` bytes for each kilobit per second asked.
#[derive(Debug)]
pub(super) struct Disk {
    per_kbps: u64,
    refuses_more: bool,
}

impl PacketMediumSource for Disk {
    fn open(&self) -> Result<Box<dyn PacketMedium>, MediumError> {
        Err(MediumError::Failed("asked without needs".into()))
    }

    fn open_for(&self, needs: &StoreNeeds) -> Result<Box<dyn PacketMedium>, MediumError> {
        let replay = needs.replay.expect("held by the replay");
        let bytes = match replay.disk {
            Some(disk) if !disk.or_memory && self.refuses_more => {
                return Err(MediumError::Failed("no more room".into()));
            }
            Some(disk) => u64::from(disk.video_kbps) * self.per_kbps,
            None => replay.max_bytes,
        };
        Ok(Box::new(MemoryMedium::new(bytes)))
    }
}

/// What a file received: track, times and size of each packet.
type Written = Vec<(TrackIndex, i64, i64, bool, Vec<u8>)>;

#[derive(Debug, Default)]
struct Files(Arc<Mutex<Written>>);

#[derive(Debug)]
struct Writer(Arc<Mutex<Written>>);

impl MuxingPort for Files {
    fn supported_containers(&self) -> Vec<Container> {
        vec![Container::FMp4]
    }

    fn open(
        &self,
        _container: Container,
        _tracks: Vec<TrackConfig>,
        _sink: MuxSink,
    ) -> Result<Box<dyn ContainerWriter>, MuxError> {
        Ok(Box::new(Writer(Arc::clone(&self.0))))
    }
}

impl ContainerWriter for Writer {
    fn write_packet(&mut self, track: TrackIndex, packet: &EncodedPacket) -> Result<(), MuxError> {
        self.0.lock().unwrap().push((
            track,
            packet.pts.ticks,
            packet.dts.ticks,
            packet.is_keyframe,
            packet.data.to_vec(),
        ));
        Ok(())
    }

    fn checkpoint(&self) -> Checkpoint {
        Checkpoint {
            committed: MuxSummary::default(),
            keyframe_aligned: true,
        }
    }

    fn sync(&mut self) -> Result<(), MuxError> {
        Ok(())
    }

    fn finish(&mut self) -> Result<MuxSummary, MuxError> {
        Ok(MuxSummary::default())
    }
}

fn written(clip: &ReplayClip) -> (Written, Duration) {
    let files = Files::default();
    let sink: MuxSink = Box::<Vec<u8>>::default();
    let (_, duration) = clip.write(&files, Container::FMp4, sink).expect("written");
    let packets = std::mem::take(&mut *files.0.lock().unwrap());
    (packets, duration)
}

fn on_disk(rig: &Rig, seconds: u32) -> ReplayBuffer {
    let settings = ReplaySettings::new(seconds, MIB).unwrap().on_disk(true);
    let replay = ReplayBuffer::new(settings);
    let tracks = vec![video_track(), audio_track(), audio_track()];
    replay
        .begin_shared(&rig.hook, tracks, vec![0, 2, 1], RATES)
        .expect("on the program's store");
    replay
}

#[test]
fn a_save_from_the_disk_writes_what_a_copy_in_memory_would() {
    let disk = Disk {
        per_kbps: 40_000,
        refuses_more: false,
    };
    let mut rig = Rig::over(Arc::new(disk));
    let replay = on_disk(&rig, 6);
    let voice = AudioTrackId::from_raw(7);
    let game = AudioTrackId::from_raw(3);
    replay.name_tracks(vec![TapId::Track(voice), TapId::Track(game)]);
    assert!(matches!(replay.take(), Err(ReplayError::Empty)));
    assert!(matches!(replay.storage(), ClipStorage::Disk { bytes } if bytes == 9_600_000));
    rig.run(9 * GOP + 10);

    let copy = replay.snapshot().expect("held");
    let read = replay.take().expect("held");
    assert!(read.packets().is_empty(), "left on the disk");
    assert!(!copy.packets().is_empty());
    assert_eq!(read.duration(), copy.duration());
    assert!(read.estimate() >= copy.estimate());

    // The pipeline goes on for as long as the save takes.
    let asked = [
        (copy.clone(), read.clone()),
        (
            copy.clone().last(Duration::from_secs(2)),
            read.clone().last(Duration::from_secs(2)),
        ),
        (
            copy.clone().last(Duration::from_secs(60)),
            read.clone().last(Duration::from_secs(60)),
        ),
        (
            copy.keeping(&RecordedTracks::only([game])),
            read.keeping(&RecordedTracks::only([game])),
        ),
    ];
    rig.run(5 * GOP);
    for (copy, read) in &asked {
        assert_eq!(read.tracks().len(), copy.tracks().len());
        assert_eq!(read.duration(), copy.duration());
        let (expected, copied) = written(copy);
        let (packets, lasted) = written(read);
        assert_eq!(lasted, copied);
        assert_eq!(packets.len(), expected.len());
        assert!(packets == expected, "the same packets in the same order");
        assert_eq!((packets[0].0, packets[0].2, packets[0].3), (0, 0, true));
    }
}

/// A clip in memory is not copied: the store goes on in other memory, and
/// writes over everything the clip holds while it is still to be saved.
#[test]
fn a_save_from_memory_writes_what_a_copy_would_whatever_the_store_does_meanwhile() {
    let disk = Disk {
        per_kbps: 0,
        refuses_more: false,
    };
    let mut rig = Rig::over(Arc::new(disk));
    rig.late = |frame| frame * 7_919 % 2_990;
    let replay = ReplayBuffer::new(ReplaySettings::new(12, MIB).unwrap());
    let tracks = vec![video_track(), audio_track(), audio_track()];
    replay
        .begin_shared(&rig.hook, tracks, vec![0, 2, 1], RATES)
        .expect("on the program's store");
    let voice = AudioTrackId::from_raw(7);
    let game = AudioTrackId::from_raw(3);
    replay.name_tracks(vec![TapId::Track(voice), TapId::Track(game)]);
    assert!(matches!(replay.take(), Err(ReplayError::Empty)));
    rig.run(16 * GOP + 10);

    let copy = replay.snapshot().expect("held");
    let whole = replay.take().expect("held");
    assert!(whole.packets().is_empty(), "nothing was copied");
    let mut asked = vec![(
        copy.clone().keeping(&RecordedTracks::only([game])),
        whole.clone().keeping(&RecordedTracks::only([game])),
    )];
    for tenths in (0..=130).step_by(3) {
        let length = Duration::from_millis(tenths * 100);
        let expected = copy.clone().last(length);
        asked.push((expected.clone(), replay.take_last(Some(length)).unwrap()));
        asked.push((expected, whole.clone().last(length)));
    }
    asked.push((copy, whole));

    let store = rig.hook.store().expect("awake");
    let before = store.stats().newest;
    rig.run(40 * GOP);
    let stats = store.stats();
    assert!(stats.newest - before > stats.capacity, "written over");
    assert!(stats.allocated <= stats.capacity);
    drop(store);
    replay.end();
    assert!(!rig.hook.status().active, "the clips hold no store");
    for (copy, frozen) in &asked {
        assert_eq!(frozen.duration(), copy.duration());
        assert_eq!(frozen.estimate(), copy.estimate());
        assert!(written(frozen) == written(copy), "{:?}", copy.duration());
    }
}

#[test]
fn a_save_goes_on_once_the_buffer_let_go_of_the_store() {
    let disk = Disk {
        per_kbps: 40_000,
        refuses_more: false,
    };
    let mut rig = Rig::over(Arc::new(disk));
    let replay = on_disk(&rig, 3);
    rig.run(5 * GOP);
    let clip = replay.take().expect("held");
    let length = clip.duration();
    replay.end();
    assert!(rig.hook.status().active, "the save still reads it");
    let (packets, duration) = written(&clip);
    assert_eq!(duration, length);
    assert!(packets.len() > 90, "{}", packets.len());
    drop(clip);
    assert!(!rig.hook.status().active, "the file goes with the save");
}

#[test]
fn the_file_is_made_larger_once_the_encoder_writes_more_than_was_expected() {
    // Room for about two of the four seconds.
    let small = |refuses_more| {
        Arc::new(Disk {
            per_kbps: 300,
            refuses_more,
        })
    };
    let mut rig = Rig::over(small(false));
    let replay = on_disk(&rig, 4);
    let settings = replay.settings();
    rig.run(8 * GOP);
    let short = replay.take().map_or(Duration::ZERO, |clip| clip.duration());
    assert!(short < Duration::from_secs(4), "{short:?}");
    for _ in 0..4 {
        replay.follow(settings);
        rig.run(6 * GOP);
    }
    let long = replay.take().expect("held").duration();
    assert!(long >= Duration::from_secs(4), "{long:?}");
    assert_eq!(replay.settings(), settings);

    // A disk with no more room leaves the file, which holds less.
    let mut rig = Rig::over(small(true));
    let replay = on_disk(&rig, 4);
    rig.run(8 * GOP);
    let before = replay.storage();
    replay.follow(settings);
    rig.run(GOP);
    assert_eq!(replay.storage(), before);
    assert!(replay.snapshot().is_ok(), "clips go on");
}

#[test]
fn a_store_of_its_own_says_that_it_is_in_memory_though_the_disk_was_asked() {
    let replay = ReplayBuffer::new(ReplaySettings::default().on_disk(true));
    replay.begin(vec![video_track()]).unwrap();
    assert!(matches!(replay.storage(), ClipStorage::Refused(_)));
    replay.set_settings(ReplaySettings::default());
    assert_eq!(replay.storage(), ClipStorage::Memory);
}

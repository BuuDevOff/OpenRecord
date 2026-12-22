//! A replay save under its free-space watch (ADR-0261): an emergency
//! reserve file of its own in the recordings folder (`FsEmergencyReserve`,
//! made small here) while the save writes, given back when a write finds
//! the disk full so the file finishes, and none left after the save.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use openrecord_application::ports::muxing::{DataSync, SyncWrite};
use openrecord_application::services::recorder_space::OutputSpaceWatch;
use openrecord_storage::FsEmergencyReserve;

use super::*;

/// Small, as the save writes it.
const RESERVE: u64 = 64 * 1024;

/// The reserve files in `dir`.
fn reserves_in(dir: &Path) -> Vec<String> {
    fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with(".openrecord-reserve-"))
        .collect()
}

/// A replay's file on a volume that is full while `full` is set and a
/// reserve file holds room in the folder: such a write fails as on a
/// full volume and writes nothing. It says whether a reserve was there
/// while it wrote.
struct FillingVolume {
    inner: MuxSink,
    dir: PathBuf,
    full: bool,
    refused: Arc<AtomicU64>,
    saw_reserve: Arc<AtomicBool>,
}

impl FillingVolume {
    fn check(&self) -> io::Result<()> {
        let reserved = !reserves_in(&self.dir).is_empty();
        if reserved {
            self.saw_reserve.store(true, Ordering::SeqCst);
        }
        if self.full && reserved {
            self.refused.fetch_add(1, Ordering::SeqCst);
            return Err(io::ErrorKind::StorageFull.into());
        }
        Ok(())
    }
}

impl io::Write for FillingVolume {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.check()?;
        self.inner.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

impl SyncWrite for FillingVolume {
    fn sync_data(&mut self) -> io::Result<()> {
        self.inner.sync_data()
    }

    fn sync_handle(&self) -> io::Result<Option<Box<dyn DataSync>>> {
        self.inner.sync_handle()
    }
}

/// A volume that refuses every write as full.
struct FullVolume;

impl io::Write for FullVolume {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(io::ErrorKind::StorageFull.into())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl SyncWrite for FullVolume {
    fn sync_data(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct Run {
    saver: ReplaySaver,
    refused: Arc<AtomicU64>,
    saw_reserve: Arc<AtomicBool>,
}

/// A save of two seconds into `scratch`, on a volume full from the start
/// when `full`, watched with a real reserve file.
fn watched_save(scratch: &Scratch, full: bool) -> Run {
    let refused = Arc::new(AtomicU64::new(0));
    let saw_reserve = Arc::new(AtomicBool::new(false));
    let watch = OutputSpaceWatch::new(space(PLENTY), Arc::new(FsEmergencyReserve))
        .with_reserve_bytes(RESERVE)
        .with_interval(Duration::from_millis(5));
    let volume = {
        let (dir, refused, saw_reserve) = (
            scratch.0.clone(),
            Arc::clone(&refused),
            Arc::clone(&saw_reserve),
        );
        Box::new(move |inner: MuxSink| -> MuxSink {
            Box::new(FillingVolume {
                inner,
                dir: dir.clone(),
                full,
                refused: Arc::clone(&refused),
                saw_reserve: Arc::clone(&saw_reserve),
            })
        })
    };
    let saver = saver(
        outputs_with(Some(filled(VideoCodec::Av1))),
        folder(&scratch.0, RecordingContainer::FragmentedMp4),
        space(PLENTY),
        Arc::new(LineMuxer::default()),
    )
    .with_space_watch(Arc::new(watch))
    .with_volume(volume);
    Run {
        saver,
        refused,
        saw_reserve,
    }
}

/// Every video line of the clip, in order.
fn video_lines(path: &Path) -> usize {
    fs::read_to_string(path)
        .unwrap()
        .lines()
        .filter(|line| line.rsplit(' ').nth(1) == Some("0"))
        .count()
}

#[test]
fn a_save_holds_a_reserve_of_its_own_while_it_writes_and_leaves_none() {
    let scratch = Scratch::new("space-held");
    let run = watched_save(&scratch, false);
    let saved = run.saver.save().expect("the replay is saved");
    assert!(
        run.saw_reserve.load(Ordering::SeqCst),
        "no reserve while it wrote"
    );
    assert_eq!(run.refused.load(Ordering::SeqCst), 0);
    assert_eq!(reserves_in(&scratch.0), Vec::<String>::new());
    assert_eq!(video_lines(&saved.path), 60);
}

#[test]
fn a_disk_full_mid_save_gives_the_reserve_back_and_the_replay_is_whole() {
    let scratch = Scratch::new("space-full");
    let run = watched_save(&scratch, true);
    let saved = run
        .saver
        .save()
        .expect("the replay is saved in the reserve");
    assert!(
        run.refused.load(Ordering::SeqCst) >= 1,
        "no write was refused"
    );
    assert_eq!(reserves_in(&scratch.0), Vec::<String>::new());
    let text = fs::read_to_string(&saved.path).unwrap();
    assert_eq!(saved.bytes, text.len() as u64);
    assert_eq!(video_lines(&saved.path), 60, "{text}");
    assert_eq!(
        scratch.files(),
        vec!["Replay 2026-12-22 14-03-05.mp4".to_owned()]
    );
}

#[test]
fn a_disk_still_full_after_the_reserve_says_so_and_leaves_nothing() {
    let scratch = Scratch::new("space-still-full");
    let watch = OutputSpaceWatch::new(space(PLENTY), Arc::new(FsEmergencyReserve))
        .with_reserve_bytes(RESERVE)
        .with_interval(Duration::from_millis(5));
    let saver = saver(
        outputs_with(Some(filled(VideoCodec::Av1))),
        folder(&scratch.0, RecordingContainer::FragmentedMp4),
        space(PLENTY),
        Arc::new(LineMuxer::default()),
    )
    .with_space_watch(Arc::new(watch))
    .with_volume(Box::new(|_: MuxSink| -> MuxSink { Box::new(FullVolume) }));
    let refused = saver.save();
    assert_eq!(refused, Err(ReplaySaveError::Full));
    assert_eq!(scratch.files(), Vec::<String>::new(), "nothing is left");
    let said = ReplaySaveError::Full.to_string();
    assert!(said.contains("disk filled up"), "{said}");
}

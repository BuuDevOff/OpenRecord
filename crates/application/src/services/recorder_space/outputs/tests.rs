//! The free-space watch of the outputs beside a recording, over the
//! stand-ins: a fake free-space reader and reserves held as counters.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::*;
use crate::cancellation::cancellation_pair;
use crate::ports::muxing::SyncWrite;
use crate::ports::volume_space::{VolumeSpace, VolumeSpaceError};
use crate::stand_ins::{InMemoryEmergencyReserve, InMemoryVolumeSpace};

const GIB: u64 = 1024 * 1024 * 1024;
const MIB: u64 = 1024 * 1024;

fn free(available: u64) -> VolumeSpace {
    VolumeSpace {
        available,
        total: 1024 * GIB,
    }
}

fn folder() -> PathBuf {
    PathBuf::from("recordings")
}

struct Rig {
    probe: Arc<InMemoryVolumeSpace>,
    reserves: InMemoryEmergencyReserve,
    watch: OutputSpaceWatch,
}

fn rig(available: u64) -> Rig {
    let probe = Arc::new(InMemoryVolumeSpace::new(Ok(free(available))));
    let reserves = InMemoryEmergencyReserve::new();
    let watch = OutputSpaceWatch::new(probe.clone(), Arc::new(reserves.clone()))
        .with_interval(Duration::from_millis(5));
    Rig {
        probe,
        reserves,
        watch,
    }
}

/// Waits generously: the machine may be loaded.
fn wait_until(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// A file on a volume that is full while the reserve is held.
struct Volume {
    reserves: InMemoryEmergencyReserve,
    written: Arc<Mutex<Vec<u8>>>,
}

impl Write for Volume {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.reserves.held() > 0 {
            return Err(io::Error::from(io::ErrorKind::StorageFull));
        }
        lock(&self.written).extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl SyncWrite for Volume {
    fn sync_data(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn an_output_to_finish_holds_the_reserve_until_it_is_written() {
    let rig = rig(100 * GIB);
    let watched = rig.watch.finish(&folder(), 10 * MIB);
    assert_eq!(rig.reserves.held(), DEFAULT_RESERVE_BYTES);
    // Read again and again while it is written, off the writer's thread.
    wait_until("a few reads", || rig.probe.asked().len() >= 4);
    assert!(!watched.cancel().is_cancelled());
    assert_eq!(watched.finish(), OutputEnd::default());
    assert_eq!(rig.reserves.held(), 0, "the end gives it back");
    let asked = rig.probe.asked().len();
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(rig.probe.asked().len(), asked, "no read after the end");
    assert!(rig.probe.asked().iter().all(|asked| asked == &folder()));
}

#[test]
fn a_read_under_the_stop_level_gives_the_reserve_back_and_the_output_finishes() {
    let rig = rig(100 * GIB);
    let watched = rig.watch.finish(&folder(), 10 * MIB);
    assert!(rig.reserves.held() > 0);
    rig.probe.set(Ok(free(GIB / 2)));
    wait_until("the reserve given back", || rig.reserves.held() == 0);
    // Never cancelled: the output goes on in the reserve's room.
    std::thread::sleep(Duration::from_millis(30));
    assert!(!watched.cancel().is_cancelled());
    assert_eq!(
        watched.finish(),
        OutputEnd {
            ran_out: true,
            reserve_given_back: true,
        }
    );
    assert_eq!(rig.reserves.counts(), (1, 1));
}

#[test]
fn a_full_write_of_an_output_gets_its_reserve_back_and_is_written_once() {
    let rig = rig(100 * GIB);
    let watched = rig.watch.finish(&folder(), 10 * MIB);
    assert!(rig.reserves.held() > 0);
    let written = Arc::default();
    let mut sink = watched.valve().back_sink(Box::new(Volume {
        reserves: rig.reserves.clone(),
        written: Arc::clone(&written),
    }));
    sink.write_all(b"the clip").unwrap();
    sink.write_all(b" and its index").unwrap();
    assert_eq!(&*lock(&written), b"the clip and its index");
    assert_eq!(rig.reserves.held(), 0);
    drop(sink);
    assert_eq!(
        watched.finish(),
        OutputEnd {
            ran_out: true,
            reserve_given_back: true,
        }
    );
}

#[test]
fn no_reserve_is_held_when_the_output_and_the_reserve_would_reach_the_stop_level() {
    let critical = SpaceThresholds::DEFAULT.critical_floor;
    let output = 100 * MIB;
    let rig = rig(critical + output + DEFAULT_RESERVE_BYTES - 1);
    let watched = rig.watch.finish(&folder(), output);
    assert_eq!(rig.reserves.held(), 0);
    assert_eq!(rig.reserves.counts(), (0, 0));
    // Still watched.
    wait_until("a read", || rig.probe.asked().len() >= 3);
    assert_eq!(watched.finish(), OutputEnd::default());

    // One byte more and it is held.
    let rig = self::rig(critical + output + DEFAULT_RESERVE_BYTES);
    let watched = rig.watch.finish(&folder(), output);
    assert_eq!(rig.reserves.held(), DEFAULT_RESERVE_BYTES);
    drop(watched);
    assert_eq!(rig.reserves.held(), 0, "a drop gives it back too");
}

#[test]
fn a_copy_holds_no_reserve_and_is_cancelled_under_the_stop_level() {
    let rig = rig(100 * GIB);
    let (_user, cancel) = cancellation_pair();
    let watched = rig.watch.abandon(&folder(), 10 * GIB, &cancel);
    assert_eq!(rig.reserves.counts(), (0, 0), "no reserve for a copy");
    wait_until("a few reads", || rig.probe.asked().len() >= 3);
    assert!(!watched.cancel().is_cancelled());
    rig.probe.set(Ok(free(GIB / 2)));
    wait_until("the copy cancelled", || watched.cancel().is_cancelled());
    assert!(!cancel.is_cancelled(), "the user's token is the user's");
    assert_eq!(
        watched.finish(),
        OutputEnd {
            ran_out: true,
            reserve_given_back: false,
        }
    );
}

#[test]
fn the_users_cancel_reaches_a_watched_copy() {
    let rig = rig(100 * GIB);
    let (user, cancel) = cancellation_pair();
    let watched = rig.watch.abandon(&folder(), GIB, &cancel);
    assert!(!watched.cancel().is_cancelled());
    user.cancel();
    wait_until("the copy cancelled", || watched.cancel().is_cancelled());
    // The watch reads on until the copy ends.
    let asked = rig.probe.asked().len();
    wait_until("another read", || rig.probe.asked().len() > asked);
    assert_eq!(watched.finish(), OutputEnd::default());
}

#[test]
fn a_copy_that_starts_under_the_stop_level_is_cancelled_before_it_writes() {
    let rig = rig(GIB / 2);
    let (_user, cancel) = cancellation_pair();
    let watched = rig.watch.abandon(&folder(), MIB, &cancel);
    assert!(watched.cancel().is_cancelled());
    assert!(watched.finish().ran_out);

    // An output to finish is written anyway, without a reserve.
    let watched = rig.watch.finish(&folder(), MIB);
    assert!(!watched.cancel().is_cancelled());
    assert_eq!(rig.reserves.counts(), (0, 0));
    assert!(watched.finish().ran_out);
}

#[test]
fn space_that_cannot_be_read_leaves_the_output_unwatched() {
    let rig = rig(100 * GIB);
    rig.probe.set(Err(VolumeSpaceError::Unreadable));
    let (user, cancel) = cancellation_pair();
    let watched = rig.watch.abandon(&folder(), MIB, &cancel);
    let asked = rig.probe.asked().len();
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(rig.probe.asked().len(), asked, "no thread reads");
    user.cancel();
    assert!(
        watched.cancel().is_cancelled(),
        "the user's cancel still counts"
    );
    assert_eq!(watched.finish(), OutputEnd::default());

    let watched = rig.watch.finish(&folder(), MIB);
    assert_eq!(rig.reserves.counts(), (0, 0));
    assert!(!watched.cancel().is_cancelled());
    assert_eq!(watched.finish(), OutputEnd::default());
}

#[test]
fn the_levels_are_read_before_each_output() {
    let probe = Arc::new(InMemoryVolumeSpace::new(Ok(free(10 * GIB))));
    let reserves = InMemoryEmergencyReserve::new();
    let floors = Arc::new(Mutex::new(SpaceThresholds::DEFAULT));
    let source = {
        let floors = Arc::clone(&floors);
        Arc::new(move || *lock(&floors))
    };
    let watch = OutputSpaceWatch::new(probe, Arc::new(reserves))
        .with_interval(Duration::from_millis(5))
        .with_thresholds(source);
    let (_user, cancel) = cancellation_pair();
    let watched = watch.abandon(Path::new("recordings"), MIB, &cancel);
    assert!(!watched.cancel().is_cancelled());
    drop(watched);
    // A stop level above the free space: the next copy does not write.
    *lock(&floors) = SpaceThresholds {
        low_floor: 40 * GIB,
        critical_floor: 20 * GIB,
        ..SpaceThresholds::DEFAULT
    };
    let watched = watch.abandon(Path::new("recordings"), MIB, &cancel);
    assert!(watched.cancel().is_cancelled());
}

#[test]
fn a_smaller_reserve_can_be_asked_for() {
    let probe = Arc::new(InMemoryVolumeSpace::new(Ok(free(100 * GIB))));
    let reserves = InMemoryEmergencyReserve::new();
    let watch =
        OutputSpaceWatch::new(probe, Arc::new(reserves.clone())).with_reserve_bytes(64 * 1024);
    let watched = watch.finish(&folder(), MIB);
    assert_eq!(reserves.held(), 64 * 1024);
    let _ = watched.finish();
    let none = OutputSpaceWatch::new(
        Arc::new(InMemoryVolumeSpace::new(Ok(free(100 * GIB)))),
        Arc::new(reserves.clone()),
    )
    .with_reserve_bytes(0);
    let watched = none.finish(&folder(), MIB);
    assert_eq!(reserves.held(), 0);
    let _ = watched.finish();
}

#[test]
fn debug_names_no_folder() {
    let rig = rig(100 * GIB);
    let printed = format!("{:?}", rig.watch);
    assert!(!printed.contains("recordings"), "{printed}");
    let watched = rig.watch.finish(&folder(), MIB);
    let printed = format!("{watched:?}");
    assert!(!printed.contains("recordings"), "{printed}");
}

//! The writer and readers on their own threads over a small medium that
//! wraps hundreds of times: a reader gets exact records or is told it
//! was overrun, never stale or torn bytes, and the writer never waits for
//! a reader to move.

use std::sync::atomic::AtomicBool;
use std::thread;

use super::*;

#[test]
fn readers_on_other_threads_read_exact_records_or_are_overrun() {
    const FRAMES: i64 = 20_000;
    let capacity = 32 * 1024;
    let (store, mut writer) = store(capacity, 512);
    writer.begin_epoch(vec![video_track()]).expect("epoch");
    let done = Arc::new(AtomicBool::new(false));
    let readers: Vec<_> = (0..3)
        .map(|reader| {
            let mut cursor = store.open_cursor(StreamDelay::OFF).expect("cursor");
            let done = Arc::clone(&done);
            thread::spawn(move || {
                let mut buf = Vec::new();
                let (mut packets, mut overruns) = (0_u64, 0_u64);
                let mut last: Option<i64> = None;
                loop {
                    match cursor.next(&mut buf) {
                        Ok(Read::Packet(read)) => {
                            let index = (read.capture.ticks - captured(0).ticks) / FRAME_NS;
                            let size = usize::try_from(index % 700).unwrap();
                            assert_eq!(buf, payload(index, size), "reader {reader}, frame {index}");
                            assert!(last.is_none_or(|last| index > last), "in order");
                            last = Some(index);
                            packets += 1;
                        }
                        Ok(Read::Epoch(_)) => {}
                        Ok(Read::Pending) => {
                            if done.load(Ordering::Acquire) {
                                return (packets, overruns);
                            }
                            thread::yield_now();
                        }
                        Ok(Read::Gap(_)) => panic!("no gap was written"),
                        Err(StoreError::Overrun { .. }) => {
                            overruns += 1;
                            cursor.seek_oldest();
                        }
                        Err(error) => panic!("reader {reader}: {error}"),
                    }
                    // The slowest reader dawdles to be overrun.
                    if reader == 2 && packets % 64 == 0 {
                        thread::sleep(Duration::from_micros(200));
                    }
                }
            })
        })
        .collect();
    for index in 0..FRAMES {
        let size = usize::try_from(index % 700).unwrap();
        writer
            .append(0, &frame(index, size), captured(index))
            .expect("append");
    }
    done.store(true, Ordering::Release);
    let results: Vec<_> = readers
        .into_iter()
        .map(|reader| reader.join().expect("reader"))
        .collect();
    assert!(results.iter().all(|(packets, _)| *packets > 0));
    let stats = store.stats();
    assert!(stats.newest > 100 * capacity, "the medium wrapped often");
    assert!(stats.held_bytes <= capacity);
    assert_eq!(
        stats.overruns,
        results.iter().map(|(_, overruns)| overruns).sum::<u64>()
    );
}

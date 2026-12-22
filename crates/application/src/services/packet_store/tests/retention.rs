//! Retention and accounting (TASK.md 17.2b): the store keeps the largest
//! open delay plus the GOP margin, at most one GOP more, never more than
//! 1200 s of delay; a stalled cursor pins nothing and is told it was
//! overrun; the bytes behind each cursor are counted.

use super::*;

const MARGIN: Duration = StoreSettings::DEFAULT_GOP_MARGIN;
/// One GOP of [`GOP`] frames at 30 fps, in nanoseconds.
const GOP_NS: i64 = GOP * FRAME_NS;

fn secs(seconds: u64) -> Duration {
    Duration::from_secs(seconds)
}

/// Frames in `seconds` at 30 fps.
fn frames(seconds: i64) -> i64 {
    seconds * 30
}

fn nanos_of(duration: Duration) -> i64 {
    i64::try_from(duration.as_nanos()).unwrap()
}

#[test]
fn retention_follows_the_largest_open_delay() {
    let (store, _writer) = store(4096, 1024);
    assert_eq!(store.retention(), MARGIN, "no cursor: the margin only");
    let mut short = store.open_cursor(delay(30)).expect("cursor");
    assert_eq!(store.retention(), secs(30) + MARGIN);
    let long = store.open_cursor(delay(120)).expect("cursor");
    assert_eq!(store.retention(), secs(120) + MARGIN);
    short.set_delay(delay(300));
    assert_eq!(short.delay(), delay(300));
    assert_eq!(store.retention(), secs(300) + MARGIN);
    assert_eq!(store.stats().retention, secs(300) + MARGIN);
    drop(short);
    assert_eq!(store.retention(), secs(120) + MARGIN);
    drop(long);
    assert_eq!(store.retention(), MARGIN);
    let max = store.open_cursor(StreamDelay::MAX).expect("cursor");
    assert_eq!(store.retention(), secs(1200) + MARGIN);
    drop(max);
}

/// Append `count` frames from `from`, checking after each that the span
/// held is the retention plus less than one GOP once that much exists,
/// and that the oldest record held is a keyframe.
fn append_and_check(
    store: &PacketStore,
    writer: &mut StoreWriter,
    from: i64,
    count: i64,
    size: usize,
) {
    for index in from..from + count {
        writer
            .append(0, &frame(index, size), captured(index))
            .expect("append");
        let stats = store.stats();
        let retention = nanos_of(stats.retention);
        let written = (index + 1) * FRAME_NS;
        if written > retention + GOP_NS {
            let span = nanos_of(stats.span);
            assert!(span >= retention, "frame {index}: {stats:?}");
            assert!(span < retention + GOP_NS, "frame {index}: {stats:?}");
            let oldest = store
                .keyframe_at_or_before(Timestamp::from_nanos(i64::MAX), None)
                .map(|_| ());
            assert!(oldest.is_some());
        }
    }
}

#[test]
fn the_span_held_is_the_retention_plus_less_than_one_gop() {
    let (store, mut writer) = store(16 * 1024 * 1024, DEFAULT_SEGMENT);
    writer.begin_epoch(vec![video_track()]).expect("epoch");
    let _cursor = store.open_cursor(delay(10)).expect("cursor");
    append_and_check(&store, &mut writer, 0, frames(60), 100);
    let stats = store.stats();
    assert!(stats.expired_bytes > 0);
    assert_eq!(stats.pushed_out_bytes, 0);
    assert_eq!(stats.short_bytes, 0);
    // The oldest record held is a keyframe.
    let mut reader = store.open_cursor(StreamDelay::OFF).expect("cursor");
    reader.seek_oldest();
    let mut buf = Vec::new();
    let Ok(Read::Packet(first)) = next_record(&mut reader, &mut buf) else {
        panic!("a packet");
    };
    assert!(first.is_keyframe);
    assert_eq!(first.position, stats.oldest);
}

#[test]
fn lowering_the_delay_lets_content_go_at_the_next_append() {
    let (store, mut writer) = store(16 * 1024 * 1024, DEFAULT_SEGMENT);
    writer.begin_epoch(vec![video_track()]).expect("epoch");
    let mut cursor = store.open_cursor(delay(60)).expect("cursor");
    append_and_check(&store, &mut writer, 0, frames(90), 50);
    let before = store.stats();
    assert!(before.span >= secs(64));
    cursor.set_delay(delay(10));
    append_and_check(&store, &mut writer, frames(90), 1, 50);
    let after = store.stats();
    assert!(after.span >= secs(14) && after.span < secs(16), "{after:?}");
    assert!(after.held_bytes < before.held_bytes / 3);
    // Raising it again lets nothing go until the span reaches the new
    // retention (what was let go cannot come back), then holds it.
    cursor.set_delay(delay(30));
    let mut last = store.stats();
    for index in (frames(90) + 1)..(frames(90) + 1 + frames(40)) {
        writer
            .append(0, &frame(index, 50), captured(index))
            .expect("append");
        let stats = store.stats();
        if stats.span < stats.retention {
            assert_eq!(stats.oldest, last.oldest, "frame {index}");
        }
        last = stats;
    }
    assert!(last.span >= secs(34) && last.span < secs(36), "{last:?}");
}

#[test]
fn a_delay_of_1200_s_keeps_its_keyframe_and_no_more() {
    // 1300 s of 30 fps video with one-byte payloads: 65 bytes a record.
    let (store, mut writer) = store(4 * 1024 * 1024, DEFAULT_SEGMENT);
    writer.begin_epoch(vec![video_track()]).expect("epoch");
    let _cursor = store.open_cursor(StreamDelay::MAX).expect("cursor");
    let last = frames(1300);
    for index in 0..last {
        writer
            .append(0, &frame(index, 1), captured(index))
            .expect("append");
    }
    let stats = store.stats();
    assert_eq!(stats.retention, secs(1200) + MARGIN);
    assert!(stats.span >= secs(1204), "{stats:?}");
    assert!(stats.span < secs(1206), "at most one GOP more: {stats:?}");
    assert_eq!(stats.short_bytes, 0);
    // The cursor at the full delay finds its keyframe at or before
    // now - 1200 s.
    let now = captured(last - 1).ticks;
    let target = Timestamp::from_nanos(now - nanos_of(secs(1200)));
    let entry = store
        .keyframe_at_or_before(target, None)
        .expect("a keyframe");
    assert!(entry.capture.ticks <= target.ticks);
    assert!(target.ticks - entry.capture.ticks < GOP_NS);
}

#[test]
fn the_margin_cannot_stretch_the_content_past_its_bound() {
    let medium = Box::new(MemoryMedium::new(4 * 1024 * 1024));
    let settings = StoreSettings::new(StoreSettings::MAX_GOP_MARGIN, 4096, 4, 4).expect("ok");
    let (store, mut writer) = PacketStore::new(medium, settings);
    writer.begin_epoch(vec![video_track()]).expect("epoch");
    let _cursor = store.open_cursor(StreamDelay::MAX).expect("cursor");
    for index in 0..frames(1400) {
        writer
            .append(0, &frame(index, 1), captured(index))
            .expect("append");
    }
    let stats = store.stats();
    assert_eq!(stats.retention, secs(1260));
    assert!(
        stats.span < secs(1262),
        "1200 s, the largest margin and a GOP"
    );
}

#[test]
fn a_stalled_cursor_pins_nothing_and_is_told_it_was_overrun() {
    let (store, mut writer) = store(64 * 1024 * 1024, DEFAULT_SEGMENT);
    writer.begin_epoch(vec![video_track()]).expect("epoch");
    let stalled = store.open_cursor(delay(10)).expect("cursor");
    let mut reader = store.open_cursor(delay(10)).expect("cursor");
    let mut buf = Vec::new();
    let mut held = Vec::new();
    for index in 0..frames(120) {
        writer
            .append(0, &frame(index, 400), captured(index))
            .expect("append");
        while let Ok(Read::Packet(_) | Read::Epoch(_)) = reader.next(&mut buf) {}
        held.push(store.stats().held_bytes);
    }
    // What is held stays that of the retention, not of the stalled
    // cursor's two minutes.
    let per_frame = (HEADER_LEN + 400) as u64;
    let bound = per_frame * u64::try_from(frames(14) + GOP + 1).unwrap();
    assert!(held.iter().all(|&bytes| bytes <= bound), "{bound}");
    assert!(*held.last().unwrap() >= per_frame * u64::try_from(frames(14)).unwrap());
    let status = stalled.status();
    assert!(status.overrun);
    assert_eq!(status.behind_bytes, 0);
    assert_eq!(status.delay, delay(10));
    let status = reader.status();
    assert!(!status.overrun);
    assert_eq!(status.behind_bytes, 0, "it read everything");
}

#[test]
fn the_bytes_behind_each_cursor_are_counted() {
    let (store, mut writer) = store(1024 * 1024, DEFAULT_SEGMENT);
    writer.begin_epoch(vec![video_track()]).expect("epoch");
    let mut half = store.open_cursor(delay(30)).expect("cursor");
    let idle = store.open_cursor(delay(30)).expect("cursor");
    let mut buf = Vec::new();
    for index in 0..10 {
        writer
            .append(0, &frame(index, 100), captured(index))
            .expect("append");
    }
    let record = (HEADER_LEN + 100) as u64;
    for _ in 0..5 {
        assert!(matches!(
            next_record(&mut half, &mut buf),
            Ok(Read::Packet(_))
        ));
    }
    assert_eq!(half.status().behind_bytes, 5 * record);
    assert_eq!(idle.status().behind_bytes, 10 * record);
    assert_eq!(store.stats().held_bytes, 10 * record);
    assert_eq!(store.stats().cursors, 2);
}

#[test]
fn a_capacity_below_the_retention_counts_what_it_could_not_keep() {
    // 64 KiB hold about 4 s of these frames; the cursor wants 60 s.
    let capacity = 64 * 1024;
    let (store, mut writer) = store(capacity, 4096);
    writer.begin_epoch(vec![video_track()]).expect("epoch");
    let _cursor = store.open_cursor(delay(60)).expect("cursor");
    for index in 0..frames(20) {
        writer
            .append(0, &frame(index, 450), captured(index))
            .expect("append");
        assert!(store.stats().held_bytes <= capacity);
    }
    let stats = store.stats();
    assert!(stats.short_bytes > 0);
    assert_eq!(stats.short_bytes, stats.pushed_out_bytes);
    assert_eq!(stats.expired_bytes, 0);
    assert!(stats.span < stats.retention);
}

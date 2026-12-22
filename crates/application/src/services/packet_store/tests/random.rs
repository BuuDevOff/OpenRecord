//! Seeded random runs against a plain model: random sizes, tracks, gaps,
//! epochs and delays, cursors reading at random paces and seeking at
//! random. After every step the store holds at most its capacity, its
//! oldest position is a record boundary, and every read gives exactly
//! the record the model wrote at that position, in order, or says the
//! cursor was overrun when, and only when, its position is no longer
//! held. The generator is a xorshift64* written here, so no
//! property-testing crate is needed and every failure names its seed.

use std::collections::BTreeMap;

use super::*;

const SEEDS: u64 = 60;
const STEPS: usize = 1500;

/// xorshift64* (Vigna, 2016).
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    #[allow(clippy::cast_possible_truncation)] // the result is below `n`
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }
}

/// What the model remembers of a record.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Written {
    Packet {
        epoch: Epoch,
        track: TrackIndex,
        capture: Timestamp,
        data: Vec<u8>,
        keyframe: bool,
    },
    Gap {
        epoch: Epoch,
        dropped: u32,
        capture: Timestamp,
    },
}

struct Reader {
    cursor: Cursor,
    /// The position the model expects the next record at, `None` after a
    /// seek until the first read.
    expected: Option<u64>,
}

#[allow(clippy::too_many_lines)] // one run, step by step
fn run(seed: u64) {
    let mut rng = Rng::new(seed);
    let capacity = 2048 + rng.below(16 * 1024) as u64;
    let segment = 64 + rng.below(2048);
    let margin = Duration::from_millis(rng.below(3000) as u64);
    let settings = StoreSettings::new(margin, 1 + rng.below(64), 4, 3).expect("settings");
    let (store, mut writer) = PacketStore::new(
        Box::new(MemoryMedium::with_segment(capacity, segment)),
        settings,
    );
    let mut written: BTreeMap<u64, Written> = BTreeMap::new();
    let mut readers: Vec<Reader> = Vec::new();
    let mut epoch = writer
        .begin_epoch(vec![video_track(), audio_track()])
        .expect("epoch");
    let mut frame_index = 0_i64;
    let mut buf = Vec::new();

    for step in 0..STEPS {
        let context = format!("seed {seed}, step {step}");
        match rng.below(100) {
            0..=44 => {
                let size = rng.below(usize::try_from(capacity).unwrap() / 3);
                let mut packet = frame(frame_index, size);
                packet.is_keyframe = rng.chance(15);
                let capture = captured(frame_index);
                frame_index += 1;
                let position = writer.append(0, &packet, capture).expect(&context);
                written.insert(
                    position,
                    Written::Packet {
                        epoch,
                        track: 0,
                        capture,
                        data: packet.data.to_vec(),
                        keyframe: packet.is_keyframe,
                    },
                );
            }
            45..=59 => {
                let packet = aac(frame_index);
                let capture = captured(frame_index);
                let position = writer.append(1, &packet, capture).expect(&context);
                written.insert(
                    position,
                    Written::Packet {
                        epoch,
                        track: 1,
                        capture,
                        data: packet.data.to_vec(),
                        keyframe: true,
                    },
                );
            }
            60..=62 => {
                let dropped = 1 + u32::try_from(rng.below(9)).unwrap();
                let capture = captured(frame_index);
                let position = writer.append_gap(dropped, capture).expect(&context);
                written.insert(
                    position,
                    Written::Gap {
                        epoch,
                        dropped,
                        capture,
                    },
                );
            }
            63 => {
                epoch = writer
                    .begin_epoch(vec![video_track(), audio_track()])
                    .expect(&context);
            }
            64..=66 => {
                if readers.len() < 4 {
                    let delay = delay(u32::try_from(rng.below(3)).unwrap());
                    let mut cursor = store.open_cursor(delay).expect(&context);
                    if rng.chance(50) {
                        cursor.seek_oldest();
                    }
                    readers.push(Reader {
                        cursor,
                        expected: None,
                    });
                } else {
                    readers.swap_remove(rng.below(readers.len()));
                }
            }
            67..=69 if !readers.is_empty() => {
                let at = rng.below(readers.len());
                let reader = &mut readers[at];
                let target = captured(
                    i64::try_from(rng.below(usize::try_from(frame_index + 1).unwrap())).unwrap(),
                );
                if let Some(entry) = reader.cursor.seek_keyframe(target, None) {
                    assert!(entry.capture.ticks <= target.ticks, "{context}");
                    let Some(Written::Packet {
                        keyframe,
                        track,
                        capture,
                        ..
                    }) = written.get(&entry.position)
                    else {
                        panic!("{context}: the index points at no packet");
                    };
                    assert!(*keyframe && *track == 0, "{context}");
                    assert_eq!(*capture, entry.capture, "{context}");
                    reader.expected = None;
                }
            }
            _ if !readers.is_empty() => {
                let at = rng.below(readers.len());
                let reads = 1 + rng.below(6);
                let reader = &mut readers[at];
                for _ in 0..reads {
                    let position = reader.cursor.position();
                    let oldest = store.stats().oldest;
                    match reader.cursor.next(&mut buf) {
                        Ok(Read::Pending) => {
                            assert_eq!(position, store.stats().newest, "{context}");
                            break;
                        }
                        Ok(Read::Epoch(number)) => {
                            let record = written.get(&position).expect(&context);
                            let (Written::Packet { epoch, .. } | Written::Gap { epoch, .. }) =
                                record;
                            assert_eq!(*epoch, number, "{context}");
                        }
                        Ok(Read::Packet(read)) => {
                            if let Some(expected) = reader.expected {
                                assert_eq!(read.position, expected, "{context}: in order");
                            }
                            let Some(Written::Packet {
                                epoch,
                                track,
                                capture,
                                data,
                                keyframe,
                            }) = written.get(&read.position)
                            else {
                                panic!("{context}: no packet at {}", read.position);
                            };
                            assert_eq!(
                                (read.epoch, read.track, read.capture, read.is_keyframe),
                                (*epoch, *track, *capture, *keyframe),
                                "{context}"
                            );
                            assert_eq!(&buf, data, "{context}: the payload");
                            reader.expected =
                                Some(read.position + HEADER_LEN as u64 + data.len() as u64);
                        }
                        Ok(Read::Gap(gap)) => {
                            assert_eq!(
                                written.get(&gap.position),
                                Some(&Written::Gap {
                                    epoch: gap.epoch,
                                    dropped: gap.dropped,
                                    capture: gap.capture
                                }),
                                "{context}"
                            );
                            reader.expected = Some(gap.position + HEADER_LEN as u64);
                        }
                        Err(StoreError::Overrun { position: at, .. }) => {
                            assert!(at < oldest, "{context}: overrun only when not held");
                            assert_eq!(at, position, "{context}");
                            reader.cursor.seek_oldest();
                            reader.expected = None;
                            break;
                        }
                        Err(error) => panic!("{context}: {error}"),
                    }
                }
            }
            _ => {}
        }
        let stats = store.stats();
        assert!(stats.held_bytes <= capacity, "{context}: {stats:?}");
        assert!(
            stats.oldest == stats.newest || written.contains_key(&stats.oldest),
            "{context}: the oldest position is a record"
        );
        for reader in &readers {
            let cursor = reader.cursor.status();
            assert_eq!(cursor.overrun, cursor.position < stats.oldest, "{context}");
        }
    }
}

#[test]
fn random_runs_match_the_model() {
    for seed in 0..SEEDS {
        run(seed);
    }
}

//! Smart Flashback (17.7a): the choice on small indexes, seeded random
//! runs checked against an oracle written apart from [`choose`] (never
//! newer than the protection allows, never an excluded span, only what
//! was broadcast when asked, the repetition limit held over a whole
//! session), and the choice over the real packet store's index.

use std::collections::HashMap;
use std::time::Duration;

use openrecord_domain::stream::delay::StreamDelay;

use super::ledger::BroadcastLedger;
use super::rng::{index, Rng, SECOND};
use super::select::{
    choose, Flashback, FlashbackQuery, FlashbackRules, Horizon, ReplayHistory, ReplayMarker,
};
use super::spans::{CaptureSpan, Exclusions};
use crate::services::delay_controller::Keyframe;
use crate::services::delay_protection::guard::ActiveProtection;

fn delay(seconds: u32) -> StreamDelay {
    StreamDelay::from_seconds(seconds).unwrap()
}

/// Keyframes every 2 s from 0, all of epoch 1, positions = seconds.
fn even_index(count: i64) -> Vec<Keyframe<u32>> {
    (0..count)
        .map(|at| Keyframe {
            position: u64::try_from(at * 2).unwrap(),
            epoch: 1,
            capture_ns: at * 2 * SECOND,
        })
        .collect()
}

fn sent_all(keys: &[Keyframe<u32>]) -> BroadcastLedger {
    let mut ledger = BroadcastLedger::default();
    for key in keys {
        ledger.sent(key.capture_ns);
    }
    ledger
}

struct Inputs {
    keys: Vec<Keyframe<u32>>,
    horizon: Horizon,
    gaps: Vec<i64>,
    excluded: Exclusions,
    ledger: BroadcastLedger,
    history: ReplayHistory,
}

impl Inputs {
    fn new(keys: Vec<Keyframe<u32>>, horizon_ns: i64) -> Self {
        let ledger = sent_all(&keys);
        Self {
            keys,
            horizon: Horizon::new(horizon_ns, None, 0).unwrap(),
            gaps: Vec::new(),
            excluded: Exclusions::default(),
            ledger,
            history: ReplayHistory::default(),
        }
    }

    fn choose(&self, rules: &FlashbackRules) -> Option<Flashback<u32>> {
        choose(
            rules,
            &FlashbackQuery {
                epoch: 1,
                keyframes: &self.keys,
                horizon: self.horizon,
                gaps: &self.gaps,
                excluded: &self.excluded,
                ledger: &self.ledger,
                history: &self.history,
            },
        )
    }
}

fn seconds(flashback: Option<Flashback<u32>>) -> Option<(i64, i64)> {
    flashback.map(|chosen| {
        (
            chosen.start.capture_ns / SECOND,
            chosen.end.capture_ns / SECOND,
        )
    })
}

#[test]
fn the_newest_whole_gops_before_the_horizon_play_up_to_the_longest_allowed() {
    let inputs = Inputs::new(even_index(30), 41 * SECOND);
    let rules = FlashbackRules {
        max_length: Duration::from_secs(10),
        ..FlashbackRules::DEFAULT
    };
    let chosen = inputs.choose(&rules).unwrap();
    assert_eq!(seconds(Some(chosen)), Some((30, 40)));
    assert_eq!(chosen.gops, 5);
    assert_eq!(chosen.length(), Duration::from_secs(10));
    assert_eq!(chosen.marker, ReplayMarker::NotDrawn);
    let composed = FlashbackRules {
        compose_marker: true,
        ..rules
    };
    assert_eq!(
        inputs.choose(&composed).unwrap().marker,
        ReplayMarker::OnPicture
    );
}

#[test]
fn the_horizon_follows_the_protection_and_the_held_content() {
    let protection = ActiveProtection::new(100 * SECOND, delay(60)).unwrap();
    // Before the delay is built: content before the boundary only.
    let horizon = Horizon::new(100 * SECOND, Some(protection), 130 * SECOND).unwrap();
    assert_eq!(horizon.end_ns(), 100 * SECOND);
    // Long after: content at least 60 s old, but nothing not yet played.
    let horizon = Horizon::new(150 * SECOND, Some(protection), 200 * SECOND).unwrap();
    assert_eq!(horizon.end_ns(), 140 * SECOND + 1);
    let horizon = Horizon::new(120 * SECOND, Some(protection), 200 * SECOND).unwrap();
    assert_eq!(horizon.end_ns(), 120 * SECOND);
    assert_eq!(Horizon::new(5, None, 0).unwrap().end_ns(), 5);
    assert_eq!(Horizon::new(5, Some(protection), i64::MIN), None);
}

#[test]
fn an_excluded_span_is_never_replayed() {
    let mut inputs = Inputs::new(even_index(30), 40 * SECOND);
    inputs
        .excluded
        .exclude(CaptureSpan::new(33 * SECOND, 33 * SECOND + 1).unwrap());
    let rules = FlashbackRules {
        max_length: Duration::from_secs(10),
        ..FlashbackRules::DEFAULT
    };
    // The GOP 32-34 s holds the excluded span: the newest clear run is
    // the one after it.
    assert_eq!(seconds(inputs.choose(&rules)), Some((34, 40)));
    inputs.excluded.begin(20 * SECOND).unwrap();
    assert_eq!(seconds(inputs.choose(&rules)), Some((10, 20)));
}

#[test]
fn content_never_broadcast_plays_only_when_the_option_is_off() {
    let mut inputs = Inputs::new(even_index(30), 40 * SECOND);
    let mut ledger = BroadcastLedger::default();
    // Sent 0 to 20 s, then an Instant Skip to 36 s.
    for at in 0..=20 {
        ledger.sent(at * SECOND);
    }
    ledger.splice();
    for at in 36..=40 {
        ledger.sent(at * SECOND);
    }
    inputs.ledger = ledger;
    let rules = FlashbackRules {
        max_length: Duration::from_secs(10),
        ..FlashbackRules::DEFAULT
    };
    assert_eq!(seconds(inputs.choose(&rules)), Some((36, 40)));
    let strict = FlashbackRules {
        min_length: Duration::from_secs(5),
        ..rules
    };
    assert_eq!(seconds(inputs.choose(&strict)), Some((10, 20)));
    let any = FlashbackRules {
        broadcast_only: false,
        ..strict
    };
    assert_eq!(seconds(inputs.choose(&any)), Some((30, 40)));
}

#[test]
fn a_gop_with_a_gap_or_another_epoch_is_left_out() {
    let mut inputs = Inputs::new(even_index(30), 40 * SECOND);
    inputs.gaps.push(37 * SECOND);
    inputs.keys[17].epoch = 2; // the keyframe at 34 s
    let rules = FlashbackRules {
        max_length: Duration::from_secs(10),
        ..FlashbackRules::DEFAULT
    };
    // 36-38 has the gap; 32-34 and 34-36 touch the other epoch.
    assert_eq!(seconds(inputs.choose(&rules)), Some((38, 40)));
    let longer = FlashbackRules {
        min_length: Duration::from_secs(3),
        ..rules
    };
    assert_eq!(seconds(inputs.choose(&longer)), Some((22, 32)));
}

#[test]
fn the_least_replayed_content_wins_and_the_limit_holds() {
    let mut inputs = Inputs::new(even_index(10), 18 * SECOND);
    let rules = FlashbackRules {
        max_length: Duration::from_secs(6),
        max_plays: 2,
        ..FlashbackRules::DEFAULT
    };
    let mut played = Vec::new();
    while let Some(chosen) = inputs.choose(&rules) {
        played.push(seconds(Some(chosen)).unwrap());
        inputs.history.played(&chosen, &inputs.keys);
        assert!(played.len() <= 20, "the limit must end the session");
    }
    assert_eq!(
        played,
        vec![(12, 18), (6, 12), (0, 6), (12, 18), (6, 12), (0, 6)]
    );
    let none = FlashbackRules {
        max_plays: 0,
        ..rules
    };
    let fresh = Inputs::new(even_index(10), 18 * SECOND);
    assert_eq!(fresh.choose(&none), None);
}

#[test]
fn nothing_plays_below_the_shortest_flashback_or_with_one_keyframe() {
    let inputs = Inputs::new(even_index(10), 18 * SECOND);
    let rules = FlashbackRules {
        min_length: Duration::from_secs(3),
        max_length: Duration::from_secs(2),
        ..FlashbackRules::DEFAULT
    };
    assert_eq!(inputs.choose(&rules), None);
    let single = Inputs::new(even_index(1), 18 * SECOND);
    assert_eq!(single.choose(&FlashbackRules::DEFAULT), None);
    // A GOP longer than the longest flashback is never cut.
    let long = Inputs::new(even_index(10), 18 * SECOND);
    let short = FlashbackRules {
        min_length: Duration::from_secs(1),
        max_length: Duration::from_secs(1),
        ..FlashbackRules::DEFAULT
    };
    assert_eq!(long.choose(&short), None);
}

// Seeded random runs against an oracle.

const SEEDS: u64 = 300;

struct Session {
    keys: Vec<Keyframe<u32>>,
    protection: Option<ActiveProtection>,
    hold_ns: i64,
    now_ns: i64,
    excluded_asked: Vec<CaptureSpan>,
    excluded: Exclusions,
    sent_segments: Vec<CaptureSpan>,
    ledger: BroadcastLedger,
    gaps: Vec<i64>,
    rules: FlashbackRules,
}

fn session(seed: u64) -> Session {
    let mut rng = Rng::new(seed);
    let count = usize::try_from(rng.between(2, 120)).unwrap();
    let start = rng.between(-100 * SECOND, 100 * SECOND);
    let keys = index(&mut rng, start, count);
    let first = keys[0].capture_ns;
    let last = keys[count - 1].capture_ns;
    let at = |rng: &mut Rng| rng.between(first - SECOND, last + SECOND);
    let now_ns = last + rng.between(0, 30 * SECOND);
    let protection = rng.chance(80).then(|| {
        let seconds = u32::try_from(rng.between(1, 240)).unwrap();
        ActiveProtection::new(at(&mut rng), delay(seconds)).unwrap()
    });
    let hold_ns = at(&mut rng);
    let mut excluded_asked = Vec::new();
    let mut excluded = Exclusions::new(usize::try_from(rng.between(1, 8)).unwrap());
    for _ in 0..rng.below(6) {
        let from = at(&mut rng);
        let span = CaptureSpan::new(from, from + rng.between(1, 20 * SECOND)).unwrap();
        excluded.exclude(span);
        excluded_asked.push(span);
    }
    if rng.chance(15) {
        let from = at(&mut rng);
        excluded.begin(from).unwrap();
        excluded_asked.push(CaptureSpan::open(from));
    }
    // The destination sent the video at each keyframe and in between,
    // in segments broken by skips and trims.
    let mut ledger = BroadcastLedger::new(usize::try_from(rng.between(1, 32)).unwrap());
    let mut sent_segments = Vec::new();
    let mut current: Option<(i64, i64)> = None;
    for key in &keys {
        if rng.chance(15) {
            ledger.splice();
            if let Some((from, to)) = current.take() {
                sent_segments.push(CaptureSpan::new(from, to + 1).unwrap());
            }
        }
        if rng.chance(80) {
            ledger.sent(key.capture_ns);
            ledger.sent(key.capture_ns + SECOND / 4);
            current = Some(current.map_or(
                (key.capture_ns, key.capture_ns + SECOND / 4),
                |(from, _)| (from, key.capture_ns + SECOND / 4),
            ));
        }
    }
    if let Some((from, to)) = current {
        sent_segments.push(CaptureSpan::new(from, to + 1).unwrap());
    }
    let gaps = (0..rng.below(4)).map(|_| at(&mut rng)).collect();
    let min = rng.between(0, 6);
    let rules = FlashbackRules {
        min_length: Duration::from_secs(u64::try_from(min).unwrap()),
        max_length: Duration::from_secs(u64::try_from(min + rng.between(0, 30)).unwrap()),
        max_plays: u8::try_from(rng.below(4)).unwrap(),
        broadcast_only: rng.chance(60),
        compose_marker: rng.chance(50),
    };
    Session {
        keys,
        protection,
        hold_ns,
        now_ns,
        excluded_asked,
        excluded,
        sent_segments,
        ledger,
        gaps,
        rules,
    }
}

impl Session {
    /// Whether content captured at `capture_ns` may leave now, as the
    /// leak guard's rule says, in 128-bit arithmetic.
    fn allowed(&self, capture_ns: i64) -> bool {
        let before_hold = capture_ns < self.hold_ns;
        let protected = self.protection.is_none_or(|protection| {
            capture_ns < protection.boundary_ns()
                || i128::from(capture_ns) + i128::from(protection.delay().seconds()) * 1_000_000_000
                    <= i128::from(self.now_ns)
        });
        before_hold && protected
    }

    /// Whether the GOP at `index` may play, ignoring the play counts. The
    /// exclusions and the ledger as kept (a full one gives way in its
    /// safe direction); [`Self::safe`] checks the user's own spans.
    fn gop_ok(&self, index: usize) -> bool {
        let (start, end) = (self.keys[index], self.keys[index + 1]);
        let span = CaptureSpan::new(start.capture_ns, end.capture_ns).unwrap();
        start.epoch == 1
            && end.epoch == 1
            // The last capture time in the GOP is end - 1.
            && self.allowed(end.capture_ns - 1)
            && !self.gaps.iter().any(|&gap| span.holds(gap))
            && !self.excluded.overlaps(span)
            && (!self.rules.broadcast_only || self.ledger.covers(span))
    }

    /// What must hold of a chosen span whatever the bounds kept: no
    /// capture time the user excluded, and only what was sent without a
    /// break when the option is on.
    fn safe(&self, span: CaptureSpan) -> bool {
        !self.excluded_asked.iter().any(|held| held.overlaps(span))
            && (!self.rules.broadcast_only || span_sent(&self.sent_segments, span, &self.keys))
    }
}

/// Whether each GOP of `span` lies in one segment sent without a break.
fn span_sent(sent: &[CaptureSpan], span: CaptureSpan, keys: &[Keyframe<u32>]) -> bool {
    let inside: Vec<i64> = keys
        .iter()
        .map(|key| key.capture_ns)
        .filter(|&capture| span.from_ns() <= capture && capture <= span.to_ns())
        .collect();
    inside.windows(2).all(|pair| {
        let gop = CaptureSpan::new(pair[0], pair[1]).unwrap();
        sent.iter().any(|segment| segment.contains(gop))
    })
}

/// The oracle: every clip of whole GOPs that qualifies, as (first GOP,
/// last GOP, plays level).
fn qualifying(session: &Session, plays: &HashMap<u64, u8>) -> Vec<(usize, usize, u8)> {
    let keys = &session.keys;
    let rules = &session.rules;
    let min = i64::try_from(rules.min_length.as_nanos()).unwrap().max(1);
    let max = i64::try_from(rules.max_length.as_nanos()).unwrap();
    let mut found = Vec::new();
    for first in 0..keys.len() - 1 {
        let mut level = 0;
        for last in first..keys.len() - 1 {
            if !session.gop_ok(last) {
                break;
            }
            let count = plays.get(&keys[last].position).copied().unwrap_or(0);
            if count >= rules.max_plays {
                break;
            }
            level = level.max(count);
            let length = keys[last + 1].capture_ns - keys[first].capture_ns;
            if length > max {
                break;
            }
            if length >= min {
                found.push((first, last, level));
            }
        }
    }
    found
}

#[test]
fn random_sessions_never_replay_what_the_protection_the_user_or_the_limit_forbids() {
    let mut chosen_total = 0;
    for seed in 0..SEEDS {
        let session = session(seed);
        let mut history = ReplayHistory::default();
        let mut plays: HashMap<u64, u8> = HashMap::new();
        let horizon = Horizon::new(session.hold_ns, session.protection, session.now_ns).unwrap();
        for round in 0..200 {
            let query = FlashbackQuery {
                epoch: 1,
                keyframes: &session.keys,
                horizon,
                gaps: &session.gaps,
                excluded: &session.excluded,
                ledger: &session.ledger,
                history: &history,
            };
            let chosen = choose(&session.rules, &query);
            let oracle = qualifying(&session, &plays);
            let Some(chosen) = chosen else {
                assert!(
                    oracle.is_empty(),
                    "seed {seed} round {round}: missed {oracle:?}"
                );
                break;
            };
            chosen_total += 1;
            let keys = &session.keys;
            let first = keys.iter().position(|key| *key == chosen.start).unwrap();
            let last = keys.iter().position(|key| *key == chosen.end).unwrap() - 1;
            assert_eq!(chosen.gops, last + 1 - first, "seed {seed}");
            // Every GOP qualifies on its own, and nothing in the clip is
            // newer than the protection allows.
            for (offset, key) in keys[first..=last].iter().enumerate() {
                let gop = first + offset;
                assert!(session.gop_ok(gop), "seed {seed} round {round}: GOP {gop}");
                assert!(session.allowed(key.capture_ns), "seed {seed}");
            }
            assert!(session.allowed(chosen.end.capture_ns - 1), "seed {seed}");
            assert!(session.safe(chosen.span()), "seed {seed} round {round}");
            let level = (first..=last)
                .map(|gop| plays.get(&keys[gop].position).copied().unwrap_or(0))
                .max()
                .unwrap();
            assert!(level < session.rules.max_plays, "seed {seed}");
            // The least replayed level the oracle finds, then the newest
            // end within it.
            let best_level = oracle.iter().map(|&(_, _, level)| level).min().unwrap();
            assert_eq!(level, best_level, "seed {seed} round {round}");
            let newest = oracle
                .iter()
                .filter(|&&(_, _, level)| level <= best_level)
                .map(|&(_, last, _)| last)
                .max()
                .unwrap();
            assert_eq!(last, newest, "seed {seed} round {round}");
            assert!(chosen.length() >= session.rules.min_length, "seed {seed}");
            assert!(chosen.length() <= session.rules.max_length, "seed {seed}");
            let marker = if session.rules.compose_marker {
                ReplayMarker::OnPicture
            } else {
                ReplayMarker::NotDrawn
            };
            assert_eq!(chosen.marker, marker);
            history.played(&chosen, keys);
            for key in &keys[first..=last] {
                *plays.entry(key.position).or_default() += 1;
            }
        }
        // The repetition limit held over the whole session.
        assert!(
            plays
                .values()
                .all(|&count| count <= session.rules.max_plays),
            "seed {seed}"
        );
    }
    assert!(
        chosen_total > 200,
        "the runs must choose often: {chosen_total}"
    );
}

// Over the real store.

mod store {
    use bytes::Bytes;
    use openrecord_media_core::{ColorSpace, FrameRate, Timestamp};

    use super::*;
    use crate::ports::encoding::{EncodedPacket, PacketFraming, VideoCodec};
    use crate::ports::muxing::{TrackConfig, VideoTrackConfig};
    use crate::services::delay_flashback::keyframes_of;
    use crate::services::packet_store::{MemoryMedium, PacketStore, StoreSettings};

    const FRAME_NS: i64 = 33_333_333;
    const GOP: i64 = 60;

    fn video_track() -> TrackConfig {
        TrackConfig::Video(VideoTrackConfig {
            codec: VideoCodec::H264,
            width: 16,
            height: 16,
            frame_rate: FrameRate::FPS_30,
            timescale: 90_000,
            codec_config: Some(Bytes::from_static(&[1, 0x64, 0, 0x1f])),
            color_space: ColorSpace::BT709_SDR,
        })
    }

    fn frame(index: i64) -> EncodedPacket {
        EncodedPacket {
            video_codec: Some(VideoCodec::H264),
            framing: PacketFraming::LengthPrefixed4,
            data: Bytes::from(vec![u8::try_from(index % 251).unwrap(); 64]),
            pts: Timestamp::new(index * 3000, 90_000),
            dts: Timestamp::new(index * 3000, 90_000),
            is_keyframe: index % GOP == 0,
        }
    }

    #[test]
    fn a_flashback_is_chosen_from_the_stores_index() {
        let (store, mut writer) = PacketStore::new(
            Box::new(MemoryMedium::new(4 * 1024 * 1024)),
            StoreSettings::default(),
        );
        let epoch = writer.begin_epoch(vec![video_track()]).unwrap();
        // A destination one minute behind keeps the whole session held.
        let _cursor = store.open_cursor(delay(60)).unwrap();
        let mut ledger = BroadcastLedger::default();
        // 40 s at 30 fps, captured from 5 s; the destination sent 0 to
        // 20 s, skipped to 30 s and sent from there.
        for index in 0..40 * 30 {
            let capture = 5 * SECOND + index * FRAME_NS;
            writer
                .append(0, &frame(index), Timestamp::from_nanos(capture))
                .unwrap();
            let seconds = index / 30;
            if seconds == 20 && index % 30 == 0 {
                ledger.splice();
            }
            if !(20..30).contains(&seconds) {
                ledger.sent(capture);
            }
        }
        let mut scratch = Vec::new();
        let mut keys = Vec::new();
        keyframes_of(&store, &mut scratch, &mut keys);
        assert_eq!(keys.len(), 20);
        assert!(keys.iter().all(|key| key.epoch == epoch));
        // Protection from 30 s of capture with 30 s, now at 55 s, the
        // delayed content held at 40 s: content captured before 30 s.
        let protection = ActiveProtection::new(30 * SECOND, delay(30)).unwrap();
        let horizon = Horizon::new(40 * SECOND, Some(protection), 55 * SECOND).unwrap();
        let excluded = Exclusions::default();
        let history = ReplayHistory::default();
        let query = FlashbackQuery {
            epoch,
            keyframes: &keys,
            horizon,
            gaps: &[],
            excluded: &excluded,
            ledger: &ledger,
            history: &history,
        };
        let rules = FlashbackRules {
            max_length: Duration::from_secs(10),
            ..FlashbackRules::DEFAULT
        };
        let chosen = choose(&rules, &query).unwrap();
        assert_eq!(horizon.end_ns(), 30 * SECOND);
        // Whole GOPs sent before the skip: the last one ends at frame 540
        // (frame 599 was the last sent), the clip is 5 GOPs of 60 frames.
        assert_eq!(chosen.start.capture_ns, 5 * SECOND + 240 * FRAME_NS);
        assert_eq!(chosen.end.capture_ns, 5 * SECOND + 540 * FRAME_NS);
        assert_eq!(chosen.gops, 5);
        let open = FlashbackRules {
            broadcast_only: false,
            ..rules
        };
        // Without the option: up to the boundary, skipped content and all.
        let any = choose(&open, &query).unwrap();
        assert_eq!(any.start.capture_ns, 5 * SECOND + 420 * FRAME_NS);
        assert_eq!(any.end.capture_ns, 5 * SECOND + 720 * FRAME_NS);
    }
}

//! Long random sessions over a synthetic store (`TASK.md` 17.4a, 17.4b).
//!
//! A synthetic store holds video on an exact grid of frames (keyframe
//! every 2 s, optionally one B-frame between references in closed GOPs,
//! a few frames missing) and AAC frames on their own grid with another
//! origin (a few frames missing). Its oldest content belongs to an older
//! epoch. A simulated cursor plays segments from random keyframes: replays
//! back in time, skips forward, resumes where it stopped, tries keyframes
//! of the old epoch, and starts its audio up to two frames early. It feeds
//! each segment in stored order, the old segment's audio up to the video
//! cut, as a cursor of the real store will.
//!
//! An independent checker follows every packet that leaves:
//!
//! - per track, output DTS strictly increasing; PTS − DTS as stored;
//!   presentation never going back across a splice;
//! - every video timestamp within 1.5 ticks of the ideal grid of whole
//!   frames counted from the first one sent, however many splices: no
//!   drift; every audio timestamp within 1.5 ticks of its stored place
//!   moved by the same whole frames, and the A/V offset under one AAC
//!   frame;
//! - at each splice, the first audio frame within one AAC frame of the
//!   video splice, a gap to the previous audio under one frame and no
//!   overlap, and audio skipped only at the start of a segment.
//!
//! Each frame rate of the specification runs a simulated 24 h at 44.1 and
//! 48 kHz with video in nanoseconds (as the canvas stamps it) and audio
//! in samples (as the encoders do): AAC frames, and at 48 kHz the 20 ms
//! frames of Opus too, the one thing the timeline knows of a codec. What
//! is said of AAC frames here holds for them as well. Random sessions cover other time
//! bases (the frame rate's own, 90 kHz, milliseconds, nanosecond audio),
//! B-frames and origins. The generator is a xorshift64* written here;
//! every failure names its configuration and seed.

use openrecord_media_core::FrameRate;

use super::splice::audio_splice_frame;
use super::*;

const OLD_EPOCH: u32 = 1;
const EPOCH: u32 = 2;
const DAY_SECONDS: i64 = 86_400;
/// Content held by the synthetic store: 20 minutes and a margin.
const CONTENT_SECONDS: i64 = 1_260;

const RATES: [FrameRate; 9] = [
    FrameRate {
        num: 24_000,
        den: 1_001,
    },
    FrameRate { num: 24, den: 1 },
    FrameRate { num: 25, den: 1 },
    FrameRate {
        num: 30_000,
        den: 1_001,
    },
    FrameRate { num: 30, den: 1 },
    FrameRate { num: 50, den: 1 },
    FrameRate {
        num: 60_000,
        den: 1_001,
    },
    FrameRate { num: 60, den: 1 },
    FrameRate { num: 120, den: 1 },
];

/// Samples in the audio frames a stream carries: AAC, and the 20 ms of Opus.
const AAC: u32 = AAC_FRAME_SAMPLES;
const OPUS: u32 = 960;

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

    #[allow(clippy::cast_possible_wrap)] // below `n`, which is an i64
    fn below(&mut self, n: i64) -> i64 {
        (self.next() % n.unsigned_abs()) as i64
    }
}

/// SplitMix64 finaliser: which stored frames are missing.
fn mix(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// Nearest integer to `num / den` (`den > 0`), halves up.
fn round_div(num: i128, den: i128) -> i128 {
    (2 * num + den).div_euclid(2 * den)
}

fn ticks(value: i128) -> i64 {
    i64::try_from(value).expect("synthetic timestamps fit 64 bits")
}

#[derive(Debug, Clone, Copy)]
struct Config {
    rate: FrameRate,
    video_hz: u32,
    sample_rate: u32,
    audio_hz: u32,
    /// Samples in one audio frame.
    frame_samples: u32,
    b_frames: bool,
}

/// The synthetic store: exact grids, rounded to each track's ticks.
#[derive(Debug)]
struct Store {
    config: Config,
    /// GOP length in frames (odd with B-frames).
    gop: i64,
    /// Frames of content; keyframes at multiples of `gop` below it.
    frames: i64,
    /// First frame of the connection's epoch (a keyframe).
    epoch_start: i64,
    video_origin: i128,
    audio_origin: i128,
    /// Frame duration numerator and denominator, in video ticks.
    frame_num: i128,
    frame_den: i128,
    /// AAC frame duration numerator and denominator, in audio ticks.
    aac_num: i128,
    aac_den: i128,
    salt: u64,
}

impl Store {
    fn new(config: Config, rng: &mut Rng) -> Self {
        let rate = config.rate;
        let mut gop = (2 * i64::from(rate.num) + i64::from(rate.den) / 2) / i64::from(rate.den);
        if config.b_frames && gop % 2 == 0 {
            gop += 1;
        }
        let frames = CONTENT_SECONDS * i64::from(rate.num) / i64::from(rate.den);
        let origin = |hz: u32, rng: &mut Rng| {
            i128::from(rng.below(20 * i64::from(hz))) - 10 * i128::from(hz)
        };
        Self {
            config,
            gop,
            frames,
            epoch_start: 20 * gop,
            video_origin: origin(config.video_hz, rng),
            audio_origin: origin(config.audio_hz, rng),
            frame_num: i128::from(rate.den) * i128::from(config.video_hz),
            frame_den: i128::from(rate.num),
            aac_num: i128::from(config.frame_samples) * i128::from(config.audio_hz),
            aac_den: i128::from(config.sample_rate),
            salt: rng.next(),
        }
    }

    fn layout(&self) -> TimelineLayout {
        TimelineLayout {
            epoch: EPOCH,
            video: TrackTiming::video(self.config.video_hz, self.config.rate).unwrap(),
            audio: vec![TrackTiming::new(
                self.config.audio_hz,
                self.config.frame_samples,
                self.config.sample_rate,
            )
            .unwrap()],
        }
    }

    /// Video ticks of frame position `position` (presentation index).
    fn video_at(&self, position: i64) -> i64 {
        ticks(self.video_origin + round_div(i128::from(position) * self.frame_num, self.frame_den))
    }

    /// Presentation index of the frame decoded at `decode`.
    fn presented(&self, decode: i64) -> i64 {
        if !self.config.b_frames {
            return decode;
        }
        let local = decode.rem_euclid(self.gop);
        let start = decode - local;
        start
            + match local {
                0 => 0,
                odd if odd % 2 == 1 => odd + 1,
                even => even - 1,
            }
    }

    /// Decode index minus the reorder delay: the frame position of a DTS.
    fn decode_position(&self, decode: i64) -> i64 {
        decode - i64::from(self.config.b_frames)
    }

    fn video(&self, decode: i64) -> TimelinePacket {
        TimelinePacket {
            epoch: if decode < self.epoch_start {
                OLD_EPOCH
            } else {
                EPOCH
            },
            track: Track::Video,
            keyframe: decode % self.gop == 0,
            pts: self.video_at(self.presented(decode)),
            dts: self.video_at(self.decode_position(decode)),
            // The timeline does not read capture times.
            capture_ns: 0,
        }
    }

    fn video_missing(&self, decode: i64) -> bool {
        !self.config.b_frames
            && decode % self.gop != 0
            && mix(self.salt ^ decode.unsigned_abs()).is_multiple_of(211)
    }

    fn audio_at(&self, frame: i64) -> i64 {
        ticks(self.audio_origin + round_div(i128::from(frame) * self.aac_num, self.aac_den))
    }

    fn audio(&self, frame: i64) -> TimelinePacket {
        let at = self.audio_at(frame);
        TimelinePacket {
            epoch: EPOCH,
            track: Track::Audio(0),
            keyframe: true,
            pts: at,
            dts: at,
            capture_ns: 0,
        }
    }

    fn audio_missing(&self, frame: i64) -> bool {
        mix(self.salt.rotate_left(17) ^ frame.unsigned_abs()).is_multiple_of(307)
    }

    /// Whether audio ticks `audio` are at or before video ticks `video`.
    fn audio_not_after(&self, audio: i64, video: i64) -> bool {
        i128::from(audio) * i128::from(self.config.video_hz)
            <= i128::from(video) * i128::from(self.config.audio_hz)
    }

    /// The AAC frame whose start is the latest at or before video ticks
    /// `video`.
    fn audio_frame_at(&self, video: i64) -> i64 {
        let seconds_num = i128::from(video) * i128::from(self.config.audio_hz)
            - self.audio_origin * i128::from(self.config.video_hz);
        let guess = (seconds_num * self.aac_den)
            .div_euclid(self.aac_num * i128::from(self.config.video_hz));
        let mut frame = i64::try_from(guess).unwrap();
        while self.audio_not_after(self.audio_at(frame + 1), video) {
            frame += 1;
        }
        while !self.audio_not_after(self.audio_at(frame), video) {
            frame -= 1;
        }
        frame
    }
}

impl Store {
    /// Whether audio ticks `audio` are strictly before video ticks `video`.
    fn audio_before(&self, audio: i64, video: i64) -> bool {
        i128::from(audio) * i128::from(self.config.video_hz)
            < i128::from(video) * i128::from(self.config.audio_hz)
    }

    /// The last AAC frame starting strictly before video ticks `video`.
    fn audio_frame_before(&self, video: i64) -> i64 {
        let frame = self.audio_frame_at(video);
        if self.audio_before(self.audio_at(frame), video) {
            frame
        } else {
            frame - 1
        }
    }

    fn audio_missing_in(&self, frames: std::ops::RangeInclusive<i64>) -> bool {
        frames.into_iter().any(|frame| self.audio_missing(frame))
    }
}

/// What the checker knows of the output so far.
#[derive(Debug, Default)]
struct Checker {
    /// Output frame position of the last video packet sent (decode order).
    last_index: Option<i128>,
    /// Output frame index minus stored decode index, this segment.
    base: i128,
    last_video_dts: Option<i64>,
    max_video_pts: Option<i64>,
    /// Largest PTS sent before this segment.
    pts_before_segment: Option<i64>,
    /// Output PTS of this segment's keyframe: the video splice.
    splice_pts: i64,
    /// Video shift of this segment, in video ticks.
    video_shift: Option<i64>,
    last_audio_dts: Option<i64>,
    /// Stored index of the last audio frame sent.
    last_audio_frame: Option<i64>,
    /// Audio sent in this segment.
    audio_sent: bool,
    /// The previous segment's audio ran to its cut with no frame missing
    /// around it, and this segment's audio has none missing around the
    /// splice: the splice bounds apply.
    clean_splice: bool,
    splices: u64,
    frames_sent: i64,
}

struct Session<'a> {
    store: &'a Store,
    timeline: OutputTimeline,
    check: Checker,
    label: String,
}

impl Session<'_> {
    fn fail(&self, what: &str) -> ! {
        panic!(
            "{}: {what} (after {} splices)",
            self.label, self.check.splices
        )
    }

    /// Play stored frames `start..end` (decode order) from the keyframe
    /// at `start`, with audio from `early` frames before the one covering
    /// the splice up to the last one starting before the cut.
    fn play(&mut self, start: i64, end: i64, early: i64) {
        let store = self.store;
        let keyframe = store.video(start);
        let splice = match self.timeline.splice(&keyframe) {
            Ok(splice) => splice,
            Err(error) => self.fail(&format!("splice at {start}: {error}")),
        };
        let check = &mut self.check;
        check.splices += 1;
        check.base = check
            .last_index
            .map_or(0, |last| last + 1 - i128::from(start));
        if splice.shift.video_frames != check.base {
            self.fail("the shift is not the whole frames since the last one sent");
        }
        let covering = store.audio_frame_at(keyframe.pts);
        self.check_audio_choice(covering, keyframe.pts);
        let check = &mut self.check;
        check.pts_before_segment = check.max_video_pts;
        check.splice_pts = splice.first_pts.ticks;
        check.video_shift = None;
        check.clean_splice =
            check.clean_splice && !store.audio_missing_in(covering - 1..=covering + 3);
        check.audio_sent = false;

        // The cut: the presentation end of the last video frame sent, the
        // place of the frame after it (frames missing at the end of the
        // segment do not count).
        let last = (start..end)
            .rev()
            .find(|&d| !store.video_missing(d))
            .unwrap();
        let cut = store.video_at(store.presented(last + 1));
        let mut frame = covering - early;
        let mut decode = start;
        loop {
            let audio_due = store.audio_before(store.audio_at(frame), cut);
            let video_due = decode < end;
            if !audio_due && !video_due {
                break;
            }
            let video_first = video_due && (!audio_due || self.video_before_audio(decode, frame));
            if video_first {
                if !store.video_missing(decode) {
                    self.send_video(decode);
                }
                decode += 1;
            } else {
                if !store.audio_missing(frame) {
                    self.send_audio(frame, covering);
                }
                frame += 1;
            }
        }
        let last_before_cut = store.audio_frame_before(cut);
        self.check.clean_splice = self.check.last_audio_frame == Some(last_before_cut)
            && !store.audio_missing_in(last_before_cut - 1..=last_before_cut);
    }

    /// Stored order: by time, video first at equal times.
    fn video_before_audio(&self, decode: i64, frame: i64) -> bool {
        let store = self.store;
        !store.audio_before(store.audio_at(frame), store.video(decode).dts)
    }

    /// 17.4b: the store's choice of the audio frame to splice with.
    fn check_audio_choice(&self, covering: i64, video_pts: i64) {
        let store = self.store;
        let present: Vec<i64> = (covering - 2..=covering + 2)
            .filter(|&frame| !store.audio_missing(frame))
            .collect();
        let chosen = audio_splice_frame(
            present.iter().map(|&frame| store.audio_at(frame)),
            self.timeline.layout().audio[0],
            self.timeline.layout().video,
            video_pts,
        );
        // The frame covers the splice unless rounding of its ticks left it
        // ending exactly at or before it.
        let covers = (i128::from(store.audio_at(covering)) * store.aac_den + store.aac_num)
            * i128::from(store.config.video_hz)
            > i128::from(video_pts) * i128::from(store.config.audio_hz) * store.aac_den;
        let expected = present
            .iter()
            .position(|&frame| frame == covering)
            .filter(|_| covers);
        if chosen != expected {
            self.fail(&format!(
                "audio splice frame {chosen:?}, expected {expected:?}"
            ));
        }
    }

    fn send_video(&mut self, decode: i64) {
        let store = self.store;
        let stored = store.video(decode);
        let out = match self.timeline.map(&stored) {
            Ok(Mapped::Send(out)) => out,
            other => self.fail(&format!("video {decode}: {other:?}")),
        };
        let (dts, pts) = (out.dts.ticks, out.pts.ticks);
        let check = &self.check;
        if check.last_video_dts.is_some_and(|last| dts <= last) {
            self.fail("video DTS not increasing");
        }
        if pts - dts != stored.pts - stored.dts {
            self.fail("PTS - DTS changed");
        }
        if check.pts_before_segment.is_some_and(|before| pts <= before) || pts < check.splice_pts {
            self.fail("presentation went back across a splice");
        }
        // The ideal output DTS: the grid of whole frames, never re-rounded.
        let index = check.base + i128::from(decode);
        let position = index - i128::from(store.config.b_frames);
        let ideal = store.video_origin * store.frame_den + position * store.frame_num;
        if 2 * (i128::from(dts) * store.frame_den - ideal).abs() >= 3 * store.frame_den {
            self.fail(&format!("video drifted at output frame {index}"));
        }
        let check = &mut self.check;
        check.video_shift.get_or_insert(dts - stored.dts);
        check.last_index = Some(index);
        check.last_video_dts = Some(dts);
        check.max_video_pts = Some(check.max_video_pts.map_or(pts, |max| max.max(pts)));
        check.frames_sent += 1;
    }

    fn send_audio(&mut self, frame: i64, covering: i64) {
        let store = self.store;
        let stored = store.audio(frame);
        let out = match self.timeline.map(&stored) {
            Ok(Mapped::Send(out)) => out,
            // Skipped only before the segment's first audio frame sent.
            Ok(Mapped::Skip(Skipped::BeforeSplice)) if frame <= covering => return,
            Ok(Mapped::Skip(Skipped::Overlap)) if !self.check.audio_sent => return,
            other => self.fail(&format!("audio {frame}: {other:?}")),
        };
        let dts = out.dts.ticks;
        let video_hz = i128::from(store.config.video_hz);
        let audio_hz = i128::from(store.config.audio_hz);
        let rate = i128::from(store.config.sample_rate);
        let (rate_num, rate_den) = (
            i128::from(store.config.rate.num),
            i128::from(store.config.rate.den),
        );
        if self.check.last_audio_dts.is_some_and(|last| dts <= last) {
            self.fail("audio DTS not increasing");
        }
        if let (Some(last), false) = (self.check.last_audio_dts, self.check.audio_sent) {
            self.check_audio_splice(last, dts);
        }
        // Moved by the segment's whole video frames exactly: no drift.
        let scale = store.aac_den * rate_num;
        let ideal = store.audio_origin * scale
            + i128::from(frame) * store.aac_num * rate_num
            + self.check.base * rate_den * audio_hz * store.aac_den;
        if 2 * (i128::from(dts) * scale - ideal).abs() >= 3 * scale {
            self.fail(&format!("audio drifted at stored frame {frame}"));
        }
        // A/V offset against the video shift: under one AAC frame.
        if let Some(shift) = self.check.video_shift {
            let audio_shift = i128::from(dts - stored.dts);
            let offset = (audio_shift * video_hz - i128::from(shift) * audio_hz).abs() * rate;
            if offset >= i128::from(store.config.frame_samples) * audio_hz * video_hz {
                self.fail("A/V offset of a whole AAC frame");
            }
        }
        self.check.last_audio_dts = Some(dts);
        self.check.last_audio_frame = Some(frame);
        self.check.audio_sent = true;
    }

    /// The first audio frame of a segment, sent at output `dts`, after the
    /// previous segment's last frame sent at output `last`.
    fn check_audio_splice(&self, last: i64, dts: i64) {
        let store = self.store;
        let video_hz = i128::from(store.config.video_hz);
        let audio_hz = i128::from(store.config.audio_hz);
        // In audio ticks times `aac_den`: the old end and the new start.
        let old_end = i128::from(last) * store.aac_den + store.aac_num;
        let new_start = i128::from(dts) * store.aac_den;
        // Never an overlap beyond the rounding of two ticks (the stored
        // tick and the output tick, when ticks are not samples).
        if new_start <= old_end - 2 * store.aac_den {
            self.fail("audio overlaps across a splice");
        }
        if !self.check.clean_splice {
            return;
        }
        // A gap under one frame (and two ticks).
        if new_start - old_end >= store.aac_num + 2 * store.aac_den {
            self.fail("audio gap of a whole AAC frame at a splice");
        }
        // The audio switches content within one AAC frame after the
        // video splice, two ticks of each time base aside.
        let switch = old_end * video_hz;
        let splice = i128::from(self.check.splice_pts) * audio_hz * store.aac_den;
        let slack = 2 * (video_hz + audio_hz) * store.aac_den;
        if switch < splice - slack || switch >= splice + store.aac_num * video_hz + slack {
            self.fail("audio splice more than one AAC frame from the video splice");
        }
    }
}

/// Play a session of `seconds` of output and return its splices.
fn run(config: Config, seed: u64, seconds: i64) -> u64 {
    let mut rng = Rng::new(seed);
    let store = Store::new(config, &mut rng);
    let mut session = Session {
        store: &store,
        timeline: OutputTimeline::new(store.layout()).unwrap(),
        check: Checker::default(),
        label: format!("{config:?}, seed {seed}"),
    };
    let rate = config.rate;
    let target = seconds * i64::from(rate.num) / i64::from(rate.den);
    let gop = store.gop;
    // Keyframes of the connection's epoch, all but the last two GOPs.
    let keyframes = (store.frames - store.epoch_start) / gop - 2;
    let mut held: Option<i64> = None;
    while session.check.frames_sent < target {
        if rng.below(50) == 0 {
            // A keyframe of the old epoch: refused, nothing changes.
            let old = store.video(rng.below(store.epoch_start / gop) * gop);
            let before = session.timeline.clone();
            let refusal = TimelineError::EpochMismatch {
                connection: EPOCH,
                packet: OLD_EPOCH,
            };
            if session.timeline.splice(&old) != Err(refusal) || session.timeline != before {
                session.fail("a keyframe of another epoch was not refused cleanly");
            }
        }
        let start = match held {
            // Resume where the cursor stopped, as after filler.
            Some(at) if rng.below(4) == 0 => at,
            _ => store.epoch_start + rng.below(keyframes) * gop,
        };
        let gops = if rng.below(10) == 0 {
            1 + rng.below(30)
        } else {
            1 + rng.below(3)
        };
        let end = if config.b_frames || rng.below(3) == 0 {
            start + gops * gop
        } else {
            start + 1 + rng.below(gops * gop)
        };
        // Within the content, at a GOP boundary at most.
        let end = end.min(store.frames / gop * gop);
        session.play(start, end, rng.below(3));
        held = (end % gop == 0 && end + gop < store.frames).then_some(end);
    }
    session.check.splices
}

fn day(rate: FrameRate) {
    for (sample_rate, frame_samples) in [(44_100, AAC), (48_000, AAC), (48_000, OPUS)] {
        let config = Config {
            rate,
            video_hz: 1_000_000_000,
            sample_rate,
            audio_hz: sample_rate,
            frame_samples,
            b_frames: false,
        };
        let splices = run(
            config,
            u64::from(rate.num) ^ u64::from(sample_rate),
            DAY_SECONDS,
        );
        // A splice every 4.4 s on average: about 19,500 in a day.
        assert!(splices > 15_000, "{config:?}: only {splices} splices");
    }
}

#[test]
fn a_day_at_23_976_fps() {
    day(RATES[0]);
}

#[test]
fn a_day_at_24_fps() {
    day(RATES[1]);
}

#[test]
fn a_day_at_25_fps() {
    day(RATES[2]);
}

#[test]
fn a_day_at_29_97_fps() {
    day(RATES[3]);
}

#[test]
fn a_day_at_30_fps() {
    day(RATES[4]);
}

#[test]
fn a_day_at_50_fps() {
    day(RATES[5]);
}

#[test]
fn a_day_at_59_94_fps() {
    day(RATES[6]);
}

#[test]
fn a_day_at_60_fps() {
    day(RATES[7]);
}

#[test]
fn a_day_at_120_fps() {
    day(RATES[8]);
}

#[test]
fn random_sessions_hold_every_property() {
    let mut pick = Rng::new(0x17_4A);
    for seed in 0..120 {
        let rate = RATES[usize::try_from(pick.below(9)).unwrap()];
        let sample_rate = if pick.below(2) == 0 { 44_100 } else { 48_000 };
        let video_hz =
            [rate.num, 90_000, 1_000, 1_000_000_000][usize::try_from(pick.below(4)).unwrap()];
        let audio_hz = [sample_rate, 1_000, 1_000_000_000][usize::try_from(pick.below(3)).unwrap()];
        let config = Config {
            rate,
            video_hz,
            sample_rate,
            audio_hz,
            frame_samples: AAC,
            b_frames: pick.below(3) == 0,
        };
        let splices = run(config, seed, 600);
        assert!(
            splices > 50,
            "{config:?}, seed {seed}: only {splices} splices"
        );
    }
}

//! One timeline out of the streams an application plays, free of the
//! server so it is tested alone.
//!
//! An application plays any number of streams, that start and stop when
//! it likes. What the engine reads is one stream that never stops. Each
//! recorded stream is a [`Track`]: the frames received and not mixed yet,
//! and when they were captured. The [`Mixer`] places every track on its
//! own timeline by those times, then adds them up:
//!
//! - While a track receives sound, the mix goes as far as all of them
//!   reach, so it runs at the pace of the device. The first of them is
//!   the reference: the mix takes its clock, and follows its drift.
//! - A track that is late holds the others back by [`PATIENCE`] at most.
//! - When none receives sound, silence follows the media clock,
//!   [`SILENCE_LAG_NS`] behind it, so that a stream that starts finds its
//!   place free.
//!
//! Nothing here allocates once a track exists.

use super::apps::{APPLICATION_CHANNELS, APPLICATION_RATE};
use super::timing::{Observed, Reading, Timeline};

const CHANNELS: usize = APPLICATION_CHANNELS as usize;

/// Bytes of a frame of 32-bit floats.
pub(super) const FRAME_BYTES: usize = CHANNELS * 4;

/// Frames a track holds: one second. An output with a long buffer gives
/// its sound that much before it is heard.
const TRACK_FRAMES: u64 = APPLICATION_RATE as u64;

/// Frames a late track is waited for: 20 ms. The engine mixes 30 ms
/// behind the clock, so what waits longer is lost there.
const PATIENCE: i64 = APPLICATION_RATE as i64 / 50;

/// Distance between the place of a track and its time that is corrected:
/// 20 ms, reached by outputs whose clocks drift apart.
const MISPLACED: f64 = APPLICATION_RATE as f64 / 50.0;

/// Time without sound after which a track is paused. PipeWire may send
/// 85 ms at once.
const PAUSED_NS: i64 = 150_000_000;

/// How far behind the media clock silence is mixed, for the same reason.
const SILENCE_LAG_NS: i64 = 20_000_000;

const NS_PER_FRAME: f64 = 1e9 / APPLICATION_RATE as f64;

/// The sound of one stream.
#[derive(Debug)]
pub(super) struct Track {
    /// Interleaved frames; frame `n` is at `n % TRACK_FRAMES`.
    ring: Box<[f32]>,
    /// Oldest frame held, and frames received.
    start: u64,
    end: u64,
    timeline: Timeline,
    /// Frame `n` is frame `n + place` of the mix.
    place: Option<i64>,
    last_ns: i64,
    paused: bool,
}

impl Track {
    pub(super) fn new() -> Self {
        let samples = usize::try_from(TRACK_FRAMES).unwrap_or(0) * CHANNELS;
        Self {
            ring: vec![0.0; samples].into_boxed_slice(),
            start: 0,
            end: 0,
            timeline: Timeline::new(APPLICATION_RATE),
            place: None,
            last_ns: 0,
            paused: true,
        }
    }

    /// Frames received.
    pub(super) fn received(&self) -> u64 {
        self.end
    }

    /// Add little-endian floats received at `now_ns`.
    #[allow(clippy::cast_possible_truncation)]
    pub(super) fn push(&mut self, data: &[u8], now_ns: i64) {
        for frame in data.as_chunks::<FRAME_BYTES>().0 {
            let at = (self.end % TRACK_FRAMES) as usize * CHANNELS;
            for (sample, raw) in self.ring[at..at + CHANNELS]
                .iter_mut()
                .zip(frame.as_chunks::<4>().0)
            {
                *sample = f32::from_le_bytes(*raw);
            }
            self.end += 1;
        }
        self.start = self.start.max(self.end.saturating_sub(TRACK_FRAMES));
        self.last_ns = now_ns;
        self.paused = false;
    }

    /// Note that no sound came for a while: true once per pause. The
    /// times known before it say nothing about what comes after.
    pub(super) fn pauses(&mut self, now_ns: i64) -> bool {
        if self.paused || now_ns - self.last_ns < PAUSED_NS {
            return false;
        }
        self.paused = true;
        // What comes next has to be placed before it is mixed.
        self.place = None;
        self.start = self.end;
        self.timeline.interrupted();
        true
    }

    fn is_live(&self) -> bool {
        !self.paused && self.place.is_some() && self.timeline.is_known()
    }

    /// The frame of the mix after the last one received.
    fn reach(&self) -> Option<i64> {
        Some(i64::try_from(self.end).ok()? + self.place?)
    }

    /// Add to `mix`, whose first frame is frame `first`, what this track
    /// holds of it, and forget what is before its end.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn add_to(&mut self, mix: &mut [f32], first: i64) {
        let Some(place) = self.place else {
            return;
        };
        let frames = (mix.len() / CHANNELS).cast_signed() as i64;
        let from = (self.start.cast_signed()).max(first - place);
        let to = (self.end.cast_signed()).min(first + frames - place);
        for frame in from..to {
            let source = (frame as u64 % TRACK_FRAMES) as usize * CHANNELS;
            let target = (frame + place - first) as usize * CHANNELS;
            for channel in 0..CHANNELS {
                mix[target + channel] += self.ring[source + channel];
            }
        }
        if to > self.start.cast_signed() {
            self.start = to as u64;
        }
    }
}

/// The mix of the tracks of one application.
#[derive(Debug)]
pub(super) struct Mixer {
    /// The next frame to mix.
    next: u64,
    /// Media time of frame 0 at the nominal rate.
    zero_ns: f64,
    /// The track whose clock the mix follows, by its number.
    reference: Option<usize>,
}

impl Mixer {
    /// A mix whose first frame is at `now_ns`.
    #[allow(clippy::cast_precision_loss)]
    pub(super) fn new(now_ns: i64) -> Self {
        Self {
            next: 0,
            zero_ns: now_ns as f64,
            reference: None,
        }
    }

    pub(super) fn position(&self) -> u64 {
        self.next
    }

    /// The media time of the next frame.
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
    pub(super) fn time_ns(&self) -> i64 {
        (self.zero_ns + self.next as f64 * NS_PER_FRAME).round() as i64
    }

    /// Track `number` learned the time of a frame: place it, or follow
    /// it if it is the reference.
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
    pub(super) fn observe(
        &mut self,
        number: usize,
        track: &mut Track,
        reading: Reading,
    ) -> Observed {
        let observed = track.timeline.observe(reading);
        let Some(zero_ns) = track.timeline.zero_ns() else {
            return observed;
        };
        let wanted = (zero_ns - self.zero_ns) / NS_PER_FRAME;
        match track.place {
            Some(place) if !matches!(observed, Observed::Started | Observed::Moved(_)) => {
                if self.reference == Some(number) {
                    self.zero_ns = zero_ns - place as f64 * NS_PER_FRAME;
                } else if (wanted - place as f64).abs() > MISPLACED {
                    track.place = Some(wanted.round() as i64);
                }
            }
            _ => track.place = Some(wanted.round() as i64),
        }
        observed
    }

    /// The frames that can be mixed at `now_ns`. `tracks` yields the
    /// number of each track with it.
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
    pub(super) fn ready<'a>(
        &mut self,
        tracks: impl Iterator<Item = (usize, &'a Track)>,
        now_ns: i64,
    ) -> u64 {
        let mut nearest: Option<i64> = None;
        let mut farthest: Option<i64> = None;
        let mut first_live = None;
        let mut reference_lives = false;
        for (number, track) in tracks {
            let Some(reach) = track.reach().filter(|_| track.is_live()) else {
                continue;
            };
            first_live = first_live.or(Some(number));
            reference_lives |= self.reference == Some(number);
            nearest = Some(nearest.map_or(reach, |n| n.min(reach)));
            farthest = Some(farthest.map_or(reach, |f| f.max(reach)));
        }
        if !reference_lives {
            self.reference = first_live;
        }
        let end = match (nearest, farthest) {
            (Some(nearest), Some(farthest)) => nearest.max(farthest - PATIENCE),
            _ => (((now_ns - SILENCE_LAG_NS) as f64 - self.zero_ns) / NS_PER_FRAME) as i64,
        };
        u64::try_from(end).unwrap_or(0).saturating_sub(self.next)
    }

    /// Mix the next `mix.len()` samples.
    pub(super) fn mix<'a>(&mut self, tracks: impl Iterator<Item = &'a mut Track>, mix: &mut [f32]) {
        mix.fill(0.0);
        let first = i64::try_from(self.next).unwrap_or(i64::MAX);
        for track in tracks {
            track.add_to(mix, first);
        }
        self.next += (mix.len() / CHANNELS) as u64;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: i64 = 1_000_000;

    /// `frames` frames of `value`.
    fn sound(value: f32, frames: usize) -> Vec<u8> {
        value.to_le_bytes().repeat(frames * CHANNELS)
    }

    /// Frame `frame` of a track is captured at `at_ms`.
    #[allow(clippy::cast_precision_loss)]
    fn reading(at_ms: i64, frame: u64) -> Reading {
        Reading {
            at_ns: at_ms * MS,
            frame: frame as f64,
        }
    }

    fn mix_ready(mixer: &mut Mixer, tracks: &mut [Track], now_ns: i64) -> Vec<f32> {
        let frames = mixer.ready(tracks.iter().enumerate(), now_ns);
        let mut mix = vec![9.0; usize::try_from(frames).unwrap() * CHANNELS];
        mixer.mix(tracks.iter_mut(), &mut mix);
        mix.chunks(CHANNELS).map(|frame| frame[0]).collect()
    }

    #[test]
    fn silence_follows_the_clock_while_nothing_plays() {
        let mut mixer = Mixer::new(1_000 * MS);
        assert_eq!(mixer.ready([].into_iter(), 1_010 * MS), 0);
        let mix = mix_ready(&mut mixer, &mut [], 1_100 * MS);
        assert_eq!(mix, vec![0.0; 3_840]);
        assert_eq!(mixer.time_ns(), 1_080 * MS);
    }

    #[test]
    fn a_stream_is_placed_where_it_was_captured() {
        let mut mixer = Mixer::new(0);
        let mut tracks = [Track::new()];
        mix_ready(&mut mixer, &mut tracks, 120 * MS);
        assert_eq!(mixer.position(), 4_800, "silence up to 100 ms");
        // 10 ms captured from 130 ms on, received at 145 ms.
        tracks[0].push(&sound(0.5, 480), 145 * MS);
        mixer.observe(0, &mut tracks[0], reading(130, 0));
        let mix = mix_ready(&mut mixer, &mut tracks, 145 * MS);
        assert_eq!(mix.len(), 1_920, "to the end of what was received");
        assert!(mix[..1_440].iter().all(|&sample| sample == 0.0));
        assert!(mix[1_440..].iter().all(|&sample| sample > 0.4));
        assert_eq!(mixer.time_ns(), 140 * MS);
    }

    #[test]
    fn streams_add_up_and_a_late_one_is_waited_for_a_little() {
        let mut mixer = Mixer::new(0);
        let mut tracks = [Track::new(), Track::new()];
        for (number, track) in tracks.iter_mut().enumerate() {
            track.push(&sound(0.25, 480), 10 * MS);
            mixer.observe(number, track, reading(0, 0));
        }
        let mix = mix_ready(&mut mixer, &mut tracks, 10 * MS);
        assert_eq!(mix, vec![0.5; 480]);
        // Only the first goes on: nothing is mixed for 20 ms, then it is
        // mixed without the other.
        for step in 2..4 {
            tracks[0].push(&sound(0.25, 480), step * 10 * MS);
            let mix = mix_ready(&mut mixer, &mut tracks, step * 10 * MS);
            assert!(mix.is_empty(), "step {step}");
        }
        tracks[0].push(&sound(0.25, 480), 40 * MS);
        assert_eq!(mix_ready(&mut mixer, &mut tracks, 40 * MS), vec![0.25; 480]);
        // Once the other is paused it holds nothing back.
        tracks[0].push(&sound(0.25, 480), 161 * MS);
        assert!(tracks[1].pauses(161 * MS));
        assert!(!tracks[1].pauses(162 * MS), "said once");
        assert_eq!(
            mix_ready(&mut mixer, &mut tracks, 161 * MS),
            vec![0.25; 480 * 3]
        );
    }

    #[test]
    fn a_stream_that_pauses_comes_back_in_its_place() {
        let mut mixer = Mixer::new(0);
        let mut tracks = [Track::new()];
        tracks[0].push(&sound(0.5, 480), 10 * MS);
        mixer.observe(0, &mut tracks[0], reading(0, 0));
        assert_eq!(mix_ready(&mut mixer, &mut tracks, 10 * MS).len(), 480);
        assert!(tracks[0].pauses(500 * MS));
        let gap = mix_ready(&mut mixer, &mut tracks, 500 * MS);
        assert!(gap.iter().all(|&sample| sample == 0.0));
        assert_eq!(mixer.time_ns(), 480 * MS);
        // It goes on at 500 ms: nothing is lost before the first reading.
        tracks[0].push(&sound(0.5, 480), 510 * MS);
        assert!(mix_ready(&mut mixer, &mut tracks, 510 * MS).len() <= 480);
        mixer.observe(0, &mut tracks[0], reading(500, 480));
        let mix = mix_ready(&mut mixer, &mut tracks, 511 * MS);
        assert_eq!(mixer.time_ns(), 510 * MS);
        assert_eq!(mix.iter().filter(|&&sample| sample > 0.4).count(), 480);
        assert_eq!(mix.last(), Some(&0.5));
    }

    #[test]
    fn the_mix_follows_the_clock_of_its_reference() {
        let mut mixer = Mixer::new(0);
        let mut tracks = [Track::new()];
        // A device 1000 ppm slow: 480 frames take 10.01 ms.
        for step in 0..1_000_i64 {
            let at_ns = step * 10_010_000;
            tracks[0].push(&sound(0.1, 480), at_ns);
            let frame = f64::from(u32::try_from(step).unwrap()) * 480.0;
            mixer.observe(0, &mut tracks[0], Reading { at_ns, frame });
            let mix = mix_ready(&mut mixer, &mut tracks, at_ns);
            assert_eq!(mix, vec![0.1; 480], "no frame added or lost");
        }
        let error = mixer.time_ns() - 1_000 * 10_010_000;
        assert!(error.abs() < 200_000, "{error} ns");
    }

    #[test]
    fn a_stream_far_from_its_time_is_moved() {
        let mut mixer = Mixer::new(0);
        let mut tracks = [Track::new(), Track::new()];
        for (number, track) in tracks.iter_mut().enumerate() {
            track.push(&sound(0.1, 480), 10 * MS);
            mixer.observe(number, track, reading(0, 0));
        }
        mixer.ready(tracks.iter().enumerate(), 10 * MS);
        // The clocks drift apart, 0.02 ms at a time.
        for step in 1..1_500_i32 {
            let at_ns = i64::from(step) * 10 * MS;
            let frame = f64::from(step) * 480.0;
            mixer.observe(0, &mut tracks[0], Reading { at_ns, frame });
            mixer.observe(
                1,
                &mut tracks[1],
                Reading {
                    at_ns: at_ns + i64::from(step) * 20_000,
                    frame,
                },
            );
        }
        let place = tracks[1].place.unwrap();
        assert!(place >= 960, "{place}");
        assert_eq!(tracks[0].place, Some(0));
    }
}

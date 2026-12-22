//! Stored packets decoded, played at another speed, marked and encoded
//! again with the stream's settings (`TASK.md` 17.7a, 17.7d; ADR-0301).
//!
//! **Time.** The output starts at 0 with the first picture. The picture at
//! output time `t` is the one shown at `t × speed` of the content: frames
//! are left out when it plays faster and shown again when it plays slower,
//! so the output keeps the stream's frame rate. The sound is stretched to
//! the same clock ([`TimeStretch`]), its first sample being the content's
//! at the first picture.
//!
//! **Capture times.** Every packet made carries the capture time of the
//! newest content in it: its picture's, or the last sample's of its AAC
//! frame. The leak guard judges it by that, as a stored packet.
//!
//! Sans I/O and without a thread: [`super::run`] feeds it from the store.

use std::collections::VecDeque;
use std::sync::Arc;

use openrecord_media_core::{
    AudioFrame, ChannelLayout, FrameRate, SampleFormat, Timestamp, VideoFrame,
};

use super::picture::to_bgra;
use super::stretch::TimeStretch;
use super::{marker, Speed};
use crate::ports::compositor::FrameConverter;
use crate::ports::decoding::VideoDecoder;
use crate::ports::encoding::{AudioEncoder, EncodedPacket, VideoEncoder};
use crate::ports::live_audio::AudioDecoder;
use crate::services::delay_protection::clip::ClipStudio;
use crate::services::delay_protection::slate::{feed_video, AAC_FRAME};
use crate::services::delay_timeline::Track;

/// How the content is played.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Retiming {
    /// How fast.
    pub speed: Speed,
    /// Whether the REPLAY sign is drawn on the picture.
    pub marked: bool,
}

/// A packet made, on the output's own clock.
#[derive(Debug, Clone)]
pub struct Retimed {
    /// Its track of the stream.
    pub track: Track,
    /// The packet, stamped from the output's start.
    pub packet: EncodedPacket,
    /// When it leaves, from the output's start, in nanoseconds: its
    /// decoding time.
    pub at_ns: i64,
    /// Capture time of the newest content in it, in nanoseconds of the
    /// media clock.
    pub capture_ns: i64,
}

/// The content shown now, and when it was captured.
struct Shown {
    /// As the encoder takes it.
    drawn: VideoFrame,
    capture_ns: i64,
}

/// One audio track of the stream.
#[derive(Debug)]
pub struct TrackCodecs {
    /// Decodes what the store holds.
    pub decoder: Box<dyn AudioDecoder>,
    /// Encodes as the stream does.
    pub encoder: Box<dyn AudioEncoder + Send>,
}

struct Sound {
    codecs: TrackCodecs,
    stretch: TimeStretch,
    channels: usize,
    rate: u32,
    layout: ChannelLayout,
    /// Source frames to leave out before the first picture, or silent ones
    /// to put before the first sample; settled at the first packet.
    aligned: bool,
    skip: usize,
    /// End of each packet given to the stretch, in source frames, and its
    /// capture time.
    given: VecDeque<(u64, i64)>,
    /// Stretched samples not encoded yet, and for each step made the frame
    /// it ends at and its newest capture.
    ready: Vec<f32>,
    steps: VecDeque<(u64, i64)>,
    stretched: u64,
    /// AAC frames fed, and the newest capture in each not given back yet.
    fed: u64,
    captures: VecDeque<(u64, i64)>,
}

impl std::fmt::Debug for Sound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sound")
            .field("rate", &self.rate)
            .field("channels", &self.channels)
            .field("fed", &self.fed)
            .finish_non_exhaustive()
    }
}

/// Plays stored content at another speed; see the module documentation.
#[derive(Debug)]
pub struct Retimer {
    retiming: Retiming,
    decoder: Box<dyn VideoDecoder>,
    encoder: Box<dyn VideoEncoder + Send>,
    converter: Box<dyn FrameConverter>,
    rate: FrameRate,
    /// Presentation time of the first picture, in ns.
    origin_ns: i64,
    /// Capture times of the packets still in the decoder, by their
    /// presentation time in ns.
    decoding: VecDeque<(i64, i64)>,
    pictures: Vec<VideoFrame>,
    shown: Option<Shown>,
    /// When the picture shown began, in ns of the content.
    shown_at_ns: i64,
    /// The next picture of the output.
    next: i64,
    /// Capture times of the pictures still in the encoder, by output
    /// number.
    encoding: VecDeque<(i64, i64)>,
    sounds: Vec<Sound>,
    out: Vec<Retimed>,
    scratch: Vec<EncodedPacket>,
}

impl std::fmt::Debug for Shown {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shown")
            .field("capture_ns", &self.capture_ns)
            .finish_non_exhaustive()
    }
}

/// Why content could not be played at another speed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct RetimeError(pub String);

fn failed(error: impl std::fmt::Display) -> RetimeError {
    RetimeError(error.to_string())
}

fn ns(time: Timestamp) -> Result<i64, RetimeError> {
    time.as_nanos().map_err(failed)
}

impl Retimer {
    /// Content whose first picture is shown at `origin`, decoded by
    /// `decoder` and encoded by `studio`, whose own audio encoder is not
    /// used: each stream track has its `sounds`.
    ///
    /// # Errors
    ///
    /// A track's channel count has no standard layout.
    pub fn new(
        studio: ClipStudio,
        decoder: Box<dyn VideoDecoder>,
        sounds: Vec<TrackCodecs>,
        origin: Timestamp,
        retiming: Retiming,
    ) -> Result<Self, RetimeError> {
        let (encoder, converter, _) = studio.into_parts();
        let rate = encoder.config().frame_rate;
        let sounds = sounds
            .into_iter()
            .map(|codecs| {
                let config = *codecs.encoder.config();
                let layout = ChannelLayout::from_channel_count(config.channels)
                    .filter(|_| config.sample_rate > 0)
                    .ok_or_else(|| {
                        failed(format!("{} audio channels have no layout", config.channels))
                    })?;
                Ok(Sound {
                    stretch: TimeStretch::new(config.sample_rate, config.channels, retiming.speed),
                    channels: usize::from(config.channels),
                    rate: config.sample_rate,
                    layout,
                    codecs,
                    aligned: false,
                    skip: 0,
                    given: VecDeque::new(),
                    ready: Vec::new(),
                    steps: VecDeque::new(),
                    stretched: 0,
                    fed: 0,
                    captures: VecDeque::new(),
                })
            })
            .collect::<Result<Vec<_>, RetimeError>>()?;
        Ok(Self {
            retiming,
            decoder,
            encoder,
            converter,
            rate,
            origin_ns: ns(origin)?,
            decoding: VecDeque::new(),
            pictures: Vec::new(),
            shown: None,
            shown_at_ns: 0,
            next: 0,
            encoding: VecDeque::new(),
            sounds,
            out: Vec::new(),
            scratch: Vec::new(),
        })
    }

    /// Whether `record` is the codec configuration of what this makes.
    #[must_use]
    pub fn makes_video_of(&self, record: Option<&bytes::Bytes>) -> bool {
        self.encoder.codec_config().as_ref() == record
    }

    /// Give a stored video packet captured at `capture_ns`; the first is
    /// the keyframe at the origin.
    ///
    /// # Errors
    ///
    /// The packet cannot be decoded, or its picture not encoded.
    pub fn video(&mut self, packet: &EncodedPacket, capture_ns: i64) -> Result<(), RetimeError> {
        self.decoding.push_back((ns(packet.pts)?, capture_ns));
        self.decoder.feed(packet).map_err(failed)?;
        self.decoder.drain(&mut self.pictures).map_err(failed)?;
        self.show_decoded()
    }

    fn show_decoded(&mut self) -> Result<(), RetimeError> {
        for picture in std::mem::take(&mut self.pictures) {
            let shown_at = ns(picture.pts())?;
            let at = self
                .decoding
                .iter()
                .position(|(pts, _)| *pts == shown_at)
                .ok_or_else(|| failed("a decoded picture matches no packet"))?;
            let capture_ns = self
                .decoding
                .remove(at)
                .map_or(i64::MAX, |(_, capture)| capture);
            // What was shown stays until this picture's time.
            self.shown_at_ns = shown_at.saturating_sub(self.origin_ns);
            self.show_until(self.shown_at_ns)?;
            let picture = if self.retiming.marked {
                marker::draw(&picture)
            } else {
                picture
            };
            self.shown = Some(Shown {
                drawn: self.drawn(picture)?,
                capture_ns,
            });
        }
        Ok(())
    }

    /// `picture` as the encoder takes it: as it is when it already fits, else
    /// through the converter.
    fn drawn(&mut self, picture: VideoFrame) -> Result<VideoFrame, RetimeError> {
        let config = self.encoder.config();
        let fits = picture.storage() == self.encoder.input_storage()
            && picture.format() == config.input_pixel_format
            && picture.size() == (config.width, config.height);
        if fits {
            return Ok(picture);
        }
        self.converter.convert(&to_bgra(&picture)).map_err(failed)
    }

    /// When picture `index` of the output is shown, in ns of the content
    /// from the origin.
    fn content_ns(&self, index: i64) -> i64 {
        let at = self.rate.pts(index).as_nanos().unwrap_or(i64::MAX);
        self.retiming.speed.source_ns(at)
    }

    /// Encode the picture shown for every output picture whose content
    /// time is before `content_ns`.
    fn show_until(&mut self, content_ns: i64) -> Result<(), RetimeError> {
        // Half a source frame of slack: stored times are rounded.
        let slack = self
            .rate
            .frame_duration()
            .and_then(|frame| i64::try_from(frame.as_nanos() / 4).ok())
            .unwrap_or(0);
        while self.content_ns(self.next).saturating_add(slack) < content_ns {
            let Some(shown) = &self.shown else {
                return Ok(());
            };
            let frame = shown.drawn.with_pts(self.rate.pts(self.next));
            self.encoding.push_back((self.next, shown.capture_ns));
            feed_video(self.encoder.as_mut(), &frame, &mut self.scratch).map_err(failed)?;
            self.next += 1;
            self.take_video()?;
        }
        Ok(())
    }

    fn take_video(&mut self) -> Result<(), RetimeError> {
        for packet in self.scratch.drain(..) {
            let shown_ns = packet.pts.as_nanos().map_err(failed)?;
            // The picture this packet holds, by its time.
            let at = self.encoding.iter().position(|(index, _)| {
                self.rate
                    .pts(*index)
                    .as_nanos()
                    .is_ok_and(|time| (time - shown_ns).abs() < 1_000)
            });
            let capture_ns = at
                .and_then(|at| self.encoding.remove(at))
                .map(|(_, capture)| capture)
                .ok_or_else(|| failed("an encoded picture matches none that was fed"))?;
            self.out.push(Retimed {
                track: Track::Video,
                at_ns: ns(packet.dts)?,
                packet,
                capture_ns,
            });
        }
        Ok(())
    }

    /// Give a stored packet of audio track `index`, captured at
    /// `capture_ns`. A track the output does not have is left out.
    ///
    /// # Errors
    ///
    /// The packet cannot be decoded, or its sound not encoded.
    pub fn audio(
        &mut self,
        index: usize,
        packet: &EncodedPacket,
        capture_ns: i64,
    ) -> Result<(), RetimeError> {
        let origin_ns = self.origin_ns;
        let Some(sound) = self.sounds.get_mut(index) else {
            return Ok(());
        };
        sound.give(packet, capture_ns, origin_ns)?;
        sound.encode(false)?;
        let track = Track::Audio(u8::try_from(index).unwrap_or(u8::MAX));
        sound.take(track, false, &mut self.out)
    }

    /// The content ends: play what is left of it.
    ///
    /// # Errors
    ///
    /// A codec failed.
    pub fn finish(&mut self) -> Result<(), RetimeError> {
        self.decoder.flush(&mut self.pictures).map_err(failed)?;
        self.show_decoded()?;
        // The last picture lasts one frame of the content.
        let frame_ns = self
            .rate
            .frame_duration()
            .and_then(|frame| i64::try_from(frame.as_nanos()).ok())
            .unwrap_or(0);
        self.show_until(self.shown_at_ns.saturating_add(frame_ns))?;
        self.encoder.flush(&mut self.scratch).map_err(failed)?;
        self.take_video()?;
        for (index, sound) in self.sounds.iter_mut().enumerate() {
            sound.stretch.end();
            sound.pull();
            sound.encode(true)?;
            let track = Track::Audio(u8::try_from(index).unwrap_or(u8::MAX));
            sound.take(track, true, &mut self.out)?;
        }
        Ok(())
    }

    /// How long the output is so far, in nanoseconds.
    #[must_use]
    pub fn length_ns(&self) -> i64 {
        self.rate.pts(self.next).as_nanos().unwrap_or(i64::MAX)
    }

    /// The packets made since the last call, each track in decoding order.
    pub fn made(&mut self) -> std::vec::Drain<'_, Retimed> {
        self.out.drain(..)
    }
}

impl Sound {
    /// Decode `packet`, whose first sample is shown at its time, and
    /// stretch it from the content's origin on.
    fn give(
        &mut self,
        packet: &EncodedPacket,
        capture_ns: i64,
        origin_ns: i64,
    ) -> Result<(), RetimeError> {
        let mut samples = Vec::new();
        self.codecs
            .decoder
            .decode(&packet.data, &mut samples)
            .map_err(failed)?;
        if !self.aligned {
            self.aligned = true;
            let after_ns = i128::from(ns(packet.pts)?) - i128::from(origin_ns);
            let frames = after_ns * i128::from(self.rate) / 1_000_000_000;
            let count = usize::try_from(frames.unsigned_abs()).unwrap_or(usize::MAX);
            if frames < 0 {
                self.skip = count;
            } else {
                // At most a second: later sound is not the first of it.
                let silent = count.min(self.rate as usize);
                self.stretch.push(&vec![0.0; silent * self.channels]);
            }
        }
        let skipped = self.skip.min(samples.len() / self.channels);
        self.skip -= skipped;
        self.stretch.push(&samples[skipped * self.channels..]);
        self.given.push_back((self.stretch.given(), capture_ns));
        self.pull();
        Ok(())
    }

    /// Take what the stretch has ready, with the newest capture in it.
    fn pull(&mut self) {
        let made = self.stretch.pull(&mut self.ready);
        if made == 0 {
            return;
        }
        self.stretched += made as u64;
        let reached = self.stretch.reached();
        while self.given.len() > 1 && self.given[0].0 < reached {
            self.given.pop_front();
        }
        let capture_ns = self.given.front().map_or(i64::MAX, |(_, capture)| *capture);
        self.steps.push_back((self.stretched, capture_ns));
    }

    /// Encode every whole AAC frame ready; at the end, the rest too.
    fn encode(&mut self, end: bool) -> Result<(), RetimeError> {
        let step = AAC_FRAME as usize * self.channels;
        if end && !self.ready.is_empty() {
            let whole = self.ready.len().div_ceil(step) * step;
            self.ready.resize(whole, 0.0);
        }
        let whole = self.ready.len() / step;
        for index in 0..whole {
            let samples = &self.ready[index * step..(index + 1) * step];
            let data: Vec<u8> = samples
                .iter()
                .flat_map(|sample| sample.to_le_bytes())
                .collect();
            let first = self.fed * u64::from(AAC_FRAME);
            let last = first + u64::from(AAC_FRAME);
            while self.steps.len() > 1 && self.steps[0].0 < last {
                self.steps.pop_front();
            }
            let capture_ns = self.steps.front().map_or(i64::MAX, |(_, capture)| *capture);
            self.captures.push_back((self.fed, capture_ns));
            self.codecs
                .encoder
                .feed(&AudioFrame {
                    format: SampleFormat::F32Interleaved,
                    layout: self.layout,
                    sample_rate: self.rate,
                    samples_per_channel: AAC_FRAME,
                    data: Arc::from(data),
                    pts: Timestamp::new(i64::try_from(first).map_err(failed)?, self.rate),
                })
                .map_err(failed)?;
            self.fed += 1;
        }
        self.ready.drain(..whole * step);
        Ok(())
    }

    /// Hand over the packets the encoder has, past its priming; every one
    /// left at the `end`.
    fn take(&mut self, track: Track, end: bool, out: &mut Vec<Retimed>) -> Result<(), RetimeError> {
        let mut packets = Vec::new();
        self.codecs.encoder.drain(&mut packets).map_err(failed)?;
        if end {
            self.codecs.encoder.flush(&mut packets).map_err(failed)?;
        }
        for packet in packets {
            let Ok(first) = u64::try_from(packet.pts.ticks) else {
                continue;
            };
            // The newest AAC frame it holds samples of.
            let frame = (first + u64::from(AAC_FRAME) - 1) / u64::from(AAC_FRAME);
            while self.captures.len() > 1 && self.captures[0].0 < frame {
                self.captures.pop_front();
            }
            let capture_ns = self
                .captures
                .front()
                .map_or(i64::MAX, |(_, capture)| *capture);
            out.push(Retimed {
                track,
                at_ns: ns(packet.pts)?,
                packet,
                capture_ns,
            });
        }
        Ok(())
    }
}

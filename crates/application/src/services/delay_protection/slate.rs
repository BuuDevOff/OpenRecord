//! The emergency slate and its silent audio (`TASK.md` 17.6c, ADR-0089
//! § 7, ADR-0224, `docs/architecture/instant-delay.md` § 8.2).
//!
//! The slate is prepared when the stream profile is set, not during the
//! live: [`prepare_slate_video`] draws one picture ([`slate_picture`]: a
//! dark grey frame with a light pause sign in the middle, no text, so it
//! needs no font and no language) and encodes one clip of it through the
//! [`VideoEncoder`] the caller opened with the live stream's settings;
//! [`prepare_silent_audio`] encodes digital silence through the live
//! stream's [`AudioEncoder`] (AAC only). [`EmergencySlate`] keeps both,
//! loops them through the cursor's output timeline (each loop starts at
//! the clip's keyframe), and tells whether they fit a connection
//! ([`EmergencySlate::state_for`]): the same codec, size, rate and audio
//! format, and the same codec configuration bytes, or only their own
//! sequence header (ADR-0089 open question 2), or another profile.
//!
//! The clip lasts one GOP of the live settings, at most
//! [`MAX_SLATE_FRAMES`] frames, and must come back as one packet per
//! frame, starting with a keyframe, in decoding order. The silent audio
//! covers the clip. An encoder that takes GPU frames is refused by name,
//! unless the program's own [`FrameConverter`] brings the picture to it
//! ([`EmergencySlate::prepare_through`]), as it brings the canvas.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use openrecord_media_core::{
    AudioFrame, ChannelLayout, FrameStorage, PixelFormat, SampleFormat, Timestamp, VideoFrame,
};
use thiserror::Error;

use crate::ports::compositor::{CompositorError, FrameConverter};
use crate::ports::encoding::{
    AudioCodec, AudioEncoder, AudioEncoderConfig, EncodedPacket, EncoderError, VideoCodec,
    VideoEncoder, VideoEncoderConfig,
};

use super::fallback::SlateState;
use super::guard::SyntheticMark;

/// The longest slate clip, in frames: 10 s at 60 fps.
pub const MAX_SLATE_FRAMES: u32 = 600;

/// Luma of the slate's background (limited and full range alike).
pub const BACKGROUND_LUMA: u8 = 40;

/// Luma of the pause sign.
pub const SIGN_LUMA: u8 = 200;

/// How long an encoder may stay busy with nothing to give before it takes
/// a frame: a graphics card's may take a moment to ask for its first one.
const BUSY_WAIT: Duration = Duration::from_secs(3);

/// Neutral chroma.
const NEUTRAL_CHROMA: u8 = 128;

/// Samples per channel in one AAC frame.
pub(crate) const AAC_FRAME: u32 = 1_024;

/// Silent frames encoded before the ones kept, so that the kept frames
/// do not carry an encoder's start-up.
const SILENT_LEAD: u32 = 2;

/// Silent frames encoded after the ones kept, so that a flush cannot
/// shorten them.
pub(super) const SILENT_TAIL: u32 = 2;

/// Why the slate or its silent audio could not be prepared.
#[derive(Debug, Clone, Error)]
pub enum SlateError {
    /// The encoder takes GPU frames; the slate is drawn in CPU memory.
    #[error("the emergency slate is drawn in CPU memory; this encoder takes {0:?} frames")]
    GpuInput(FrameStorage),
    /// A pixel format the slate is not drawn in.
    #[error("the emergency slate cannot be drawn in {0:?}")]
    PixelFormat(PixelFormat),
    /// A size of zero, or an odd size in a 4:2:0 format.
    #[error("the emergency slate cannot be drawn at {width}x{height} in {format:?}")]
    Size {
        /// Width asked.
        width: u32,
        /// Height asked.
        height: u32,
        /// Pixel format asked.
        format: PixelFormat,
    },
    /// A frame rate of zero.
    #[error("the emergency slate needs a frame rate above zero")]
    FrameRate,
    /// Silent frames for another codec than AAC.
    #[error("silent audio is prepared for AAC only, not {0:?}")]
    NotAac(AudioCodec),
    /// A channel count with no standard layout, or a sample rate of zero.
    #[error("silent audio cannot be prepared for {channels} channels at {sample_rate} Hz")]
    AudioFormat {
        /// Channels asked.
        channels: u8,
        /// Sample rate asked.
        sample_rate: u32,
    },
    /// Not one packet per frame.
    #[error("the encoder gave {got} packets for {expected} frames")]
    PacketCount {
        /// Packets expected.
        expected: u32,
        /// Packets given.
        got: usize,
    },
    /// The clip does not start with a keyframe.
    #[error("the emergency slate does not start with a keyframe")]
    NoKeyframe,
    /// A packet of another codec than the session's.
    #[error("the encoder gave a packet of another codec than {0:?}")]
    WrongCodec(VideoCodec),
    /// Decoding times that do not grow, or a presentation before its
    /// decoding.
    #[error("the encoder's packets are not in decoding order")]
    OutOfOrder,
    /// Silent audio shorter than the clip.
    #[error("{audio} silent frames do not cover a slate that needs {needed}")]
    ShortAudio {
        /// Silent frames prepared.
        audio: usize,
        /// Silent frames the clip needs.
        needed: u32,
    },
    /// The stream's encoders cannot be used for a clip.
    #[error("the stream's encoders cannot encode a clip: {0}")]
    Unavailable(String),
    /// What a clip shows or plays cannot be read.
    #[error("the clip cannot be read: {0}")]
    Media(String),
    /// The encoder failed.
    #[error(transparent)]
    Encoder(#[from] EncoderError),
    /// The converter failed.
    #[error(transparent)]
    Converter(#[from] CompositorError),
}

/// The slate picture for `config` (its size, pixel format and colour
/// space), presented at `pts`.
///
/// # Errors
///
/// [`SlateError::PixelFormat`] for a format other than NV12, I420, BGRA
/// and RGBA; [`SlateError::Size`] for a size of zero, or an odd one in
/// NV12 or I420.
pub fn slate_picture(
    config: &VideoEncoderConfig,
    pts: Timestamp,
) -> Result<VideoFrame, SlateError> {
    let (width, height, format) = (config.width, config.height, config.input_pixel_format);
    let refused_size = SlateError::Size {
        width,
        height,
        format,
    };
    if width == 0 || height == 0 {
        return Err(refused_size);
    }
    let w = width as usize;
    let h = height as usize;
    let (stride, data) = match format {
        PixelFormat::Nv12 | PixelFormat::I420 => {
            if width % 2 != 0 || height % 2 != 0 {
                return Err(refused_size);
            }
            let mut data = vec![NEUTRAL_CHROMA; w * h + w * h / 2];
            data[..w * h].fill(BACKGROUND_LUMA);
            paint_sign(w, h, |x, y| data[y * w + x] = SIGN_LUMA);
            (width, data)
        }
        PixelFormat::Bgra8 | PixelFormat::Rgba8 => {
            let mut data =
                [BACKGROUND_LUMA, BACKGROUND_LUMA, BACKGROUND_LUMA, u8::MAX].repeat(w * h);
            paint_sign(w, h, |x, y| {
                let at = (y * w + x) * 4;
                data[at..at + 3].fill(SIGN_LUMA);
            });
            (width.checked_mul(4).ok_or(refused_size)?, data)
        }
        PixelFormat::P010 | PixelFormat::I422 | PixelFormat::I444 => {
            return Err(SlateError::PixelFormat(format))
        }
    };
    Ok(VideoFrame::Cpu {
        format,
        width,
        height,
        stride,
        data: Arc::from(data),
        color_space: config.color_space,
        pts,
    })
}

/// Where the pause sign lies: two bars, each one sixteenth of the height
/// wide and a quarter of it tall, one bar width apart, centred. Returns
/// the bar width, the left edge and the top edge.
fn sign(width: usize, height: usize) -> (usize, usize, usize) {
    let unit = (height / 16).max(1);
    let left = width.saturating_sub(3 * unit) / 2;
    let top = height.saturating_sub(4 * unit) / 2;
    (unit, left, top)
}

/// Call `paint` for every pixel of the pause sign.
fn paint_sign(width: usize, height: usize, mut paint: impl FnMut(usize, usize)) {
    let (unit, left, top) = sign(width, height);
    for y in top..(top + 4 * unit).min(height) {
        for bar in [left, left + 2 * unit] {
            for x in bar..(bar + unit).min(width) {
                paint(x, y);
            }
        }
    }
}

/// Whether `(x, y)` lies on the pause sign of a `width` by `height`
/// slate.
#[must_use]
pub fn on_sign(width: u32, height: u32, x: u32, y: u32) -> bool {
    let (x, y) = (x as usize, y as usize);
    let (unit, left, top) = sign(width as usize, height as usize);
    let in_bar = |bar: usize| (bar..bar + unit).contains(&x);
    (top..top + 4 * unit).contains(&y) && (in_bar(left) || in_bar(left + 2 * unit))
}

/// Frames in one slate clip for `config`: one GOP, between 1 and
/// [`MAX_SLATE_FRAMES`].
#[must_use]
pub fn slate_frames(config: &VideoEncoderConfig) -> u32 {
    config
        .gop
        .keyframe_interval_frames
        .clamp(1, MAX_SLATE_FRAMES)
}

/// The encoded slate clip.
#[derive(Debug, Clone)]
pub struct SlateVideo {
    pub(super) config: VideoEncoderConfig,
    pub(super) codec_config: Option<Bytes>,
    pub(super) packets: Vec<EncodedPacket>,
}

impl SlateVideo {
    /// A clip of `packets` made otherwise, for tests of what plays it.
    #[cfg(test)]
    pub(crate) fn from_packets(
        config: VideoEncoderConfig,
        codec_config: Option<Bytes>,
        packets: Vec<EncodedPacket>,
    ) -> Result<Self, SlateError> {
        let frames = u32::try_from(packets.len()).unwrap_or(u32::MAX);
        check_clip(&config, frames, &packets)?;
        Ok(Self {
            config,
            codec_config,
            packets,
        })
    }

    /// The settings it was encoded with.
    #[must_use]
    pub const fn config(&self) -> &VideoEncoderConfig {
        &self.config
    }

    /// The encoder's codec configuration record (avcC, hvcC, av1C).
    #[must_use]
    pub fn codec_config(&self) -> Option<&Bytes> {
        self.codec_config.as_ref()
    }

    /// The clip's packets, one per frame, the first a keyframe, stamped
    /// from frame 0 in the encoder's time base.
    #[must_use]
    pub fn packets(&self) -> &[EncodedPacket] {
        &self.packets
    }
}

/// Feed `frame` to `encoder`, draining while it is busy, for as long as it
/// gives packets and [`BUSY_WAIT`] after the last ones.
pub(crate) fn feed_video(
    encoder: &mut dyn VideoEncoder,
    frame: &VideoFrame,
    out: &mut Vec<EncodedPacket>,
) -> Result<(), EncoderError> {
    let mut deadline = Instant::now() + BUSY_WAIT;
    loop {
        match encoder.feed(frame) {
            Ok(()) => return encoder.drain(out),
            Err(EncoderError::EncoderBusy) => {
                let before = out.len();
                encoder.drain(out)?;
                if out.len() > before {
                    deadline = Instant::now() + BUSY_WAIT;
                } else if Instant::now() >= deadline {
                    return Err(EncoderError::EncoderBusy);
                } else {
                    std::thread::sleep(Duration::from_millis(1));
                }
            }
            Err(error) => return Err(error),
        }
    }
}

/// Encode one slate clip ([`slate_frames`] frames of [`slate_picture`])
/// through `encoder`, opened with the live stream's video settings.
///
/// # Errors
///
/// [`SlateError::GpuInput`] for an encoder that takes GPU frames, the
/// errors of [`slate_picture`], an encoder's error, and a clip that is
/// not one packet per frame starting with a keyframe in decoding order.
pub fn prepare_slate_video(encoder: &mut dyn VideoEncoder) -> Result<SlateVideo, SlateError> {
    let storage = encoder.input_storage();
    if storage != FrameStorage::Cpu {
        return Err(SlateError::GpuInput(storage));
    }
    let config = encoder.config().clone();
    if config.frame_rate.num == 0 || config.frame_rate.den == 0 {
        return Err(SlateError::FrameRate);
    }
    let picture = slate_picture(&config, config.frame_rate.pts(0))?;
    encode_clip(encoder, &picture)
}

/// [`prepare_slate_video`] with the picture brought to the encoder's
/// format and storage by `converter`, the program's own: for an encoder
/// that takes GPU frames.
///
/// # Errors
///
/// [`SlateError::GpuInput`] when `converter` gives frames of another
/// storage than the encoder takes, its error, and those of
/// [`prepare_slate_video`].
pub fn prepare_slate_video_through(
    encoder: &mut dyn VideoEncoder,
    converter: &mut dyn FrameConverter,
) -> Result<SlateVideo, SlateError> {
    let storage = encoder.input_storage();
    if storage != converter.output_storage() {
        return Err(SlateError::GpuInput(storage));
    }
    let config = encoder.config().clone();
    if config.frame_rate.num == 0 || config.frame_rate.den == 0 {
        return Err(SlateError::FrameRate);
    }
    // The canvas's size, as a picture any converter takes.
    let drawn = VideoEncoderConfig {
        input_pixel_format: PixelFormat::Bgra8,
        ..config.clone()
    };
    let picture = converter.convert(&slate_picture(&drawn, config.frame_rate.pts(0))?)?;
    encode_clip(encoder, &picture)
}

/// One clip of `picture`, which `encoder` takes as it is.
fn encode_clip(
    encoder: &mut dyn VideoEncoder,
    picture: &VideoFrame,
) -> Result<SlateVideo, SlateError> {
    let config = encoder.config().clone();
    let frames = slate_frames(&config);
    let mut packets = Vec::with_capacity(frames as usize);
    for index in 0..frames {
        let frame = picture.with_pts(config.frame_rate.pts(i64::from(index)));
        feed_video(encoder, &frame, &mut packets)?;
    }
    encoder.flush(&mut packets)?;
    check_clip(&config, frames, &packets)?;
    Ok(SlateVideo {
        codec_config: encoder.codec_config(),
        config,
        packets,
    })
}

pub(super) fn check_clip(
    config: &VideoEncoderConfig,
    frames: u32,
    packets: &[EncodedPacket],
) -> Result<(), SlateError> {
    if packets.len() != frames as usize {
        return Err(SlateError::PacketCount {
            expected: frames,
            got: packets.len(),
        });
    }
    if !packets.first().is_some_and(|first| first.is_keyframe) {
        return Err(SlateError::NoKeyframe);
    }
    if packets
        .iter()
        .any(|packet| packet.video_codec != Some(config.codec))
    {
        return Err(SlateError::WrongCodec(config.codec));
    }
    let ordered = packets.iter().all(|packet| {
        packet.pts.time_base_hz == packet.dts.time_base_hz && packet.dts.ticks <= packet.pts.ticks
    }) && packets.windows(2).all(|pair| {
        pair[0].dts.time_base_hz == pair[1].dts.time_base_hz
            && pair[0].dts.ticks < pair[1].dts.ticks
    });
    if ordered {
        Ok(())
    } else {
        Err(SlateError::OutOfOrder)
    }
}

/// Silent AAC frames.
#[derive(Debug, Clone)]
pub struct SilentAudio {
    pub(super) config: AudioEncoderConfig,
    pub(super) codec_config: Option<Bytes>,
    pub(super) packets: Vec<EncodedPacket>,
}

impl SilentAudio {
    /// Frames made otherwise, for tests of what plays them.
    #[cfg(test)]
    pub(crate) const fn from_packets(
        config: AudioEncoderConfig,
        codec_config: Option<Bytes>,
        packets: Vec<EncodedPacket>,
    ) -> Self {
        Self {
            config,
            codec_config,
            packets,
        }
    }

    /// The settings they were encoded with.
    #[must_use]
    pub const fn config(&self) -> &AudioEncoderConfig {
        &self.config
    }

    /// The encoder's `AudioSpecificConfig`.
    #[must_use]
    pub fn codec_config(&self) -> Option<&Bytes> {
        self.codec_config.as_ref()
    }

    /// The frames, stamped from sample 0 in `1 / sample_rate` ticks,
    /// 1024 samples apart.
    #[must_use]
    pub fn packets(&self) -> &[EncodedPacket] {
        &self.packets
    }
}

/// AAC frames that cover `frames` video frames of `video` at `audio`'s
/// sample rate: `ceil(frames × frame duration × rate / 1024)`.
#[must_use]
pub fn silent_frames_for(
    video: &VideoEncoderConfig,
    frames: u32,
    audio: &AudioEncoderConfig,
) -> u32 {
    let rate = video.frame_rate;
    let num = u128::from(frames) * u128::from(rate.den) * u128::from(audio.sample_rate);
    let den = u128::from(rate.num) * u128::from(AAC_FRAME);
    if den == 0 {
        return 0;
    }
    u32::try_from(num.div_ceil(den)).unwrap_or(u32::MAX)
}

/// Encode `frames` frames of digital silence through `encoder`, opened
/// with the live stream's audio settings.
///
/// # Errors
///
/// [`SlateError::NotAac`] for another codec, [`SlateError::AudioFormat`]
/// for a channel count with no standard layout or a rate of zero, an
/// encoder's error, and [`SlateError::PacketCount`] when the encoder gave
/// too few frames.
pub fn prepare_silent_audio(
    encoder: &mut dyn AudioEncoder,
    frames: u32,
) -> Result<SilentAudio, SlateError> {
    let config = *encoder.config();
    if config.codec != AudioCodec::Aac {
        return Err(SlateError::NotAac(config.codec));
    }
    let layout = ChannelLayout::from_channel_count(config.channels)
        .filter(|_| config.sample_rate > 0)
        .ok_or(SlateError::AudioFormat {
            channels: config.channels,
            sample_rate: config.sample_rate,
        })?;
    let bytes = AAC_FRAME as usize * usize::from(config.channels) * 2;
    let zeros: Arc<[u8]> = Arc::from(vec![0_u8; bytes]);
    let total = frames.saturating_add(SILENT_LEAD + SILENT_TAIL);
    let mut packets = Vec::with_capacity(total as usize + 1);
    for index in 0..total {
        let frame = AudioFrame {
            format: SampleFormat::I16Interleaved,
            layout,
            sample_rate: config.sample_rate,
            samples_per_channel: AAC_FRAME,
            data: Arc::clone(&zeros),
            pts: Timestamp::new(i64::from(index) * i64::from(AAC_FRAME), config.sample_rate),
        };
        encoder.feed(&frame)?;
        encoder.drain(&mut packets)?;
    }
    encoder.flush(&mut packets)?;
    let lead = SILENT_LEAD as usize;
    if packets.len() < lead + frames as usize {
        return Err(SlateError::PacketCount {
            expected: total,
            got: packets.len(),
        });
    }
    let kept = packets
        .drain(lead..lead + frames as usize)
        .zip(0_i64..)
        .map(|(packet, index)| {
            let at = Timestamp::new(index * i64::from(AAC_FRAME), config.sample_rate);
            EncodedPacket {
                pts: at,
                dts: at,
                is_keyframe: true,
                ..packet
            }
        })
        .collect();
    Ok(SilentAudio {
        config,
        codec_config: encoder.codec_config(),
        packets: kept,
    })
}

/// What a connection sent: the live stream's settings and codec
/// configuration records.
#[derive(Debug, Clone)]
pub struct ConnectionCodecs {
    /// Video settings of the live stream.
    pub video: VideoEncoderConfig,
    /// The video codec configuration record the connection sent.
    pub video_config: Option<Bytes>,
    /// Audio settings of the live stream.
    pub audio: AudioEncoderConfig,
    /// The `AudioSpecificConfig` the connection sent.
    pub audio_config: Option<Bytes>,
}

/// The prepared slate clip and the silent audio that covers it.
#[derive(Debug, Clone)]
pub struct EmergencySlate {
    video: SlateVideo,
    audio: SilentAudio,
}

impl EmergencySlate {
    /// Prepare both through encoders opened with the live stream's
    /// settings.
    ///
    /// # Errors
    ///
    /// The errors of [`prepare_slate_video`] and
    /// [`prepare_silent_audio`].
    pub fn prepare(
        video: &mut dyn VideoEncoder,
        audio: &mut dyn AudioEncoder,
    ) -> Result<Self, SlateError> {
        Self::with_silence(prepare_slate_video(video)?, audio)
    }

    /// [`Self::prepare`] with the picture brought to the video encoder by
    /// `converter` ([`prepare_slate_video_through`]).
    ///
    /// # Errors
    ///
    /// The errors of [`prepare_slate_video_through`] and
    /// [`prepare_silent_audio`].
    pub fn prepare_through(
        video: &mut dyn VideoEncoder,
        converter: &mut dyn FrameConverter,
        audio: &mut dyn AudioEncoder,
    ) -> Result<Self, SlateError> {
        Self::with_silence(prepare_slate_video_through(video, converter)?, audio)
    }

    /// `video` with the silence that covers it.
    fn with_silence(video: SlateVideo, audio: &mut dyn AudioEncoder) -> Result<Self, SlateError> {
        let needed = silent_frames_for(
            video.config(),
            u32::try_from(video.packets().len()).unwrap_or(u32::MAX),
            audio.config(),
        );
        let audio = prepare_silent_audio(audio, needed)?;
        Self::new(video, audio)
    }

    /// Keep `video` and `audio` together.
    ///
    /// # Errors
    ///
    /// [`SlateError::ShortAudio`] when the audio does not cover the clip.
    pub fn new(video: SlateVideo, audio: SilentAudio) -> Result<Self, SlateError> {
        let needed = silent_frames_for(
            video.config(),
            u32::try_from(video.packets().len()).unwrap_or(u32::MAX),
            audio.config(),
        );
        if audio.packets().len() < needed as usize {
            return Err(SlateError::ShortAudio {
                audio: audio.packets().len(),
                needed,
            });
        }
        Ok(Self { video, audio })
    }

    /// `video` for a stream without sound.
    pub(super) fn without_sound(video: SlateVideo) -> Self {
        Self {
            video,
            audio: SilentAudio {
                config: AudioEncoderConfig {
                    codec: AudioCodec::Aac,
                    sample_rate: 0,
                    channels: 0,
                    bitrate_kbps: 0,
                },
                codec_config: None,
                packets: Vec::new(),
            },
        }
    }

    /// The clip.
    #[must_use]
    pub const fn video(&self) -> &SlateVideo {
        &self.video
    }

    /// The silent audio.
    #[must_use]
    pub const fn audio(&self) -> &SilentAudio {
        &self.audio
    }

    /// The mark that lets the slate's packets through the leak guard.
    #[must_use]
    pub const fn mark(&self) -> SyntheticMark {
        SyntheticMark::new()
    }

    /// Whether the slate fits `connection`: [`SlateState::Mismatch`] for
    /// another codec, size, frame rate, colour space, audio codec, rate or
    /// channel count; [`SlateState::OwnSequenceHeader`] when they agree
    /// but a codec configuration record differs; [`SlateState::Matching`]
    /// otherwise.
    #[must_use]
    pub fn state_for(&self, connection: &ConnectionCodecs) -> SlateState {
        let (slate, live) = (self.video.config(), &connection.video);
        let (silence, sound) = (self.audio.config(), &connection.audio);
        let same_profile = slate.codec == live.codec
            && (slate.width, slate.height) == (live.width, live.height)
            && slate.frame_rate == live.frame_rate
            && slate.color_space == live.color_space
            && silence.codec == sound.codec
            && silence.sample_rate == sound.sample_rate
            && silence.channels == sound.channels;
        if !same_profile {
            return SlateState::Mismatch;
        }
        if self.video.codec_config() == connection.video_config.as_ref()
            && self.audio.codec_config() == connection.audio_config.as_ref()
        {
            SlateState::Matching
        } else {
            SlateState::OwnSequenceHeader
        }
    }
}

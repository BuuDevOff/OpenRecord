//! Clips encoded apart to play on a running stream's connections: the
//! emergency slate and the fillers of Instant Delay (`TASK.md` 17.6c,
//! 17.7b; ADR-0301).
//!
//! A clip must carry the codec configuration the connections already
//! announced, so it is encoded by a second session of the stream's own
//! encoders, opened with the stream's own settings ([`ClipEncoders`], given
//! by the program pipeline that streams). Its pictures are drawn in CPU
//! memory and go through a converter of the encoder's kind, which scales
//! them to the canvas and uploads them when the encoder takes GPU
//! frames.
//!
//! [`encode_clip`] encodes any pictures and sound ([`ClipMedia`]). It blocks
//! for as long as the encoders take: it runs on a thread of its own, never
//! on the scheduler, the encode loop or the interface.

use std::fmt;
use std::sync::Arc;

use openrecord_media_core::{AudioFrame, ChannelLayout, SampleFormat, Timestamp, VideoFrame};
use tracing::debug;

use super::slate::{
    check_clip, feed_video, silent_frames_for, EmergencySlate, SilentAudio, SlateError, SlateVideo,
    AAC_FRAME, SILENT_TAIL,
};
use crate::ports::compositor::{CanvasFormat, FrameConverter};
use crate::ports::encoding::{
    AudioCodec, AudioEncoder, AudioEncoderConfig, BackendId, EncodedPacket, EncodingPort,
    RateControlMode, VideoEncoder, VideoEncoderConfig,
};

/// A video encoder that can work on another thread.
type BoxedEncoder = Box<dyn VideoEncoder + Send>;

/// The parts that encode video as the program does: its encoder backend,
/// and a converter that hands the encoder pictures of the canvas from the
/// storage it takes.
pub struct ClipVideoParts {
    /// Opens the video encoder.
    pub encoding: Arc<dyn EncodingPort>,
    /// Draws a CPU picture on the canvas.
    pub converter: Box<dyn FrameConverter>,
}

/// Makes [`ClipVideoParts`], or says why it cannot. The composition root
/// gives it with the pipeline: it knows the device the program encodes on.
///
/// Given back whole at each clip, so nothing of it is kept open between
/// two.
pub type ClipVideoFactory = Arc<dyn Fn() -> Result<ClipVideoParts, String> + Send + Sync>;

impl fmt::Debug for ClipVideoParts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClipVideoParts")
            .field("converter", &self.converter)
            .finish_non_exhaustive()
    }
}

/// The audio a clip is encoded with: the stream's track.
#[derive(Clone)]
pub struct ClipAudio {
    /// Opens the audio encoder.
    pub encoding: Arc<dyn EncodingPort>,
    /// The track's backend.
    pub backend: BackendId,
    /// The track's settings.
    pub config: AudioEncoderConfig,
}

impl fmt::Debug for ClipAudio {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClipAudio")
            .field("backend", &self.backend)
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

/// Opens a second session of a running stream's encoders, with its own
/// settings, for a clip; see the module documentation.
#[derive(Clone)]
pub struct ClipEncoders {
    video: ClipVideoFactory,
    backend: BackendId,
    config: VideoEncoderConfig,
    rate: Option<RateControlMode>,
    audio: Option<ClipAudio>,
}

impl fmt::Debug for ClipEncoders {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClipEncoders")
            .field("backend", &self.backend)
            .field("config", &self.config)
            .field("audio", &self.audio.as_ref().map(|audio| audio.config))
            .finish_non_exhaustive()
    }
}

impl ClipEncoders {
    /// Clips as a stream encodes them: video through `backend` with
    /// `config` on the parts of `video`, and sound through `audio`, `None`
    /// for a stream without sound.
    #[must_use]
    pub fn new(
        video: ClipVideoFactory,
        backend: BackendId,
        config: VideoEncoderConfig,
        audio: Option<ClipAudio>,
    ) -> Self {
        Self {
            video,
            backend,
            config,
            rate: None,
            audio,
        }
    }

    /// Switch the video encoder to `rate` once it is open, as the running
    /// one was: its settings, and with them its codec configuration, stay
    /// those it was opened with.
    #[must_use]
    pub fn at_rate(mut self, rate: Option<RateControlMode>) -> Self {
        self.rate = rate;
        self
    }

    /// The video settings a clip is encoded with.
    #[must_use]
    pub const fn video_config(&self) -> &VideoEncoderConfig {
        &self.config
    }

    /// The audio settings, `None` for a stream without sound.
    #[must_use]
    pub fn audio_config(&self) -> Option<&AudioEncoderConfig> {
        self.audio.as_ref().map(|audio| &audio.config)
    }

    /// Open the encoders. Blocks while they open.
    ///
    /// # Errors
    ///
    /// [`SlateError::Unavailable`] when the video parts cannot be made or
    /// do not fit together, [`SlateError::Encoder`] when an encoder does
    /// not open.
    pub fn open(&self) -> Result<ClipStudio, SlateError> {
        let (video, converter) = self.open_video()?;
        let audio = self.open_audio()?;
        ClipStudio::new(video, converter, audio)
    }

    /// Open the video encoder and the converter that feeds it.
    fn open_video(&self) -> Result<(BoxedEncoder, Box<dyn FrameConverter>), SlateError> {
        let parts = (self.video)().map_err(SlateError::Unavailable)?;
        futures::executor::block_on(async {
            let mut video = parts
                .encoding
                .open_video_encoder(&self.backend, self.config.clone())
                .await?;
            if let Some(rate) = self.rate {
                if let Err(error) = video.switch_rate(rate, true) {
                    debug!(%error, "a clip keeps the rate its encoder opened with");
                }
            }
            Ok((video, parts.converter))
        })
    }

    /// Open one more encoder of the stream's audio; `None` for a stream
    /// without sound.
    ///
    /// # Errors
    ///
    /// [`SlateError::Encoder`] when it does not open.
    pub fn open_audio(&self) -> Result<Option<Box<dyn AudioEncoder + Send>>, SlateError> {
        let Some(audio) = &self.audio else {
            return Ok(None);
        };
        let opened = audio
            .encoding
            .open_audio_encoder(&audio.backend, audio.config);
        Ok(Some(futures::executor::block_on(opened)?))
    }
}

/// An open session of a stream's encoders, for one clip.
#[derive(Debug)]
pub struct ClipStudio {
    video: Box<dyn VideoEncoder + Send>,
    converter: Box<dyn FrameConverter>,
    audio: Option<Box<dyn AudioEncoder + Send>>,
}

/// What a clip shows and plays.
pub trait ClipMedia {
    /// The picture of frame `index`, in CPU memory, at any size: it is
    /// scaled to fit the canvas. `None` ends the clip.
    ///
    /// # Errors
    ///
    /// Why the media could not be read, in words.
    fn picture(&mut self, index: u32) -> Result<Option<VideoFrame>, String>;

    /// Fill `out`, interleaved samples of `channels` channels at `rate`,
    /// with the clip's sound from sample `from` of each channel. Given
    /// zeroed: what is left alone is silent.
    ///
    /// # Errors
    ///
    /// Why the media could not be read, in words.
    fn sound(&mut self, from: u64, rate: u32, channels: u8, out: &mut [f32]) -> Result<(), String> {
        let _ = (from, rate, channels, out);
        Ok(())
    }
}

impl ClipStudio {
    /// `video` fed through `converter`, and `audio`.
    ///
    /// # Errors
    ///
    /// [`SlateError::Unavailable`] when the converter's pictures are not
    /// what the encoder takes.
    pub fn new(
        video: Box<dyn VideoEncoder + Send>,
        converter: Box<dyn FrameConverter>,
        audio: Option<Box<dyn AudioEncoder + Send>>,
    ) -> Result<Self, SlateError> {
        let config = video.config();
        let wanted = CanvasFormat {
            width: config.width,
            height: config.height,
            pixel_format: config.input_pixel_format,
            color_space: config.color_space,
        };
        if converter.canvas() != wanted || converter.output_storage() != video.input_storage() {
            return Err(SlateError::Unavailable(
                "the encoder does not take the pictures drawn for a clip".to_owned(),
            ));
        }
        if config.frame_rate.num == 0 || config.frame_rate.den == 0 {
            return Err(SlateError::FrameRate);
        }
        Ok(Self {
            video,
            converter,
            audio,
        })
    }

    /// The video encoder, the converter that feeds it and the audio
    /// encoder.
    pub(crate) fn into_parts(
        self,
    ) -> (
        BoxedEncoder,
        Box<dyn FrameConverter>,
        Option<Box<dyn AudioEncoder + Send>>,
    ) {
        (self.video, self.converter, self.audio)
    }

    /// The video settings.
    #[must_use]
    pub fn video_config(&self) -> &VideoEncoderConfig {
        self.video.config()
    }

    /// Encode the pictures of `media`, at most `frames` of them.
    fn encode_video(
        &mut self,
        media: &mut dyn ClipMedia,
        frames: u32,
    ) -> Result<SlateVideo, SlateError> {
        let config = self.video.config().clone();
        let mut packets = Vec::new();
        let mut fed = 0;
        while fed < frames {
            let Some(picture) = media.picture(fed).map_err(SlateError::Media)? else {
                break;
            };
            let picture = picture.with_pts(config.frame_rate.pts(i64::from(fed)));
            let drawn = self
                .converter
                .convert(&picture)
                .map_err(|error| SlateError::Unavailable(error.to_string()))?;
            feed_video(self.video.as_mut(), &drawn, &mut packets)?;
            fed += 1;
        }
        if fed == 0 {
            return Err(SlateError::Media("it shows nothing".to_owned()));
        }
        self.video.flush(&mut packets)?;
        check_clip(&config, fed, &packets)?;
        Ok(SlateVideo {
            codec_config: self.video.codec_config(),
            config,
            packets,
        })
    }

    /// Encode the sound of `media` under `frames` AAC frames.
    fn encode_sound(
        &mut self,
        media: &mut dyn ClipMedia,
        frames: u32,
    ) -> Result<Option<SilentAudio>, SlateError> {
        let Some(encoder) = self.audio.as_deref_mut() else {
            return Ok(None);
        };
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
        let mut samples = vec![0.0_f32; AAC_FRAME as usize * usize::from(config.channels)];
        let mut packets: Vec<EncodedPacket> = Vec::new();
        for index in 0..frames.saturating_add(SILENT_TAIL) {
            samples.fill(0.0);
            if index < frames {
                media
                    .sound(
                        u64::from(index) * u64::from(AAC_FRAME),
                        config.sample_rate,
                        config.channels,
                        &mut samples,
                    )
                    .map_err(SlateError::Media)?;
            }
            let data: Vec<u8> = samples
                .iter()
                .flat_map(|sample| sample.to_le_bytes())
                .collect();
            encoder.feed(&AudioFrame {
                format: SampleFormat::F32Interleaved,
                layout,
                sample_rate: config.sample_rate,
                samples_per_channel: AAC_FRAME,
                data: Arc::from(data),
                pts: Timestamp::new(i64::from(index) * i64::from(AAC_FRAME), config.sample_rate),
            })?;
            encoder.drain(&mut packets)?;
        }
        encoder.flush(&mut packets)?;
        // The encoder stamps its priming before 0: a decoder that is
        // already playing needs none of it.
        packets.retain(|packet| packet.pts.ticks >= 0);
        packets.truncate(frames as usize);
        for packet in &mut packets {
            packet.is_keyframe = true;
        }
        Ok(Some(SilentAudio {
            config,
            codec_config: encoder.codec_config(),
            packets,
        }))
    }
}

/// Encode `media` through `studio`, at most `frames` pictures of it, with
/// its sound under them. A stream without sound gets the pictures alone.
///
/// # Errors
///
/// [`SlateError::Media`] when the media cannot be read or shows nothing,
/// an encoder's error, and a clip that is not one packet per picture from a
/// keyframe on in decoding order.
pub fn encode_clip(
    mut studio: ClipStudio,
    media: &mut dyn ClipMedia,
    frames: u32,
) -> Result<EmergencySlate, SlateError> {
    let video = studio.encode_video(media, frames)?;
    let needed = match studio.audio.as_deref() {
        Some(audio) => silent_frames_for(&video.config, count(&video), audio.config()),
        None => 0,
    };
    match studio.encode_sound(media, needed)? {
        Some(audio) => EmergencySlate::new(video, audio),
        None => Ok(EmergencySlate::without_sound(video)),
    }
}

fn count(video: &SlateVideo) -> u32 {
    u32::try_from(video.packets.len()).unwrap_or(u32::MAX)
}

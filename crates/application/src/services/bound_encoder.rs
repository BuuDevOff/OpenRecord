//! A software encoder bound to the graphics device its pictures are
//! composed on (ADR-0321): it ends with that device, as a hardware encoder
//! does with its own (ADR-0060 section 4).
//!
//! An encoder on the CPU never notices that the device is lost: the canvas
//! composes nothing any more, and the canvas loop repeats its last picture
//! until the user stops, a frozen recording or stream that looks alive.
//! [`BoundEncoding`] refuses the next frame, a repeated one included, with
//! [`EncoderError::DeviceLost`]: the pipeline ends, its outputs say so, and
//! the next start makes a new device.

use std::fmt;
use std::sync::Arc;

use async_trait::async_trait;
use bytes::Bytes;
use openrecord_media_core::{FrameStorage, VideoFrame};

use crate::errors::ApplicationError;
use crate::ports::encoding::{
    AudioEncoder, AudioEncoderConfig, BackendDescriptor, BackendId, EncodedPacket, EncoderError,
    EncodingPort, RateControlMode, VideoEncoder, VideoEncoderConfig,
};

/// Whether the device the pictures are composed on is lost; asked once a
/// frame.
pub type DeviceLost = Arc<dyn Fn() -> bool + Send + Sync>;

/// `inner`, whose video encoders end once the device is lost.
pub struct BoundEncoding<E> {
    inner: E,
    lost: DeviceLost,
}

impl<E> BoundEncoding<E> {
    /// `inner`, ending its video encoders once `lost` says so.
    pub fn new(inner: E, lost: DeviceLost) -> Self {
        Self { inner, lost }
    }
}

impl<E: fmt::Debug> fmt::Debug for BoundEncoding<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BoundEncoding")
            .field("inner", &self.inner)
            .finish_non_exhaustive()
    }
}

#[async_trait]
impl<E: EncodingPort> EncodingPort for BoundEncoding<E> {
    async fn describe_backends(&self) -> Result<Vec<BackendDescriptor>, ApplicationError> {
        self.inner.describe_backends().await
    }

    async fn open_video_encoder(
        &self,
        backend: &BackendId,
        config: VideoEncoderConfig,
    ) -> Result<Box<dyn VideoEncoder + Send>, EncoderError> {
        let inner = self.inner.open_video_encoder(backend, config).await?;
        Ok(Box::new(BoundEncoder {
            inner,
            lost: Arc::clone(&self.lost),
        }))
    }

    async fn open_audio_encoder(
        &self,
        backend: &BackendId,
        config: AudioEncoderConfig,
    ) -> Result<Box<dyn AudioEncoder + Send>, EncoderError> {
        self.inner.open_audio_encoder(backend, config).await
    }
}

/// A video encoder that takes no frame once the device is lost.
struct BoundEncoder {
    inner: Box<dyn VideoEncoder + Send>,
    lost: DeviceLost,
}

impl fmt::Debug for BoundEncoder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BoundEncoder")
            .field("inner", &self.inner)
            .finish_non_exhaustive()
    }
}

impl VideoEncoder for BoundEncoder {
    fn feed(&mut self, frame: &VideoFrame) -> Result<(), EncoderError> {
        if (self.lost)() {
            return Err(EncoderError::DeviceLost);
        }
        self.inner.feed(frame)
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        self.inner.drain(out)
    }

    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        self.inner.flush(out)
    }

    fn request_keyframe(&mut self) {
        self.inner.request_keyframe();
    }

    fn config(&self) -> &VideoEncoderConfig {
        self.inner.config()
    }

    fn switch_rate(&mut self, mode: RateControlMode, keyframe: bool) -> Result<(), EncoderError> {
        self.inner.switch_rate(mode, keyframe)
    }

    fn codec_config(&self) -> Option<Bytes> {
        self.inner.codec_config()
    }

    fn input_storage(&self) -> FrameStorage {
        self.inner.input_storage()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    use futures::executor::block_on;
    use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, Timestamp};

    use super::*;
    use crate::cancellation::cancellation_pair;
    use crate::ports::capture::{CaptureSourceId, CapturedVideoFrame};
    use crate::ports::encoding::{
        GopConfig, LatencyMode, PacketFraming, QualityPreset, VideoCodec,
    };
    use crate::services::encode_loop::{spawn_encode_loop, EncodeLoopExit};

    /// Gives one packet per frame.
    #[derive(Debug)]
    struct Echo {
        config: VideoEncoderConfig,
        pending: Vec<EncodedPacket>,
    }

    impl VideoEncoder for Echo {
        fn feed(&mut self, frame: &VideoFrame) -> Result<(), EncoderError> {
            self.pending.push(EncodedPacket {
                video_codec: Some(self.config.codec),
                framing: PacketFraming::Raw,
                data: Bytes::from_static(b"frame"),
                pts: frame.pts(),
                dts: frame.pts(),
                is_keyframe: true,
            });
            Ok(())
        }

        fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
            out.append(&mut self.pending);
            Ok(())
        }

        fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
            self.drain(out)
        }

        fn request_keyframe(&mut self) {}

        fn config(&self) -> &VideoEncoderConfig {
            &self.config
        }

        fn codec_config(&self) -> Option<Bytes> {
            Some(Bytes::from_static(b"av1C"))
        }
    }

    #[derive(Debug)]
    struct Software;

    #[async_trait]
    impl EncodingPort for Software {
        async fn describe_backends(&self) -> Result<Vec<BackendDescriptor>, ApplicationError> {
            Ok(Vec::new())
        }

        async fn open_video_encoder(
            &self,
            _backend: &BackendId,
            config: VideoEncoderConfig,
        ) -> Result<Box<dyn VideoEncoder + Send>, EncoderError> {
            Ok(Box::new(Echo {
                config,
                pending: Vec::new(),
            }))
        }

        async fn open_audio_encoder(
            &self,
            _backend: &BackendId,
            _config: AudioEncoderConfig,
        ) -> Result<Box<dyn AudioEncoder + Send>, EncoderError> {
            Err(EncoderError::UnsupportedConfig("video only".into()))
        }
    }

    fn config() -> VideoEncoderConfig {
        VideoEncoderConfig {
            codec: VideoCodec::Av1,
            input_pixel_format: PixelFormat::Bgra8,
            width: 1,
            height: 1,
            frame_rate: FrameRate::FPS_30,
            color_space: ColorSpace::SRGB,
            rate_control: RateControlMode::ConstantQuality { quality: 30 },
            gop: GopConfig::streaming_default(30),
            preset: QualityPreset::Balanced,
            latency: LatencyMode::Balanced,
        }
    }

    /// The same picture again, as the canvas loop repeats it.
    fn repeated(slot: i64) -> CapturedVideoFrame {
        let pts = Timestamp::new(slot, 30);
        CapturedVideoFrame {
            frame: VideoFrame::Cpu {
                format: PixelFormat::Bgra8,
                width: 1,
                height: 1,
                stride: 4,
                data: Arc::from(vec![7_u8; 4]),
                color_space: ColorSpace::SRGB,
                pts,
            },
            source: CaptureSourceId::new("canvas"),
            capture_pts: pts,
            dropped_since_last: 0,
        }
    }

    #[test]
    fn a_software_encoder_ends_with_the_device_its_pictures_come_from() {
        let gone = Arc::new(AtomicBool::new(false));
        let asked = Arc::clone(&gone);
        let encoding = BoundEncoding::new(
            Software,
            Arc::new(move || asked.load(Ordering::SeqCst)) as DeviceLost,
        );
        let encoder = block_on(encoding.open_video_encoder(&BackendId::new("software"), config()))
            .expect("it opens");
        assert_eq!(encoder.config().codec, VideoCodec::Av1);
        assert_eq!(encoder.codec_config().as_deref(), Some(b"av1C".as_slice()));

        let (frames, input) = crossbeam_channel::bounded(8);
        let (output, packets) = crossbeam_channel::bounded(8);
        let (_canceller, cancel) = cancellation_pair();
        let encoding = spawn_encode_loop("bound-encoder-test", encoder, input, output, cancel)
            .expect("a thread");
        let wait = Duration::from_secs(20);
        for slot in 0..3 {
            frames.send(repeated(slot)).unwrap();
            packets.recv_timeout(wait).expect("a packet of each frame");
        }
        gone.store(true, Ordering::SeqCst);
        // The canvas composes nothing more; its last picture is repeated.
        frames.send(repeated(3)).unwrap();
        let report = encoding.join().unwrap();
        assert!(
            matches!(
                report.exit,
                EncodeLoopExit::Failed(EncoderError::DeviceLost)
            ),
            "{:?}",
            report.exit
        );
        assert!(packets.try_recv().is_err(), "a frozen picture was encoded");
    }
}

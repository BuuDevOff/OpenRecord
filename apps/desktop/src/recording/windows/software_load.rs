//! What encoding on the processor of this computer asks for (ADR-0349),
//! for the words of Settings > Video and of an encoder that does not keep
//! up: known once the program has chosen its path, never probed for it.

use openrecord_application::ports::encoding::QualityPreset;
use openrecord_application::services::program_output::ProgramRate;
use openrecord_application::services::software_encoding::{SoftwareEncoder, SoftwareEncoding};

use super::super::plan::VideoPath;
use super::output_settings::saved;
use super::WindowsProgram;

impl VideoPath {
    /// How this path encodes on the processor with `preset`; `None` on a
    /// graphics card.
    fn software_encoding(self, preset: QualityPreset) -> Option<SoftwareEncoding> {
        let encoder = match self {
            Self::NvencH264 | Self::MediaFoundationH264 { hardware: true } => return None,
            Self::MediaFoundationH264 { hardware: false } => SoftwareEncoder::MicrosoftH264,
            Self::SoftwareAv1 => SoftwareEncoder::Rav1e,
        };
        let (width, height) = self.size();
        Some(SoftwareEncoding {
            encoder,
            most_pixels: self
                .encodes_small()
                .then(|| u64::from(width) * u64::from(height)),
            shares_encoder: self.switches_rate(),
            faster_preset: preset != QualityPreset::UltraFast,
        })
    }
}

impl WindowsProgram {
    /// How Record and Go Live encode on the processor, with the preset of
    /// Settings > Output, if the program chose such an encoder.
    pub(super) fn software_encoding_now(&self) -> Option<SoftwareEncoding> {
        let path = self.prepared.get()?.path;
        let preset = saved(self.canvases.as_deref()).map_or_else(
            || path.encoder(ProgramRate::Recording).1.preset,
            |settings| settings.preset,
        );
        path.software_encoding(preset)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use futures::executor::block_on;
    use openrecord_application::in_memory::InMemoryPreferencesStore;
    use openrecord_application::ports::encoding::EncodingPort;
    use openrecord_application::ports::recorder::{Recorder, RecorderStatus};
    use openrecord_application::services::encoder_settings::output_plan::OutputEncoderSource;
    use openrecord_application::services::program_output::ProgramOutputs;
    use openrecord_application::services::recorder::RecorderService;
    use openrecord_application::services::software_encoding::KeepUpAdvice;
    use openrecord_encoding::Rav1eBackend;
    use openrecord_media_core::{PixelFormat, SystemMediaClock, VideoFrame};
    use openrecord_muxing::Muxer;

    use super::super::output_settings::{path_controls, settle};
    use super::super::{EncoderChoice, ProgramEncoder, WgcVideo};
    use super::*;
    use crate::recording::launch::AvLauncher;
    use crate::recording::{folder_service, program_record::ProgramRecorder};

    #[test]
    fn only_the_encoders_of_the_processor_ask_for_its_memory() {
        let of =
            |path: VideoPath| path.software_encoding(path.encoder(ProgramRate::Recording).1.preset);
        assert_eq!(of(VideoPath::NvencH264), None);
        assert_eq!(of(VideoPath::MediaFoundationH264 { hardware: true }), None);

        let microsoft = of(VideoPath::MediaFoundationH264 { hardware: false }).unwrap();
        assert_eq!(microsoft.encoder, SoftwareEncoder::MicrosoftH264);
        // Each canvas at its own size, once for Record and Go Live.
        assert_eq!(
            (microsoft.most_pixels, microsoft.shares_encoder),
            (None, true)
        );
        assert_eq!(microsoft.advice(), KeepUpAdvice::FasterPreset);

        let rav1e = of(VideoPath::SoftwareAv1).unwrap();
        assert_eq!(rav1e.encoder, SoftwareEncoder::Rav1e);
        assert_eq!(
            (rav1e.most_pixels, rav1e.shares_encoder),
            (Some(640 * 360), false)
        );
        assert_eq!(rav1e.advice(), KeepUpAdvice::LessWork);
    }

    #[test]
    fn the_app_names_it_once_the_program_chose_its_encoder() {
        let program = Arc::new(WindowsProgram::new(
            EncoderChoice::Software,
            None,
            Arc::new(SystemMediaClock::new()),
        ));
        let source = ProgramEncoder::new(Arc::clone(&program));
        assert_eq!(source.software_encoding(), None, "nothing probed for it");
        // Production, which the app opens on, asks for Record's status as
        // soon as it is shown; nothing is started.
        let outputs = Arc::new(ProgramOutputs::new(
            Arc::clone(&program) as _,
            Arc::new(Muxer::default()),
        ));
        let own = AvLauncher::new(
            WgcVideo::new(EncoderChoice::Software),
            None,
            Arc::new(SystemMediaClock::new()),
        );
        let recorder = RecorderService::new(
            Arc::new(ProgramRecorder::new(program, outputs, Arc::new(own))),
            folder_service(Arc::new(InMemoryPreferencesStore::default()), None, None),
        );
        assert!(matches!(recorder.status(), RecorderStatus::Ready { .. }));
        let encoding = source.software_encoding().expect("rav1e was chosen");
        assert_eq!(encoding.encoder, SoftwareEncoder::Rav1e);
    }

    /// Go Live on rav1e, as the app opens it with nothing saved, of a black
    /// scene: rav1e's rate control failed on it after 7 seconds. Small, so
    /// that nine seconds are encoded in moments: how far it drifts depends
    /// on the time, not on the size.
    #[test]
    fn a_stream_of_a_black_scene_goes_on_with_the_software_encoder() {
        const SIDE: u32 = 32;
        let path = VideoPath::SoftwareAv1;
        let rate = ProgramRate::Stream { max_kbps: None };
        let (backend, config) = path.encoder(rate);
        let controls = path_controls(path, None);
        let mut config = settle(config, controls.as_ref(), None, rate).expect("it takes its own");
        (config.width, config.height) = (SIDE, SIDE);
        assert_eq!(config.input_pixel_format, PixelFormat::I420);
        let (frame_rate, color_space) = (config.frame_rate, config.color_space);
        let mut encoder =
            block_on(Rav1eBackend.open_video_encoder(&backend, config)).expect("a session");

        let mut data = vec![16_u8; (SIDE * SIDE) as usize];
        data.resize((SIDE * SIDE * 3 / 2) as usize, 128);
        let data: Arc<[u8]> = Arc::from(data);
        let mut packets = Vec::new();
        for index in 0..270 {
            let frame = VideoFrame::Cpu {
                format: PixelFormat::I420,
                width: SIDE,
                height: SIDE,
                stride: SIDE,
                data: Arc::clone(&data),
                color_space,
                pts: frame_rate.pts(index),
            };
            encoder.feed(&frame).expect("fed");
            encoder.drain(&mut packets).expect("drained");
        }
        encoder.flush(&mut packets).expect("flushed");
        assert_eq!(packets.len(), 270);
    }
}

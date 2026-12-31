//! What a recording of a source says when its encoder does not open.

use openrecord_application::ports::encoding::EncoderError;
use openrecord_domain::canvas::{FrameRate, Size};
use openrecord_domain::ids::{SceneId, SourceId};
use openrecord_domain::scene::LayerOutput;
use openrecord_media_core::{MediaClock, SystemMediaClock};

use super::super::software_scene_tests::{program_with_sound, small_canvases, white_corner};
use super::*;

#[test]
fn a_card_that_opens_no_more_encoder_is_said_with_what_to_do() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let program = program_with_sound(white_corner(), &clock, &small_canvases(), None);
    let video = SourceVideo {
        size: Size::new(256, 144),
        frame_rate: FrameRate { num: 5, den: 1 },
        codec: StreamCodec::Av1,
        encoder: EncoderPlace::Processor,
        rate: SourceRate::Quality,
    };
    let target = SourceTarget::Source(SourceId::from_raw(1));
    let beside = program.picturing(target, video, false).unwrap();
    let refused = || NotReady::Encoder(EncoderError::DeviceLost);
    let mut prepared = prepared_for(&program.prepared(), &video).unwrap();
    for (path, said) in [
        (VideoPath::NvencH264, CARD_REFUSED),
        (VideoPath::SystemH264 { hardware: true }, CARD_REFUSED),
        (VideoPath::SystemH264 { hardware: false }, PROCESSOR_REFUSED),
        (VideoPath::SoftwareAv1, PROCESSOR_REFUSED),
    ] {
        prepared.path = path;
        assert_eq!(beside.refusal_words(&prepared, refused()), said);
        // The program keeps the words it had.
        assert_ne!(program.refusal_words(&prepared, refused()), said);
        let row = format!("Could not start recording: {said}");
        let french = openrecord_ui::service_sentence(&row, "fr").expect("said in French");
        assert!(!french.contains(said), "{french}");
    }
}

#[test]
fn it_shows_the_layers_of_the_recording_not_those_of_the_stream() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let program = program_with_sound(white_corner(), &clock, &small_canvases(), None);
    let video = SourceVideo {
        size: Size::new(256, 144),
        frame_rate: FrameRate { num: 5, den: 1 },
        codec: StreamCodec::Av1,
        encoder: EncoderPlace::Processor,
        rate: SourceRate::Quality,
    };
    assert_eq!(program.layers_of, LayerOutput::Stream);
    for target in [
        SourceTarget::Scene(SceneId::from_raw(1)),
        SourceTarget::Source(SourceId::from_raw(1)),
    ] {
        let beside = program.picturing(target, video, false).unwrap();
        assert_eq!(beside.layers_of, LayerOutput::Recording, "{target:?}");
    }
}

//! A graphics card's encoder that does not open gives way to Microsoft's
//! through the app's own launchers, and says so (ADR-0330). The card is
//! WARP, which has no encoder: no hardware encoder is opened.

use std::cell::Cell;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::encoding::{
    BackendDescriptor, BackendId, BackendKind, EncoderError, VideoCodec,
};
use openrecord_application::ports::recorder::{RecordingContainer, RecordingLauncher};
use openrecord_application::services::delay_protection::clip::{encode_clip, ClipMedia};
use openrecord_application::services::encoder_settings::encoder_choice::{
    EncoderChoice, EncoderInUse, PassedOver,
};
use openrecord_application::services::encoder_settings::output::EncoderControls;
use openrecord_application::services::encoder_settings::output_plan::OutputEncoderSource;
use openrecord_application::services::program_output::{ProgramLauncher, ProgramOutputs};
use openrecord_application::services::streaming::{StreamingConfig, StreamingService};
use openrecord_encoding::media_foundation::controls;
use openrecord_encoding::{Rav1eBackend, MF_HARDWARE_BACKEND_ID, MF_SOFTWARE_BACKEND_ID};
use openrecord_gpu::d3d11::{AdapterInfo, AdapterPreference};
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};
use openrecord_nvenc::NVENC_BACKEND_ID;

use super::super::plan::VideoPath;
use super::super::program_live::{target, Sink};
use super::super::program_record::encoder_place::ProgramEncode;
use super::super::program_record::{ProgramRecorder, ProgramSide};
use super::super::stamp::stamped_muxer;
use super::encoder_fallback::{launched, once_more, NotReady};
use super::media_foundation::first_card;
use super::media_foundation_tests::{
    check_file, program, wait_for, Never, Scratch, HARDWARE, SOFTWARE,
};
use super::prepared::SceneDevice;
use super::{Prepared, ProgramEncoder, WindowsProgram};

const NOTE: &str = "The AMD graphics card's encoder did not open: \
                    Microsoft's software encoder is used instead.";

/// What a backend named `id` of `kind` offers in `codecs`.
fn described(id: &str, kind: BackendKind, codecs: &[VideoCodec]) -> BackendDescriptor {
    let mut descriptor = Rav1eBackend::controls().descriptor;
    descriptor.id = BackendId::new(id);
    descriptor.kind = kind;
    descriptor.supported_video_codecs = codecs.to_vec();
    descriptor
}

fn amd_encoder() -> EncoderControls {
    controls(described(
        MF_HARDWARE_BACKEND_ID,
        BackendKind::HardwareAmd,
        &[VideoCodec::H264],
    ))
}

/// The app's program on a computer whose AMD card lists an encoder that
/// does not open, `tried` when an earlier start had it pass its trial.
fn on_a_failing_card(test: &str, tried: bool) -> Option<Arc<WindowsProgram>> {
    let program = program(test)?;
    let device = program.prepared.get()?.device.clone();
    program.prepared.keep(Prepared {
        path: HARDWARE,
        device,
        display: super::DisplayBackend::Duplication,
        encoder: Some(amd_encoder()),
        passed: vec![PassedOver::NoNvidia],
        scene_device: SceneDevice::on(AdapterPreference::Warp),
    });
    if tried {
        program
            .prepared
            .for_start(|| panic!("prepared already"), |_| None);
    }
    Some(program)
}

/// Record, then Go Live alone, on a card whose encoder fails its trial or
/// fails later: each start works on the next encoder, the file decodes,
/// Record says which encoder did not open and Settings > Output why.
#[test]
fn record_and_go_live_go_on_when_the_cards_encoder_does_not_open() {
    let test = "record_and_go_live_go_on_when_the_cards_encoder_does_not_open";
    for tried in [false, true] {
        let Some(program) = on_a_failing_card(test, tried) else {
            return;
        };
        let source = ProgramEncoder::new(Arc::clone(&program));
        let before = source.encoder_choice().expect("already chosen");
        assert_eq!(
            before.encoder,
            EncoderInUse::HardwareH264(BackendKind::HardwareAmd)
        );
        assert_eq!(program.fallback_note(), None);

        let outputs = Arc::new(ProgramOutputs::new(
            Arc::clone(&program) as Arc<dyn ProgramLauncher>,
            Arc::new(stamped_muxer()),
        ));
        let recorder = ProgramRecorder::new(
            Arc::clone(&program),
            Arc::clone(&outputs),
            Arc::new(Never) as _,
        );
        let scratch = Scratch::new(if tried { "later" } else { "trial" });
        let path = scratch.0.join("clip.mp4");
        let run = recorder
            .launch_in(&path, RecordingContainer::FragmentedMp4)
            .expect("the recording starts on the next encoder");
        // Until the scene is drawn, Record says that it is black.
        wait_for("Record to name the encoder that did not open", || {
            run.note().as_deref() == Some(NOTE)
        });
        let drawn = run.recorded();
        wait_for("half a second of the scene recorded", || {
            run.recorded() >= drawn + Duration::from_millis(500)
        });
        let file = run.stop().expect("the recording stops");
        assert!(file.complete, "{file:?}");
        check_file(&path, file.frames);

        assert_eq!(
            source.encoder_choice(),
            Some(EncoderChoice {
                encoder: EncoderInUse::MicrosoftH264,
                passed: vec![
                    PassedOver::NoNvidia,
                    PassedOver::HardwareNotOpened(BackendKind::HardwareAmd),
                ],
            })
        );
        assert_eq!(
            source
                .output_encoder()
                .unwrap()
                .controls
                .descriptor
                .id
                .as_str(),
            MF_SOFTWARE_BACKEND_ID,
            "Settings sets the encoder in use"
        );

        // The next start goes straight to it.
        let kept = program.prepared.get().unwrap();
        assert_eq!(kept.path, SOFTWARE);
        let sink = Arc::new(Sink::default());
        let received = Arc::clone(&sink.received);
        let streaming = StreamingService::new(sink, StreamingConfig::DEFAULT);
        outputs
            .start_stream(Some(1_500), |layout| {
                assert_eq!(layout.video.codec, VideoCodec::H264);
                streaming.start(vec![target()], layout)
            })
            .expect("the stream starts");
        wait_for("a stream", || received.video.load(Ordering::Relaxed) >= 10);
        outputs.stop_stream().expect("the stream stops");
        assert!(Arc::ptr_eq(&kept, &program.prepared.get().unwrap()));
    }
}

/// What a start plans on is read once the encoder was tried: neither the
/// codecs a stream may ask for nor the place of a recording come from one
/// that then gives way.
#[test]
fn a_start_plans_on_the_encoder_that_opens() {
    let test = "a_start_plans_on_the_encoder_that_opens";
    let listed = |program: &WindowsProgram| {
        let kept = program.prepared.get().unwrap();
        program.prepared.keep(Prepared {
            path: HARDWARE,
            device: kept.device.clone(),
            display: kept.display,
            encoder: Some(controls(described(
                MF_HARDWARE_BACKEND_ID,
                BackendKind::HardwareAmd,
                &[VideoCodec::H264, VideoCodec::Hevc],
            ))),
            passed: Vec::new(),
            scene_device: SceneDevice::on(AdapterPreference::Warp),
        });
    };
    let Some(streams) = on_a_failing_card(test, false) else {
        return;
    };
    listed(&streams);
    assert_eq!(
        streams.stream_codecs(),
        [VideoCodec::H264, VideoCodec::Av1],
        "no HEVC on Microsoft's encoder"
    );
    let records = on_a_failing_card(test, false).expect("the same computer");
    listed(&records);
    assert_eq!(
        records.encode(),
        ProgramEncode::of_path(SOFTWARE),
        "Record is placed on it"
    );
}

/// The clips and the emergency slate of a stream are encoded by the
/// encoder its pipeline opened, whose headers they carry (ADR-0301), even
/// once a canvas beside it made every later start use another.
#[test]
fn a_streams_clips_come_from_the_encoder_it_opened() {
    let test = "a_streams_clips_come_from_the_encoder_it_opened";
    // An earlier start tried the card's encoder: this start replaces it.
    let Some(program) = on_a_failing_card(test, true) else {
        return;
    };
    let outputs = ProgramOutputs::new(
        Arc::clone(&program) as Arc<dyn ProgramLauncher>,
        Arc::new(stamped_muxer()),
    );
    let streaming = StreamingService::new(Arc::new(Sink::default()), StreamingConfig::DEFAULT);
    outputs
        .start_stream(Some(1_500), |layout| {
            streaming.start(vec![target()], layout)
        })
        .expect("the stream starts");
    let clip = outputs
        .clip_encoders()
        .expect("a second encoder")
        .open()
        .and_then(|studio| encode_clip(studio, &mut Grey, 10))
        .expect("the clip is encoded");
    assert_eq!(clip.video().packets().len(), 10);

    program.prepared.keep(Prepared {
        path: VideoPath::SoftwareAv1,
        device: None,
        display: super::DisplayBackend::Duplication,
        encoder: None,
        passed: Vec::new(),
        scene_device: SceneDevice::on(AdapterPreference::Warp),
    });
    let slate = program.slate().expect("a slate");
    assert_eq!(slate.video().config().codec, VideoCodec::H264);
    assert!(slate.video().codec_config().is_some());
    assert_eq!(slate.video().codec_config(), clip.video().codec_config());
    outputs.stop_stream().expect("the stream stops");
}

/// Grey pictures for a clip.
struct Grey;

impl ClipMedia for Grey {
    fn picture(&mut self, _index: u32) -> Result<Option<VideoFrame>, String> {
        Ok(Some(VideoFrame::Cpu {
            format: PixelFormat::Bgra8,
            width: 32,
            height: 18,
            stride: 128,
            data: Arc::from(vec![120_u8; 128 * 18]),
            color_space: ColorSpace::SRGB,
            pts: Timestamp::new(0, 30),
        }))
    }
}

#[test]
fn the_next_encoder_is_tried_once() {
    let fails = || NotReady::Encoder(EncoderError::DeviceLost);
    let tries = Cell::new(0);
    let failed: Result<(), _> = once_more(
        &1,
        |first| Some(first + 1),
        |_| {
            tries.set(tries.get() + 1);
            Err(fails())
        },
    );
    assert!(matches!(failed, Err(NotReady::Encoder(_))));
    assert_eq!(tries.get(), 2, "the first and the next, no more");

    let started = once_more(
        &1,
        |first| Some(first + 1),
        |encoder| {
            if *encoder == 1 {
                Err(fails())
            } else {
                Ok(*encoder)
            }
        },
    );
    assert!(matches!(started, Ok(2)));
    // Nothing comes after it, or something else than the encoder failed.
    let last: Result<(), _> = once_more(&1, |_| None, |_| Err(fails()));
    assert!(matches!(last, Err(NotReady::Encoder(_))));
    let other: Result<(), _> = once_more(
        &1,
        |_| panic!("the encoder is not at fault"),
        |_| Err(NotReady::Said("No display.".into())),
    );
    assert!(matches!(other, Err(NotReady::Said(_))));
}

fn adapter(luid: i64, software: bool) -> AdapterInfo {
    AdapterInfo {
        description: "Card".into(),
        vendor_id: 0x1002,
        device_id: 1,
        luid,
        dedicated_video_memory: 0,
        software,
    }
}

/// The program is composed on the card that has the encoder, which may
/// not be the one the display is on.
#[test]
fn the_card_with_an_encoder_is_the_one_composed_on() {
    let cards = [adapter(1, false), adapter(2, false), adapter(3, true)];
    let listed = |with: &'static [i64]| {
        move |adapter: &AdapterInfo| with.contains(&adapter.luid).then(amd_encoder)
    };
    let mut passed = Vec::new();
    let (card, _) = first_card(&cards, listed(&[2, 3]), |a| Some(a.luid), &mut passed).unwrap();
    assert_eq!((card, passed.len()), (2, 0));

    let only_second = |a: &AdapterInfo| (a.luid == 2).then_some(a.luid);
    let (card, _) = first_card(&cards, listed(&[1, 2]), only_second, &mut passed).unwrap();
    assert_eq!(card, 2);
    assert_eq!(
        passed,
        [PassedOver::HardwareNoDevice(BackendKind::HardwareAmd)]
    );

    // A software adapter is no card.
    let mut passed = vec![PassedOver::NoNvidia];
    assert!(first_card(&cards, listed(&[3]), |a| Some(a.luid), &mut passed).is_none());
    assert_eq!(
        passed,
        [PassedOver::NoNvidia, PassedOver::NoHardwareEncoder]
    );
}

/// Settings > Destinations checks a stream profile against what Go Live
/// opens, not against every codec an encoder could write.
#[test]
fn only_what_the_launchers_open_is_listed() {
    let found = launched(vec![
        described(
            NVENC_BACKEND_ID,
            BackendKind::HardwareNvidia,
            &[VideoCodec::H264, VideoCodec::Hevc, VideoCodec::Av1],
        ),
        described(
            MF_HARDWARE_BACKEND_ID,
            BackendKind::HardwareAmd,
            &[
                VideoCodec::H264,
                VideoCodec::Hevc,
                VideoCodec::Av1,
                VideoCodec::Vp9,
            ],
        ),
        described("hevc.only", BackendKind::HardwareIntel, &[VideoCodec::Hevc]),
        described(
            MF_SOFTWARE_BACKEND_ID,
            BackendKind::Software,
            &[VideoCodec::H264, VideoCodec::Hevc, VideoCodec::Vp8],
        ),
        Rav1eBackend::controls().descriptor,
    ]);
    let listed: Vec<_> = found
        .into_iter()
        .map(|encoder| encoder.supported_video_codecs)
        .collect();
    assert_eq!(
        listed,
        [
            vec![VideoCodec::H264, VideoCodec::Hevc, VideoCodec::Av1],
            // The AV1 of another vendor's encoder is never opened.
            vec![VideoCodec::H264, VideoCodec::Hevc],
            vec![VideoCodec::H264],
            vec![VideoCodec::Av1],
        ]
    );
}

//! The graphics card and the threads chosen in Settings > Advanced, as
//! Record and Go Live follow them (ADR-0345): the cards are fakes, and
//! what is prepared for each is composed by WARP and encoded by
//! Microsoft's software encoder or rav1e. No hardware GPU is opened.

use std::num::NonZeroU8;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::executor::block_on;
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::encoding::{EncodedPacket, EncodingPort, VideoCodec};
use openrecord_application::ports::graphics_cards::{CardChoice, GraphicsCardId};
use openrecord_application::ports::preferences::{PreferencesStore, ProcessingPreferences};
use openrecord_application::ports::recorder::{RecordingContainer, RecordingLauncher};
use openrecord_application::services::encoder_settings::encoder_choice::{
    PassedOver, CARD_MISSING,
};
use openrecord_application::services::encoder_settings::output_plan::OutputEncoderSource;
use openrecord_application::services::multi_canvas::StreamEncode;
use openrecord_application::services::program_output::{
    ProgramLauncher, ProgramOutputs, ProgramRate,
};
use openrecord_domain::canvas::CanvasSet;
use openrecord_encoding::ThreadedRav1e;
use openrecord_media_core::{PixelFormat, VideoFrame};
use openrecord_ui::UiServices;

use super::super::plan::VideoPath;
use super::super::program_record::ProgramRecorder;
use super::super::stamp::stamped_muxer;
use super::super::{offer_graphics_cards, Program};
use super::prepared::KeptDevice;
use super::processing::{may_encode, nvenc_adapter, said_of_the_card, scene_adapter, Probe};
use super::system_encoder_tests::{program, wait_for, Never, Scratch, SOFTWARE};
use super::{
    prepare, stream_launchers, DisplayBackend, DisplayVideo, EncoderChoice, Prepared,
    ProgramEncoder, SystemProgram,
};
use crate::recording::graphics::{AdapterInfo, AdapterPreference, Device, NVIDIA_VENDOR_ID};

const FIRST: GraphicsCardId = GraphicsCardId {
    vendor_id: 0x8086,
    device_id: 1,
    copy: 0,
};
/// No computer has this card.
const GONE: GraphicsCardId = GraphicsCardId {
    vendor_id: 0xFFFF_FFFE,
    device_id: 0xFFFF_FFFE,
    copy: 0,
};

fn adapter(vendor_id: u32, luid: i64) -> AdapterInfo {
    AdapterInfo {
        description: String::new(),
        vendor_id,
        device_id: 1,
        luid,
        dedicated_video_memory: 0,
        software: false,
    }
}

#[test]
fn a_chosen_card_is_the_only_one_that_encodes_and_composes() {
    let nvidia = CardChoice::Card(adapter(NVIDIA_VENDOR_ID, 7));
    let other = CardChoice::Card(adapter(0x1002, 8));
    assert_eq!(nvenc_adapter(&nvidia), Ok(AdapterPreference::Adapter(7)));
    assert_eq!(nvenc_adapter(&other), Err(PassedOver::ChosenCardNotNvidia));
    assert_eq!(scene_adapter(&other), AdapterPreference::Adapter(8));
    assert!(may_encode(&other, &adapter(0x1002, 8)));
    assert!(!may_encode(&other, &adapter(0x1002, 9)), "its twin");
    for free in [CardChoice::Automatic, CardChoice::Missing] {
        let any = AdapterPreference::Vendor(NVIDIA_VENDOR_ID);
        assert_eq!(nvenc_adapter(&free), Ok(any));
        assert_eq!(scene_adapter(&free), AdapterPreference::Default);
        assert!(may_encode(&free, &adapter(0x1002, 9)));
    }

    // The Output page says which card has no encoder.
    let mut passed = [
        PassedOver::ChosenCardNotNvidia,
        PassedOver::NoHardwareEncoder,
    ];
    said_of_the_card(&CardChoice::Automatic, &mut passed);
    assert_eq!(passed[1], PassedOver::NoHardwareEncoder);
    said_of_the_card(&other, &mut passed);
    assert_eq!(passed[1], PassedOver::ChosenCardNoEncoder);
}

/// The real preparation, told to use rav1e alone, which makes no device.
#[test]
fn a_card_that_is_not_there_is_said_by_what_is_prepared() {
    let missing = prepare(EncoderChoice::Software, &CardChoice::Missing);
    assert_eq!(missing.passed, [PassedOver::ChosenCardMissing]);
    assert_eq!(
        missing.choice().fallback_note().as_deref(),
        Some(CARD_MISSING)
    );
    let automatic = prepare(EncoderChoice::Software, &CardChoice::Automatic);
    assert_eq!(automatic.passed, []);
}

/// The cards asked for, one per preparation.
type Asked = Arc<Mutex<Vec<Option<GraphicsCardId>>>>;

/// The app's program on Microsoft's encoder, whose preparation asks fake
/// cards: [`FIRST`] is there, [`GONE`] is not. `None` where Windows has no
/// software H.264 encoder.
fn on_fake_cards(test: &str) -> Option<(Arc<SystemProgram>, Asked)> {
    let program = Arc::try_unwrap(program(test)?).expect("not shared yet");
    let encoder = program.prepared.get()?.encoder.clone();
    let asked = Asked::default();
    let seen = Arc::clone(&asked);
    let probe = Probe(Arc::new(move |_, card| {
        seen.lock().unwrap().push(card);
        let missing = (card == Some(GONE)).then_some(PassedOver::ChosenCardMissing);
        Prepared {
            path: SOFTWARE,
            device: Some(
                Device::create(AdapterPreference::Warp)
                    .expect("WARP")
                    .into(),
            ),
            display: DisplayBackend::IN_TESTS,
            encoder: encoder.clone(),
            passed: missing.into_iter().collect(),
            scene_device: KeptDevice::on(AdapterPreference::Warp),
        }
    }));
    Some((Arc::new(SystemProgram { probe, ..program }), asked))
}

/// What the app gives its interface about `program` and its cards.
fn offered(program: &Arc<SystemProgram>, outputs: &Arc<ProgramOutputs>) -> UiServices {
    let mut services = UiServices::in_memory();
    assert!(services.graphics_cards.is_none());
    services.preferences = program.preferences().expect("a store");
    let program = Program {
        outputs: Arc::clone(outputs),
        system: Arc::clone(program),
        volume: None,
    };
    offer_graphics_cards(&mut services, &program);
    services
}

/// As the page does.
fn choose(services: &UiServices, card: Option<GraphicsCardId>) {
    let store = &services.preferences;
    let chosen = ProcessingPreferences {
        graphics_card: card,
        ..store.processing().unwrap()
    };
    store.save_processing(chosen).unwrap();
    let cards = services.graphics_cards.as_ref().expect("cards offered");
    cards.choice_saved();
}

/// The composition of the app, from the preference the page saves to the
/// file Record writes: a choice made while a recording runs leaves it and
/// what joins it alone, the next start follows it, and a card that is gone
/// records on the automatic one with a note.
#[test]
fn a_card_chosen_serves_the_next_start_and_one_that_is_gone_is_said() {
    let test = "a_card_chosen_serves_the_next_start_and_one_that_is_gone_is_said";
    let Some((program, asked)) = on_fake_cards(test) else {
        return;
    };
    let outputs = Arc::new(ProgramOutputs::new(
        Arc::clone(&program) as Arc<dyn ProgramLauncher>,
        Arc::new(stamped_muxer()),
    ));
    let recorder = ProgramRecorder::new(
        Arc::clone(&program),
        Arc::clone(&outputs),
        Arc::new(Never) as _,
    );
    let services = offered(&program, &outputs);
    let scratch = Scratch::new("cards");
    let record = |name: &str| {
        recorder
            .launch_in(&scratch.0.join(name), RecordingContainer::FragmentedMp4)
            .expect("the recording starts")
    };

    let first = record("automatic.mp4");
    let kept = program.prepared.get().unwrap();
    choose(&services, Some(FIRST));
    assert!(asked.lock().unwrap().is_empty(), "a recording runs");
    let joins = program.for_start();
    assert!(Arc::ptr_eq(&joins, &kept), "what joins it runs on its card");
    wait_for("a recorded picture", || {
        first.recorded() > Duration::from_millis(200)
    });
    assert_eq!(program.fallback_note(), None);
    assert!(first.stop().expect("it stops").complete);

    // Nothing runs: the next start is prepared on the card, once.
    let second = record("chosen.mp4");
    assert_eq!(*asked.lock().unwrap(), [Some(FIRST)]);
    wait_for("a recorded picture", || {
        second.recorded() > Duration::from_millis(200)
    });
    assert!(second.stop().expect("it stops").complete);

    // The card is taken out of the computer.
    choose(&services, Some(GONE));
    assert_eq!(*asked.lock().unwrap(), [Some(FIRST), Some(GONE)]);
    let third = record("gone.mp4");
    wait_for("Record to say that the card is not there", || {
        third.note().as_deref() == Some(CARD_MISSING)
    });
    assert!(third.stop().expect("it stops").complete);
    assert_eq!(asked.lock().unwrap().len(), 2, "not prepared again");
    let still = services.preferences.processing().unwrap().graphics_card;
    assert_eq!(still, Some(GONE), "the choice waits for the card");

    choose(&services, None);
    assert_eq!(program.fallback_note(), None);
}

/// The Output page names the encoder of the next start: a card chosen
/// while an output ran is prepared once that output stopped and the page
/// asks, not at the next Record.
#[test]
fn a_card_chosen_during_a_recording_is_prepared_for_the_page_once_it_stopped() {
    let Some((program, asked)) = on_fake_cards("card_for_the_page") else {
        return;
    };
    let page = ProgramEncoder::new(Arc::clone(&program));
    let running = program.prepared.in_use();
    let store = program.preferences().expect("a store");
    store.save_processing(on_card(FIRST)).unwrap();
    assert!(page.output_encoder().is_some(), "the one that runs");
    assert!(asked.lock().unwrap().is_empty());

    drop(running);
    wait_for("the page to know the encoder of the card", || {
        page.output_encoder().is_some()
    });
    assert_eq!(*asked.lock().unwrap(), [Some(FIRST)]);
    assert!(page.output_encoder().is_some());
    assert_eq!(asked.lock().unwrap().len(), 1, "prepared once");
}

fn on_card(card: GraphicsCardId) -> ProcessingPreferences {
    ProcessingPreferences {
        graphics_card: Some(card),
        ..ProcessingPreferences::default()
    }
}

/// An AV1 stream has an encoder of its own, and composes on the device of
/// the program it joins, whatever card was chosen since; the program does
/// not leave the card of that stream either.
#[test]
fn a_stream_with_its_own_encoder_joins_on_the_card_that_runs() {
    let Some((program, asked)) = on_fake_cards("av1_joins") else {
        return;
    };
    let kept = program.prepared.get().unwrap();
    let running = program.prepared.in_use();
    let store = program.preferences().expect("a store");
    store.save_processing(on_card(FIRST)).unwrap();

    let canvases = CanvasSet::standard();
    let encode = StreamEncode {
        codec: Some(VideoCodec::Av1),
        ..StreamEncode::default()
    };
    let make = stream_launchers(Arc::clone(&program));
    let stream = make(&canvases.canvases()[0], &encode).expect("a stream");
    let joined = stream.for_start();
    assert_eq!(joined.path, VideoPath::SoftwareAv1);
    let device = |prepared: &Prepared| prepared.composer().expect("a device").id();
    assert_eq!(device(&joined), device(&kept));
    assert!(
        asked.lock().unwrap().is_empty(),
        "nothing is prepared again"
    );

    // The program stops, the stream goes on.
    let streams = stream.prepared.in_use();
    drop(running);
    assert!(Arc::ptr_eq(&program.for_start(), &kept));
    drop(streams);
    program.for_start();
    assert_eq!(*asked.lock().unwrap(), [Some(FIRST)]);
}

/// With rav1e, Record runs on a pipeline of its own beside the program: it
/// holds the program's card too.
#[test]
fn a_recording_on_its_own_pipeline_keeps_the_card_of_the_program() {
    let clock = Arc::new(openrecord_media_core::SystemMediaClock::new());
    let store = Arc::new(InMemoryPreferencesStore::default());
    let mut program = SystemProgram::new(EncoderChoice::Software, None, clock)
        .with_scene(super::software_scene_tests::white_corner())
        .with_canvases(Arc::clone(&store) as Arc<dyn PreferencesStore>);
    program.probe = Probe(Arc::new(|_, _| on_rav1e()));
    program.prepared.keep(on_rav1e());
    let program = Arc::new(program);
    let recorder =
        DisplayVideo::new(EncoderChoice::Software).recording_scene_of(Arc::clone(&program));
    let parts = recorder.scene_parts(1).expect("a scene").expect("parts");
    let kept = program.prepared.get().unwrap();
    store.save_processing(on_card(FIRST)).unwrap();
    assert!(Arc::ptr_eq(&program.for_start(), &kept), "a recording runs");
    drop(parts);
    assert!(!Arc::ptr_eq(&program.for_start(), &kept));
}

/// rav1e, its scenes composed by WARP.
fn on_rav1e() -> Prepared {
    Prepared {
        path: VideoPath::SoftwareAv1,
        device: None,
        display: DisplayBackend::IN_TESTS,
        encoder: None,
        passed: Vec::new(),
        scene_device: KeptDevice::on(AdapterPreference::Warp),
    }
}

/// What `port` encodes a few pictures to.
fn encoded(port: &dyn EncodingPort) -> Vec<EncodedPacket> {
    let (id, mut config) = VideoPath::SoftwareAv1.encoder(ProgramRate::Recording);
    (config.width, config.height) = (320, 180);
    config.input_pixel_format = PixelFormat::Nv12;
    let mut encoder = block_on(port.open_video_encoder(&id, config.clone())).expect("it opens");
    let mut packets = Vec::new();
    for index in 0..2 {
        let mut data: Vec<u8> = (0..320_usize * 180)
            .map(|at| u8::try_from(16 + (at * 7 + at / 320 * 13) % 200).unwrap())
            .collect();
        data.resize(320 * 270, 128);
        let frame = VideoFrame::Cpu {
            format: PixelFormat::Nv12,
            width: 320,
            height: 180,
            stride: 320,
            data: Arc::from(data),
            color_space: config.color_space,
            pts: config.frame_rate.pts(index),
        };
        encoder.feed(&frame).expect("a picture is taken");
    }
    encoder.flush(&mut packets).expect("flushed");
    packets
}

/// The threads saved reach the encoder of the scene the program composes:
/// two cut this picture in two tiles, which its bytes show.
#[test]
fn the_threads_chosen_reach_the_encoder_of_the_next_start() {
    let clock = Arc::new(openrecord_media_core::SystemMediaClock::new());
    let store = Arc::new(InMemoryPreferencesStore::default());
    let program = SystemProgram::new(EncoderChoice::Software, None, clock)
        .with_scene(super::software_scene_tests::white_corner())
        .with_canvases(Arc::clone(&store) as Arc<dyn PreferencesStore>);
    program.prepared.keep(on_rav1e());
    let start = || {
        let prepared = program.for_start();
        let (parts, ..) = program.compose(&prepared).expect("the scene is composed");
        encoded(parts.encoding.as_ref())
    };
    let on = |threads| {
        encoded(&ThreadedRav1e {
            threads: NonZeroU8::new(threads),
        })
    };
    let bytes = |packets: &[EncodedPacket]| -> Vec<Vec<u8>> {
        packets.iter().map(|packet| packet.data.to_vec()).collect()
    };
    let automatic = bytes(&start());
    assert_eq!(automatic, bytes(&on(0)));

    store
        .save_processing(ProcessingPreferences {
            graphics_card: None,
            software_threads: NonZeroU8::new(2),
        })
        .unwrap();
    let computer = std::thread::available_parallelism().map_or(1, usize::from);
    if computer < 2 {
        println!("SKIPPED the second half: one processor");
        return;
    }
    let chosen = bytes(&start());
    assert_eq!(chosen, bytes(&on(2)));
    assert_ne!(chosen, automatic);
}

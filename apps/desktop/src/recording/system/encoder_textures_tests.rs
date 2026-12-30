//! A Media Foundation encoder reading the program's textures (ADR-0330),
//! on WARP and with Microsoft's software encoder: the MFT locks each
//! texture where a graphics card's reads it. The hardware encoders have
//! the ignored test at the end, for a computer that has one.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::executor::block_on;
use openrecord_application::ports::compositor::{CanvasFormat, FrameConverter};
use openrecord_application::ports::encoding::{
    BackendId, BackendKind, EncodedPacket, EncoderError, EncodingPort, RateControlMode, VideoCodec,
    VideoEncoder, VideoEncoderConfig,
};
use openrecord_application::ports::graphics_cards::CardChoice;
use openrecord_application::ports::muxing::{Container, MuxingPort, TrackConfig, VideoTrackConfig};
use openrecord_application::ports::recorder::{RecordingContainer, RecordingLauncher};
use openrecord_application::services::encoder_settings::encoder_choice::EncoderInUse;
use openrecord_application::services::program_output::{
    ProgramLauncher, ProgramOutputs, ProgramRate,
};
use openrecord_application::services::streaming::{StreamingConfig, StreamingService};
use openrecord_compositor::D3d11Compositor;
use openrecord_encoding::media_foundation::{VENDOR_AMD, VENDOR_INTEL};
use openrecord_encoding::{MediaFoundationBackend, MF_SOFTWARE_BACKEND_ID};
use openrecord_media_core::{ColorSpace, FrameStorage, PixelFormat, Timestamp, VideoFrame};
use openrecord_muxing::Muxer;

use super::super::plan::VideoPath;
use super::super::program_live::{target, Sink};
use super::super::program_record::ProgramRecorder;
use super::super::stamp::stamped_muxer;
use super::encoder_textures::reading;
use super::readback::ReadBack;
use super::system_encoder_tests::{check_file, program, wait_for, Never, Scratch, SOFTWARE};
use crate::recording::graphics::{enumerate_adapters, AdapterPreference, Device, BACKEND};

const WIDTH: u32 = 640;
const HEIGHT: u32 = 360;

fn warp() -> Arc<Device> {
    Device::create(AdapterPreference::Warp).expect("WARP ships with Windows")
}

fn canvas() -> CanvasFormat {
    CanvasFormat {
        width: WIDTH,
        height: HEIGHT,
        pixel_format: PixelFormat::Nv12,
        color_space: ColorSpace::BT709_SDR,
    }
}

/// The settings a recording has on Microsoft's encoder, at the test's size.
fn config() -> (BackendId, VideoEncoderConfig) {
    let (backend, mut config) = SOFTWARE.encoder(ProgramRate::Recording);
    (config.width, config.height) = (WIDTH, HEIGHT);
    (backend, config)
}

/// Picture `index`: blocks that move, so that no two frames are alike.
fn picture(index: u32) -> VideoFrame {
    let mut data = Vec::with_capacity((WIDTH * HEIGHT * 4) as usize);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let block = ((x + index * 7) / 32 * 53 + (y + index * 3) / 24 * 97) % 256;
            let shade = u8::try_from(block).unwrap_or(0);
            data.extend_from_slice(&[shade, 255 - shade, shade / 2, 255]);
        }
    }
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width: WIDTH,
        height: HEIGHT,
        stride: WIDTH * 4,
        data: Arc::from(data.into_boxed_slice()),
        color_space: ColorSpace::BT709_SDR,
        pts: Timestamp::new(i64::from(index), 30),
    }
}

/// Whether Microsoft's H.264 encoder is there; prints `SKIPPED` otherwise.
fn microsoft_is_here(test: &str) -> bool {
    let here = block_on(MediaFoundationBackend::new().describe_backends())
        .expect("described")
        .iter()
        .any(|found| {
            found.id.as_str() == MF_SOFTWARE_BACKEND_ID
                && found.supports_video_codec(VideoCodec::H264)
        });
    if !here {
        println!("SKIPPED {test}: no Microsoft software H.264 encoder");
    }
    here
}

fn encode(encoder: &mut Box<dyn VideoEncoder + Send>, frame: &VideoFrame) {
    // A texture is refused with `EncoderBusy` only by an asynchronous MFT.
    encoder.feed(frame).expect("the frame is encoded");
}

/// The frames a graphics card would read give, byte for byte, what the
/// same frames copied to the CPU give, and every texture goes back to its
/// pool once the encoder let go of it.
#[test]
fn textures_are_encoded_as_their_copies_and_given_back() {
    if !microsoft_is_here("textures_are_encoded_as_their_copies_and_given_back") {
        return;
    }
    let device = warp();
    let (id, config) = config();
    let backend = reading(MediaFoundationBackend::new(), &device);
    let mut textures =
        block_on(backend.open_video_encoder(&id, config.clone())).expect("reading textures");
    let mut copies = block_on(MediaFoundationBackend::new().open_video_encoder(&id, config))
        .expect("reading CPU frames");
    assert_eq!(
        textures.input_storage(),
        FrameStorage::Gpu { backend: BACKEND }
    );
    assert_eq!(copies.input_storage(), FrameStorage::Cpu);
    let mut on_device = D3d11Compositor::new(Arc::clone(&device), canvas()).unwrap();
    let mut read_back = ReadBack::new(&device, canvas()).unwrap();
    let (mut from_textures, mut from_copies) = (Vec::new(), Vec::new());
    // More frames than the pool holds at once: a texture kept too long
    // would run it dry.
    for index in 0..60 {
        let picture = picture(index);
        encode(&mut textures, &on_device.convert(&picture).unwrap());
        encode(&mut copies, &read_back.convert(&picture).unwrap());
        textures.drain(&mut from_textures).unwrap();
        copies.drain(&mut from_copies).unwrap();
    }
    textures.flush(&mut from_textures).unwrap();
    copies.flush(&mut from_copies).unwrap();
    assert_eq!(from_textures.len(), 60);
    let bytes = |packets: &[EncodedPacket]| -> Vec<_> {
        packets
            .iter()
            .map(|packet| (packet.pts, packet.is_keyframe, packet.data.clone()))
            .collect()
    };
    assert!(
        bytes(&from_textures) == bytes(&from_copies),
        "the same pictures give the same stream"
    );
    drop(textures);
    wait_for("the textures to come back", || {
        on_device.output_stats().in_use == 0
    });
}

/// The trial of the first start draws its own grey frames on the device
/// and switches the rate, as Go Live joining a recording does.
#[test]
fn a_session_reading_textures_passes_the_trial() {
    if !microsoft_is_here("a_session_reading_textures_passes_the_trial") {
        return;
    }
    let (id, config) = config();
    reading(MediaFoundationBackend::new(), &warp())
        .trial(
            &id,
            config,
            RateControlMode::ConstantBitrate {
                bitrate_kbps: 2_500,
                buffer_ms: 1_000,
            },
        )
        .expect("encodes grey textures at both rates");
}

#[test]
fn frames_of_another_device_or_on_the_cpu_are_refused() {
    if !microsoft_is_here("frames_of_another_device_or_on_the_cpu_are_refused") {
        return;
    }
    let (id, config) = config();
    let device = warp();
    let mut encoder =
        block_on(reading(MediaFoundationBackend::new(), &device).open_video_encoder(&id, config))
            .unwrap();
    let mut elsewhere = D3d11Compositor::new(warp(), canvas()).unwrap();
    let mut read_back = ReadBack::new(&device, canvas()).unwrap();
    for frame in [
        elsewhere.convert(&picture(0)).unwrap(),
        read_back.convert(&picture(0)).unwrap(),
    ] {
        let refused = encoder.feed(&frame);
        assert!(
            matches!(refused, Err(EncoderError::InvalidFrame(_))),
            "{refused:?}"
        );
    }
}

/// The whole path on a computer with an AMD or Intel graphics card and no
/// NVENC: its encoder is chosen, passes its trial on the composed
/// textures, records five seconds of a scene, and carries a stream that
/// joins and leaves. Nothing of the screen is captured and the stream
/// goes nowhere.
///
/// The app takes the default card first, so on a computer that has an
/// NVIDIA card too, `OPENRECORD_TEST_CARD=amd` (or `intel`) names the one
/// to try; the test then fails unless that maker's encoder held.
#[test]
#[ignore = "opens the graphics card's encoder; run by hand on an AMD or Intel computer: \
            cargo test -p openrecord-desktop -- --ignored --nocapture a_graphics_card_encodes_the_program"]
fn a_graphics_card_encodes_the_program() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter("info,openrecord=debug")
        .with_test_writer()
        .try_init();
    let Some(program) = program("a_graphics_card_encodes_the_program") else {
        return;
    };
    let mut passed = Vec::new();
    let asked = card_asked_for();
    let found = match asked {
        Some((vendors, _)) => super::system_encoder::h264_on_a_card(
            |card| vendors.iter().any(|&id| u32::from(id) == card.vendor_id),
            &mut passed,
        ),
        None => super::system_encoder::h264_device(&CardChoice::Automatic, &mut passed),
    };
    println!("found: {found:?}\npassed over: {passed:?}");
    let (path, device, controls) = found.expect("an H.264 encoder");
    program.prepared.keep(super::Prepared {
        path,
        device: Some(device.into()),
        display: super::DisplayBackend::Duplication,
        encoder: Some(controls),
        passed,
        scene_device: super::prepared::KeptDevice::on(AdapterPreference::Warp),
    });
    let outputs = Arc::new(ProgramOutputs::new(
        Arc::clone(&program) as Arc<dyn ProgramLauncher>,
        Arc::new(stamped_muxer()),
    ));
    let recorder = ProgramRecorder::new(
        Arc::clone(&program),
        Arc::clone(&outputs),
        Arc::new(Never) as _,
    );
    let scratch = Scratch::new("card");
    let file = scratch.0.join("card.mp4");
    let run = recorder
        .launch_in(&file, RecordingContainer::FragmentedMp4)
        .expect("the recording starts");
    wait_for("two seconds recorded", || {
        run.recorded() >= Duration::from_secs(2)
    });
    let sink = Arc::new(Sink::default());
    let received = Arc::clone(&sink.received);
    let streaming = StreamingService::new(sink, StreamingConfig::DEFAULT);
    outputs
        .start_stream(Some(6_000), |layout| {
            streaming.start(vec![target()], layout)
        })
        .expect("the stream joins the recording");
    wait_for("a second of stream", || {
        received.video.load(Ordering::Relaxed) >= 30
    });
    outputs.stop_stream().expect("the stream leaves");
    wait_for("five seconds recorded", || {
        run.recorded() >= Duration::from_secs(5)
    });
    let written = run.stop().expect("the recording stops");
    let choice = program.choice_now().expect("chosen");
    println!("{choice:?}\n{written:?}");
    check_file(&file, written.frames);
    assert!(
        matches!(choice.encoder, EncoderInUse::HardwareH264(_)),
        "the card's encoder did not hold: {choice:?}"
    );
    if let Some((_, maker)) = asked {
        assert_eq!(choice.encoder, EncoderInUse::HardwareH264(maker));
    }
}

/// The HEVC encoder of the same card, through the same backend: two
/// seconds of moving blocks composed on the card, encoded from their
/// textures, written to a file, and decoded by ffmpeg to the pictures that
/// were given. The app asks a card for HEVC for a stream of its own only
/// (ADR-0321), at a constant bitrate, which is lowered halfway. AMD's
/// writes other parameter sets for a recording's constant quality, so it
/// could not change between the two while it runs; nothing asks it to.
///
/// `OPENRECORD_TEST_CARD` is `amd` (or `intel`), as above; `amd` without it.
#[test]
#[ignore = "opens the graphics card's HEVC encoder, and needs ffmpeg; run by hand on an AMD or Intel \
            computer: cargo test -p openrecord-desktop -- --ignored --nocapture \
            a_graphics_card_encodes_hevc"]
fn a_graphics_card_encodes_hevc() {
    const FRAMES: u32 = 60;
    crate::recording::program_live::log();
    let (vendors, _) = card_asked_for().unwrap_or((&VENDOR_AMD, BackendKind::HardwareAmd));
    let card = enumerate_adapters()
        .expect("the graphics cards are listed")
        .into_iter()
        .find(|card| vendors.iter().any(|&id| u32::from(id) == card.vendor_id))
        .expect("a card of this maker");
    let device = Device::create(AdapterPreference::Video(card.luid)).expect("a device on the card");
    let (id, mut config) =
        VideoPath::SystemH264 { hardware: true }.encoder(ProgramRate::Stream { max_kbps: None });
    config.codec = VideoCodec::Hevc;
    (config.width, config.height) = (WIDTH, HEIGHT);
    let backend = super::system_encoder::backend(&device, true);
    let mut encoder =
        block_on(backend.open_video_encoder(&id, config.clone())).expect("the encoder opens");
    println!("{} encodes HEVC as {id}", card.description);
    let mut on_device = D3d11Compositor::new(Arc::clone(&device), canvas()).unwrap();
    let mut read_back = ReadBack::new(&device, canvas()).unwrap();
    let (mut packets, mut given) = (Vec::new(), Vec::new());
    for index in 0..FRAMES {
        if index == FRAMES / 2 {
            let lower = RateControlMode::ConstantBitrate {
                bitrate_kbps: 2_500,
                buffer_ms: 1_000,
            };
            encoder
                .switch_rate(lower, true)
                .expect("the bitrate of a stream is lowered while it runs");
        }
        let picture = picture(index);
        let texture = on_device.convert(&picture).unwrap();
        let asked = Instant::now();
        while let Err(error) = encoder.feed(&texture) {
            assert!(matches!(error, EncoderError::EncoderBusy), "{error}");
            assert!(asked.elapsed() < Duration::from_secs(10), "always busy");
            encoder.drain(&mut packets).unwrap();
            std::thread::sleep(Duration::from_millis(1));
        }
        encoder.drain(&mut packets).unwrap();
        let VideoFrame::Cpu {
            data,
            stride,
            width,
            ..
        } = read_back.convert(&picture).unwrap()
        else {
            panic!("read back to the CPU");
        };
        for row in data.chunks(stride as usize).take(HEIGHT as usize * 3 / 2) {
            given.extend_from_slice(&row[..width as usize]);
        }
    }
    encoder.flush(&mut packets).unwrap();
    assert_eq!(packets.len(), FRAMES as usize);
    assert!(packets[0].is_keyframe, "the first picture stands alone");

    let scratch = Scratch::new("card-hevc");
    let path = scratch.0.join("card.mp4");
    let track = VideoTrackConfig {
        codec: config.codec,
        width: WIDTH,
        height: HEIGHT,
        frame_rate: config.frame_rate,
        timescale: 90_000,
        codec_config: encoder.codec_config(),
        color_space: config.color_space,
    };
    let file = std::fs::File::create(&path).unwrap();
    let mut writer = Muxer::default()
        .open(
            Container::FMp4,
            vec![TrackConfig::Video(track)],
            Box::new(file),
        )
        .expect("a file of HEVC, with its configuration record");
    for packet in &packets {
        writer.write_packet(0, packet).unwrap();
    }
    writer.finish().unwrap();
    check_pictures(&path, &given, FRAMES as usize);
}

/// ffmpeg decodes the file at `path` to the pictures `given`, `frames` of
/// them in NV12 without padding.
fn check_pictures(path: &std::path::Path, given: &[u8], frames: usize) {
    let decoded = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-xerror", "-i"])
        .arg(path)
        .args(["-fps_mode", "passthrough", "-pix_fmt", "nv12"])
        .args(["-f", "rawvideo", "-"])
        .output()
        .expect("this test needs ffmpeg");
    let errors = String::from_utf8_lossy(&decoded.stderr);
    assert!(
        decoded.status.success() && errors.trim().is_empty(),
        "{errors}"
    );
    assert_eq!(decoded.stdout.len(), given.len(), "every picture decodes");
    let away = |shift: usize| {
        let compared = given.len() - shift;
        let sum: u64 = given[shift..]
            .iter()
            .zip(&decoded.stdout)
            .map(|(given, decoded)| u64::from(given.abs_diff(*decoded)))
            .sum();
        #[allow(clippy::cast_precision_loss)]
        let mean = sum as f64 / compared as f64;
        mean
    };
    // The next picture, as what a wrong order would look like.
    let (same, next) = (away(0), away(given.len() / frames));
    println!("mean difference of a sample: {same:.2}, with the next picture {next:.2}");
    assert!(same < 6.0 && same * 3.0 < next, "{same} and {next}");
}

/// The maker `OPENRECORD_TEST_CARD` names; `None` when it is not set.
fn card_asked_for() -> Option<(&'static [u16], BackendKind)> {
    match std::env::var("OPENRECORD_TEST_CARD").ok()?.as_str() {
        "amd" => Some((&VENDOR_AMD, BackendKind::HardwareAmd)),
        "intel" => Some((&[VENDOR_INTEL], BackendKind::HardwareIntel)),
        other => panic!("OPENRECORD_TEST_CARD is amd or intel, not {other}"),
    }
}

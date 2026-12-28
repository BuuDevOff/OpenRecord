//! The VA-API sessions over a libva without a card (ADR-0388): a small C
//! library built here against libva's real headers, which checks every
//! structure and the order of the calls.
//!
//! Needs a C compiler and libva-dev; prints `SKIPPED` without them.
#![cfg(target_os = "linux")]
#![allow(unsafe_code)]

use std::ffi::{c_char, c_int, c_uint, CStr, CString};
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;

use openrecord_application::ports::encoding::{
    BackendId, EncodedPacket, EncoderError, EncodingPort, GopConfig, LatencyMode, QualityPreset,
    RateControlMode, VideoCodec, VideoEncoder, VideoEncoderConfig,
};
use openrecord_encoding::vaapi::{
    LibraryNames, RATE_CBR, RATE_CQP, RATE_ICQ, RATE_VBR, VAAPI_BACKEND_ID,
};
use openrecord_encoding::VaapiBackend;
use openrecord_media_core::bitstream::{avc_decoder_configuration, split_annex_b};
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, Timestamp, VideoFrame};

/// The fake library of one test, with its own state.
struct Fake {
    folder: PathBuf,
    library: libloading::Library,
}

/// What the driver behind the fake library is.
#[derive(Clone, Copy)]
struct Driver {
    name: &'static str,
    packed: c_uint,
    rates: u32,
    levels: c_uint,
    derives: bool,
    encodes: bool,
    starts: bool,
    status: c_int,
    /// The picture that fails, counted from 1; none at 0.
    fails: c_int,
}

/// As Intel's driver: every header asked for, and the ICQ mode.
const INTEL: Driver = Driver {
    name: "Intel iHD driver for a test",
    packed: 0b111,
    rates: RATE_CBR | RATE_VBR | RATE_CQP | RATE_ICQ,
    levels: 7,
    derives: true,
    encodes: true,
    starts: true,
    status: 0,
    fails: 0,
};

/// As Mesa's: no header asked for, no quality mode, and surfaces it shows
/// although only their first plane can be written.
const MESA: Driver = Driver {
    name: "Mesa Gallium driver for a test",
    packed: 0,
    rates: RATE_CBR | RATE_VBR | RATE_CQP,
    levels: 1,
    status: 0x7FFF_FFFF,
    ..INTEL
};

type Set =
    unsafe extern "C" fn(*const c_char, c_uint, c_uint, c_uint, c_int, c_int, c_int, c_int, c_int);

impl Fake {
    /// Build the library for `test`, or say why not.
    fn build(test: &str, driver: Driver) -> Option<Self> {
        let folder =
            std::env::temp_dir().join(format!("openrecord-fake-va-{}-{test}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("libfakeva.so");
        let source = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fake_libva/fake_va.c");
        let compiled = Command::new("cc")
            .args(["-shared", "-fPIC", "-w", "-o"])
            .arg(&file)
            .arg(source)
            .output();
        match compiled {
            Ok(output) if output.status.success() => {}
            Ok(output) if !String::from_utf8_lossy(&output.stderr).contains("va/va.h: No such") => {
                panic!("cc: {}", String::from_utf8_lossy(&output.stderr));
            }
            _ => {
                println!("SKIPPED {test}: no C compiler, or no headers of libva (libva-dev)");
                let _ = std::fs::remove_dir_all(&folder);
                return None;
            }
        }
        // SAFETY: the library just built, without constructors.
        let library = unsafe { libloading::Library::new(&file) }.unwrap();
        let name = CString::new(driver.name).unwrap();
        // SAFETY: the prototype of `fake_set`, which copies the name.
        unsafe {
            library.get::<Set>(b"fake_set").unwrap()(
                name.as_ptr(),
                driver.packed,
                driver.rates,
                driver.levels,
                driver.derives.into(),
                driver.encodes.into(),
                driver.starts.into(),
                driver.status,
                driver.fails,
            );
        }
        Some(Self { folder, library })
    }

    fn backend(&self) -> VaapiBackend {
        let file = self.folder.join("libfakeva.so");
        VaapiBackend::new()
            .on_device("/dev/null")
            .with_libraries(LibraryNames {
                va: file.clone().into(),
                va_drm: file.into(),
            })
    }

    fn text(&self, function: &[u8]) -> String {
        // SAFETY: both functions take nothing and return a string that
        // lives as long as the library.
        unsafe {
            let function = self
                .library
                .get::<unsafe extern "C" fn() -> *const c_char>(function)
                .unwrap();
            CStr::from_ptr(function()).to_str().unwrap().to_owned()
        }
    }

    /// The pictures encoded, one line each.
    fn pictures(&self) -> Vec<String> {
        self.text(b"fake_log")
            .lines()
            .filter_map(|line| Some(line.strip_prefix("picture ")?.to_owned()))
            .collect()
    }

    /// Nothing was called wrongly, and nothing is left.
    fn finish(self) {
        assert_eq!(self.text(b"fake_errors"), "");
        // SAFETY: the prototype of `fake_live`.
        let live = unsafe {
            self.library
                .get::<unsafe extern "C" fn() -> c_uint>(b"fake_live")
                .unwrap()()
        };
        assert_eq!(live, 0, "objects left");
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

const CBR: RateControlMode = cbr(6_000);

const fn cbr(bitrate_kbps: u32) -> RateControlMode {
    RateControlMode::ConstantBitrate {
        bitrate_kbps,
        buffer_ms: 1_000,
    }
}

fn config(codec: VideoCodec, rate_control: RateControlMode) -> VideoEncoderConfig {
    VideoEncoderConfig {
        codec,
        input_pixel_format: PixelFormat::Nv12,
        width: 1920,
        height: 1080,
        frame_rate: FrameRate::FPS_60,
        color_space: ColorSpace::BT709_SDR,
        rate_control,
        gop: GopConfig {
            keyframe_interval_frames: 120,
            max_b_frames: 0,
            scene_cut_detection: false,
        },
        preset: QualityPreset::Balanced,
        latency: LatencyMode::LowLatency,
    }
}

/// A picture of one luma value, its place in the stream.
fn frame(index: u8) -> VideoFrame {
    VideoFrame::Cpu {
        format: PixelFormat::Nv12,
        width: 1920,
        height: 1080,
        stride: 1920,
        data: Arc::from(vec![index; 1920 * 1080 * 3 / 2]),
        color_space: ColorSpace::BT709_SDR,
        pts: Timestamp::new(i64::from(index), 60),
    }
}

fn feed(encoder: &mut dyn VideoEncoder, range: std::ops::Range<u8>) -> Vec<EncodedPacket> {
    let mut packets = Vec::new();
    for index in range {
        encoder.feed(&frame(index)).unwrap();
        encoder.drain(&mut packets).unwrap();
    }
    packets
}

/// The first byte of each NAL unit of `packet`.
fn units(packet: &EncodedPacket) -> Vec<u8> {
    let units = split_annex_b(&packet.data).unwrap();
    units.iter().map(|unit| unit[0]).collect()
}

#[test]
fn an_h264_driver_that_asks_for_headers_gets_them_in_order() {
    let Some(fake) = Fake::build("h264", INTEL) else {
        return;
    };
    let quality = RateControlMode::ConstantQuality { quality: 21 };
    let mut encoder = fake
        .backend()
        .open(config(VideoCodec::H264, quality))
        .unwrap();
    let mut packets = feed(&mut encoder, 1..3);
    encoder.request_keyframe();
    packets.extend(feed(&mut encoder, 3..5));
    encoder.flush(&mut packets).unwrap();
    assert!(encoder.feed(&frame(9)).is_err(), "flushed");
    let sequence = "seq(120x68,crop0,4,level42) rate(0,100%,q21,reset0) fps(60/1) level(4)";
    let intra = "packed(1) packed(2) packed(3) slice(2,n8160,qp+0)";
    let inter = "packed(3) slice(0,n8160,qp+0)";
    assert_eq!(
        fake.pictures(),
        [
            format!("luma=128 {sequence} pic(I,num0,poc0,qp26) {intra}"),
            format!("luma=1 {sequence} pic(I,num0,poc0,qp26) {intra}"),
            format!("luma=2 pic(P,num1,poc2,qp26) {inter}"),
            format!("luma=3 {sequence} pic(I,num0,poc0,qp26) {intra}"),
            format!("luma=4 pic(P,num1,poc2,qp26) {inter}"),
        ]
    );
    let keyframes: Vec<bool> = packets.iter().map(|packet| packet.is_keyframe).collect();
    assert_eq!(keyframes, [true, false, true, false]);
    let times: Vec<i64> = packets.iter().map(|packet| packet.pts.ticks).collect();
    assert_eq!(times, [1, 2, 3, 4]);
    assert_eq!(units(&packets[0]), [0x67, 0x68, 0x65]);
    assert_eq!(units(&packets[1]), [0x61]);
    drop(encoder);
    fake.finish();
}

#[test]
fn an_hevc_driver_that_predicts_from_both_lists_gets_both() {
    let Some(fake) = Fake::build("hevc", INTEL) else {
        return;
    };
    let qp = RateControlMode::ConstantQuantization { qp: 30 };
    let mut encoder = fake.backend().open(config(VideoCodec::Hevc, qp)).unwrap();
    let mut packets = feed(&mut encoder, 1..3);
    // A constant QP is in our slice headers: it changes on the way.
    let record = encoder.codec_config();
    encoder
        .switch_rate(RateControlMode::ConstantQuantization { qp: 20 }, false)
        .unwrap();
    packets.extend(feed(&mut encoder, 3..4));
    encoder.flush(&mut packets).unwrap();
    assert_eq!(encoder.codec_config(), record);
    let pictures = fake.pictures();
    assert_eq!(pictures.len(), 4);
    assert!(pictures[1].starts_with("luma=1 seq(1920x1088) level(4) pic(I,poc0,qp26)"));
    assert!(pictures[1].contains("packed(1) packed(2) packed(3) slice(2,"));
    assert!(pictures[1].ends_with("qp+4)"));
    assert!(pictures[2].starts_with("luma=2 pic(P,poc1,qp26) packed(3) slice(0,"));
    assert!(pictures[3].ends_with("qp-6)"));
    assert_eq!(units(&packets[0]), [0x40, 0x42, 0x44, 0x26]);
    assert_eq!(units(&packets[1]), [0x02]);
    drop(encoder);
    fake.finish();
}

#[test]
fn a_driver_that_writes_no_parameter_sets_gets_ours_in_the_packets() {
    let Some(fake) = Fake::build("mesa", MESA) else {
        return;
    };
    let mut encoder = fake.backend().open(config(VideoCodec::H264, CBR)).unwrap();
    let mut packets = feed(&mut encoder, 1..4);
    encoder.flush(&mut packets).unwrap();
    // The status bits of Mesa's coded buffers mean nothing.
    assert_eq!(packets.len(), 3);
    assert_eq!(units(&packets[0]), [0x67, 0x68, 0x65]);
    let sets = packets[0]
        .data
        .windows(5)
        .position(|w| w == [0, 0, 0, 1, 0x65]);
    assert_eq!(
        encoder.codec_config().unwrap(),
        avc_decoder_configuration(&packets[0].data[..sets.unwrap()]).unwrap()
    );
    let pictures = fake.pictures();
    assert_eq!(
        pictures[1],
        "luma=1 seq(120x68,crop0,4,level42) rate(6000000,100%,q0,reset0) hrd(6000000) fps(60/1) \
         pic(I,num0,poc0,qp26) slice(2,n8160,qp+0)"
    );
    // One image serves every picture, and no surface is written to.
    let log = fake.text(b"fake_log");
    assert_eq!(log.matches("image 1920x1088").count(), 1);
    assert_eq!(log.matches("derive").count(), 0);
    drop(encoder);
    fake.finish();
}

#[test]
fn a_new_bitrate_goes_to_the_running_encoder_and_a_new_mode_to_another() {
    let Some(fake) = Fake::build("switch", INTEL) else {
        return;
    };
    let mut encoder = fake.backend().open(config(VideoCodec::H264, CBR)).unwrap();
    let mut packets = feed(&mut encoder, 1..3);
    encoder.switch_rate(cbr(3_000), false).unwrap();
    packets.extend(feed(&mut encoder, 3..5));
    let refused = encoder.switch_rate(cbr(0), false);
    assert!(matches!(refused, Err(EncoderError::UnsupportedConfig(_))));
    encoder
        .switch_rate(RateControlMode::ConstantQuality { quality: 25 }, false)
        .unwrap();
    packets.extend(feed(&mut encoder, 5..7));
    encoder.flush(&mut packets).unwrap();
    let pictures = fake.pictures();
    assert!(
        pictures[3].starts_with("luma=3 rate(3000000,100%,q0,reset1) hrd(3000000) fps(60/1) pic(P")
    );
    assert!(pictures[4].starts_with("luma=4 pic(P,num3"));
    assert!(
        pictures[5].starts_with("luma=128 "),
        "the new encoder's own trial"
    );
    assert!(pictures[6].starts_with("luma=5 seq(") && pictures[6].contains("q25"));
    let keyframes: Vec<bool> = packets.iter().map(|packet| packet.is_keyframe).collect();
    assert_eq!(keyframes, [true, false, false, false, true, false]);
    let times: Vec<i64> = packets.iter().map(|packet| packet.pts.ticks).collect();
    assert_eq!(times, [1, 2, 3, 4, 5, 6], "none lost on the way");
    assert_eq!(fake.text(b"fake_log").matches("config ").count(), 2);
    drop(encoder);
    let trial = fake.backend().trial(
        &BackendId::new(VAAPI_BACKEND_ID),
        config(VideoCodec::Hevc, CBR),
        cbr(2_000),
    );
    assert!(trial.is_ok(), "{trial:?}");
    fake.finish();
}

#[test]
fn a_driver_that_does_not_show_its_surfaces_gets_an_image() {
    let driver = Driver {
        derives: false,
        ..INTEL
    };
    let Some(fake) = Fake::build("image", driver) else {
        return;
    };
    let mut encoder = fake.backend().open(config(VideoCodec::H264, CBR)).unwrap();
    let mut packets = feed(&mut encoder, 1..4);
    encoder.flush(&mut packets).unwrap();
    let pictures = fake.pictures();
    assert!(pictures[3].starts_with("luma=3 "), "{}", pictures[3]);
    let log = fake.text(b"fake_log");
    assert_eq!(log.matches("derive").count(), 1, "asked once");
    assert_eq!(log.matches("image 1920x1088").count(), 1);
    drop(encoder);
    fake.finish();
}

#[test]
fn a_failure_of_the_driver_is_reported_and_leaves_nothing() {
    for (name, driver) in [
        ("fails-open", Driver { fails: 1, ..INTEL }),
        (
            "bad-stream",
            Driver {
                status: 0x8000,
                ..INTEL
            },
        ),
    ] {
        let Some(fake) = Fake::build(name, driver) else {
            return;
        };
        let opened = fake.backend().open(config(VideoCodec::H264, CBR));
        assert!(matches!(opened, Err(EncoderError::BackendError { .. })));
        drop(opened);
        fake.finish();
    }
    let Some(fake) = Fake::build("fails-later", Driver { fails: 3, ..INTEL }) else {
        return;
    };
    let mut encoder = fake.backend().open(config(VideoCodec::H264, CBR)).unwrap();
    feed(&mut encoder, 1..2);
    let error = encoder.feed(&frame(2)).unwrap_err().to_string();
    assert!(
        error.contains("encode a picture: a test's error"),
        "{error}"
    );
    // Dropped with a picture in flight.
    drop(encoder);
    fake.finish();
}

#[test]
fn a_frame_of_another_shape_is_refused() {
    let Some(fake) = Fake::build("frames", INTEL) else {
        return;
    };
    let mut encoder = fake.backend().open(config(VideoCodec::H264, CBR)).unwrap();
    for (format, width, stride, len) in [
        (PixelFormat::I420, 1920, 1920, 1920 * 1620),
        (PixelFormat::Nv12, 1280, 1280, 1920 * 1620),
        (PixelFormat::Nv12, 1920, 1900, 1920 * 1620),
        (PixelFormat::Nv12, 1920, 1920, 1920 * 1620 - 1),
    ] {
        let frame = VideoFrame::Cpu {
            format,
            width,
            height: 1080,
            stride,
            data: Arc::from(vec![0; len]),
            color_space: ColorSpace::BT709_SDR,
            pts: Timestamp::new(0, 60),
        };
        assert!(matches!(
            encoder.feed(&frame),
            Err(EncoderError::InvalidFrame(_))
        ));
    }
    drop(encoder);
    fake.finish();
}

#[test]
fn the_reasons_name_what_is_missing() {
    let missing = VaapiBackend::new()
        .on_device("/dev/null")
        .with_libraries(LibraryNames {
            va: "libva-that-is-not-there.so.2".into(),
            va_drm: "libva-drm.so.2".into(),
        });
    let reasons = missing.inventory().reasons();
    assert!(
        reasons[0].contains("libva-that-is-not-there.so.2"),
        "{reasons:?}"
    );
    let offered = futures::executor::block_on(missing.describe_backends()).unwrap();
    assert!(offered.is_empty());
    let error = missing.open(config(VideoCodec::H264, CBR)).unwrap_err();
    assert!(error.to_string().contains("libva2"), "{error}");
    for (name, driver, says) in [
        (
            "decodes",
            Driver {
                encodes: false,
                ..INTEL
            },
            "neither H.264 nor HEVC",
        ),
        (
            "stopped",
            Driver {
                starts: false,
                ..INTEL
            },
            "no VA-API driver works",
        ),
    ] {
        let Some(fake) = Fake::build(name, driver) else {
            return;
        };
        let reasons = fake.backend().inventory().reasons();
        assert!(reasons[0].contains(says), "{reasons:?}");
        fake.finish();
    }
}

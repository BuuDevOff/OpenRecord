//! The H.264 path of a computer without NVENC: which Media Foundation
//! encoder the program takes, and a recording and a stream made on it
//! through the app's own launchers. The scene is composed on WARP and
//! encoded by Microsoft's software encoder; no hardware encoder is opened
//! and nothing is captured.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::in_memory::InMemoryPreferencesStore;
#[cfg(windows)]
use openrecord_application::ports::decoding::{DecodedVideo, VideoDecoding};
use openrecord_application::ports::encoding::{
    BackendDescriptor, EncodedPacket, EncoderError, PacketFraming, RateControlMode,
    RateControlModeKind, VideoCodec,
};
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::ports::recorder::{
    LaunchError, LaunchedRecording, RecordingContainer, RecordingLauncher,
};
use openrecord_application::services::encoder_settings::encoder_choice::PassedOver;
use openrecord_application::services::encoder_settings::output_plan::OutputEncoderSource;
use openrecord_application::services::program_output::{
    ProgramLauncher, ProgramOutputs, ProgramRate,
};
use openrecord_application::services::scene::SceneService;
use openrecord_application::services::streaming::{StreamingConfig, StreamingService};
use openrecord_capture::ImageFileLoader;
use openrecord_domain::canvas::{CanvasSet, Size};
use openrecord_domain::source::SourceKind;
use openrecord_encoding::media_foundation::controls;
#[cfg(windows)]
use openrecord_encoding::media_foundation::MediaFoundationDecoding;
#[cfg(windows)]
use openrecord_media_core::{ColorSpace, VideoFrame};
use openrecord_media_core::{FrameRate, MediaClock, SystemMediaClock};
use openrecord_tests::{fmp4, mkv};

use super::super::plan::VideoPath;
use super::super::program_live::{target, Sink};
use super::super::program_record::ProgramRecorder;
use super::super::stamp::stamped_muxer;
use super::prepared::{device_or_warp, KeptDevice};
use super::system_encoder::{candidates, first_working, microsofts};
use super::{DisplayBackend, EncoderChoice, Prepared, ProgramEncoder, SceneSource, SystemProgram};
use crate::recording::graphics::{
    listed, AdapterPreference, Device, SystemEncoder, HARDWARE_ENCODER_ID, SOFTWARE_ENCODER_ID,
};
use crate::sound::AppAudio;

pub(super) const HARDWARE: VideoPath = VideoPath::SystemH264 { hardware: true };
pub(super) const SOFTWARE: VideoPath = VideoPath::SystemH264 { hardware: false };

/// The backends of a computer whose GPU driver registers an H.264
/// encoder, described from their names: nothing is listed or opened.
fn offered() -> Vec<BackendDescriptor> {
    [HARDWARE_ENCODER_ID, SOFTWARE_ENCODER_ID]
        .map(|id| {
            let mut descriptor = openrecord_encoding::Rav1eBackend::controls().descriptor;
            descriptor.id = openrecord_application::ports::encoding::BackendId::new(id);
            descriptor.supported_video_codecs = vec![VideoCodec::H264];
            descriptor
        })
        .to_vec()
}

#[test]
fn the_gpus_encoder_is_taken_once_it_passed_its_trial() {
    let (path, controls) = first_working(candidates(&offered()), |id, config, then| {
        assert_eq!(id.as_str(), HARDWARE_ENCODER_ID);
        assert_eq!((config.width, config.height), HARDWARE.size());
        assert_eq!(config.rate_control.kind(), RateControlModeKind::Cq);
        assert_eq!(then.kind(), RateControlModeKind::Cbr, "a stream joins");
        Ok(())
    })
    .expect("an encoder");
    assert_eq!(path, HARDWARE);
    assert_eq!(controls.descriptor.id.as_str(), HARDWARE_ENCODER_ID);
}

/// A computer with no graphics card records in H.264 too, as the
/// capability report says: the scenes are composed by WARP.
#[test]
fn without_a_graphics_card_microsofts_encoder_runs_on_warp() {
    // No adapter has this vendor: making its device fails.
    let missing = AdapterPreference::Vendor(0);
    assert!(Device::create(missing).is_err());
    let warp = Device::create(AdapterPreference::Warp).expect("WARP ships with Windows");
    let device = device_or_warp(missing).expect("WARP's device");
    assert_eq!(device.adapter().description, warp.adapter().description);

    let mut passed = Vec::new();
    match microsofts(missing, &mut passed) {
        Some((path, device, _)) => {
            assert_eq!(path, SOFTWARE);
            assert_eq!(device.adapter().description, warp.adapter().description);
            assert_eq!(passed, []);
        }
        // An N edition of Windows without the media pack has no encoder.
        None => assert_eq!(passed, [PassedOver::NoMicrosoftEncoder]),
    }
}

#[test]
fn an_encoder_that_fails_its_trial_is_left_for_the_next() {
    let failed = |_: &_, _, _| -> Result<(), EncoderError> { Err(EncoderError::DeviceLost) };
    let (path, controls) = first_working(candidates(&offered()), |id, config, then| {
        if id.as_str() == HARDWARE_ENCODER_ID {
            return failed(id, config, then);
        }
        Ok(())
    })
    .expect("the software encoder");
    assert_eq!(path, SOFTWARE);
    assert_eq!(controls.descriptor.id.as_str(), SOFTWARE_ENCODER_ID);
    assert!(
        first_working(candidates(&offered()), failed).is_none(),
        "rav1e then"
    );
    // An encoder that writes no H.264 is no candidate.
    let mut other = offered();
    for descriptor in &mut other {
        descriptor.supported_video_codecs = vec![VideoCodec::Hevc];
    }
    assert!(candidates(&other).is_empty());
}

/// A scratch folder, removed when the test ends.
pub(in crate::recording) struct Scratch(pub(in crate::recording) PathBuf);

impl Scratch {
    pub(in crate::recording) fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("openrecord-mf-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("a scratch folder");
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The launcher Record would use beside the program: never asked here.
pub(in crate::recording) struct Never;

impl RecordingLauncher for Never {
    fn setup(&self) -> Result<String, String> {
        Err("not asked".into())
    }

    fn launch(&self, _path: &Path) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        panic!("Record runs on the program")
    }
}

/// The one colour of the scene of [`program`], and its luma in BT.709.
const SCENE_RGBA: u32 = 0x20_80_c0_ff;
#[cfg(windows)]
pub(in crate::recording) const SCENE_LUMA: u8 = 112;

/// The app's program as chosen on a computer without NVENC and without a
/// GPU encoder: the active scene, one colour, on a 640×360 canvas at
/// 30 fps, composed on WARP. `None` (with `SKIPPED` printed) where
/// Windows has no software H.264 encoder, unless `OPENRECORD_REQUIRE_MF=1`.
pub(super) fn program(test: &str) -> Option<Arc<SystemProgram>> {
    program_with(test, None, &(Arc::new(SystemMediaClock::new()) as _))
}

/// [`program`] stamped on `clock`, with the sound of `sound`.
pub(in crate::recording) fn program_with(
    test: &str,
    sound: Option<Arc<AppAudio>>,
    clock: &Arc<dyn MediaClock>,
) -> Option<Arc<SystemProgram>> {
    let descriptor = listed(&SystemEncoder::new()).into_iter().find(|found| {
        found.id.as_str() == SOFTWARE_ENCODER_ID && found.supports_video_codec(VideoCodec::H264)
    });
    let Some(descriptor) = descriptor else {
        assert!(
            !required("OPENRECORD_REQUIRE_MF"),
            "OPENRECORD_REQUIRE_MF=1 but Microsoft's software H.264 encoder is missing"
        );
        println!("SKIPPED {test}: no Microsoft software H.264 encoder");
        return None;
    };
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("On air")).unwrap();
    scenes.set_active(scene).unwrap();
    let colour = SourceKind::Color {
        rgba: SCENE_RGBA,
        // The whole stage, whatever the size of the canvas.
        size: Size::new(1920, 1080),
    };
    scenes.add_source(scene, colour, None).unwrap();
    let store = Arc::new(InMemoryPreferencesStore::default());
    let mut set = CanvasSet::standard();
    let pc = set.canvases()[0].id();
    let settings = openrecord_domain::canvas::CanvasSettings {
        size: Size::new(640, 360),
        frame_rate: FrameRate::FPS_30,
        ..set.canvases()[0].settings()
    };
    set.set_settings(pc, settings).unwrap();
    store.save_canvas_set(Some(&set)).unwrap();
    let program = SystemProgram::new(EncoderChoice::Auto, sound, Arc::clone(clock))
        .with_scene(SceneSource {
            scenes,
            images: Arc::new(ImageFileLoader::new()),
            reconnects: None,
            widgets: None,
        })
        .with_canvases(store as Arc<dyn PreferencesStore>);
    program.prepared.keep(Prepared {
        path: SOFTWARE,
        device: Some(
            Device::create(AdapterPreference::Warp)
                .expect("WARP")
                .into(),
        ),
        display: DisplayBackend::IN_TESTS,
        encoder: Some(controls(descriptor)),
        scene_device: KeptDevice::on(AdapterPreference::Warp),
        passed: Vec::new(),
    });
    Some(Arc::new(program))
}

/// Wait until `done`, for a program slowed by the machine's load.
pub(in crate::recording) fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Whether the environment says that `switch` is needed here.
fn required(switch: &str) -> bool {
    std::env::var(switch).is_ok_and(|value| value == "1")
}

fn tools_present() -> bool {
    let present = ["ffprobe", "ffmpeg"].into_iter().all(|tool| {
        Command::new(tool)
            .arg("-version")
            .output()
            .is_ok_and(|output| output.status.success())
    });
    assert!(
        present
            || !(required("OPENRECORD_REQUIRE_FFMPEG") || required("OPENRECORD_REQUIRE_FFPROBE")),
        "ffmpeg and ffprobe are required"
    );
    present
}

/// The H.264 pictures of the file at `path`, as the repository's own
/// readers find them, with the `avcC` of its track.
fn stored_pictures(path: &Path) -> (Vec<u8>, Vec<EncodedPacket>) {
    let data = std::fs::read(path).expect("the file");
    let is_mp4 = path.extension().is_some_and(|extension| extension == "mp4");
    let (config, pictures): (_, Vec<(bool, Vec<u8>)>) = if is_mp4 {
        let movie = fmp4::read(&data).expect("a readable fragmented MP4");
        let track = &movie.tracks[0];
        assert_eq!((&track.handler, &track.entry), (b"vide", b"avc1"));
        let samples = track.samples.iter();
        let pictures = samples.map(|sample| (sample.sync, sample.data.clone()));
        (track.codec_config.clone(), pictures.collect())
    } else {
        let file = mkv::read(&data).expect("a readable Matroska file");
        assert!(!file.truncated);
        let track = &file.tracks[0];
        assert_eq!(track.codec_id, "V_MPEG4/ISO/AVC");
        assert_eq!(track.pixels, Some((640, 360)));
        let blocks = file.blocks(track.number).into_iter();
        let pictures = blocks.map(|block| (block.keyframe, block.data.clone()));
        (track.codec_private.clone(), pictures.collect())
    };
    let packets = pictures.into_iter().zip(0..);
    let packets = packets.map(|((is_keyframe, data), index)| {
        let at = FrameRate::FPS_30.pts(index);
        EncodedPacket {
            video_codec: Some(VideoCodec::H264),
            framing: PacketFraming::LengthPrefixed4,
            data: data.into(),
            pts: at,
            dts: at,
            is_keyframe,
        }
    });
    (config, packets.collect())
}

/// The file at `path` holds `frames` pictures of the scene of
/// [`program`], each decoded by Media Foundation; and by ffmpeg, which
/// must find no error in them, where it is installed or the environment
/// says that it is needed.
pub(super) fn check_file(path: &Path, frames: u64) {
    let (config, packets) = stored_pictures(path);
    assert_eq!(packets.len() as u64, frames, "pictures in the file");
    assert!(packets[0].is_keyframe, "the first picture stands alone");
    #[cfg(windows)]
    check_with_the_system(config, &packets, frames);
    #[cfg(not(windows))]
    let _ = config;
    check_with_ffmpeg(path, frames);
}

/// Media Foundation decodes `packets`, the `frames` pictures of a file.
#[cfg(windows)]
fn check_with_the_system(config: Vec<u8>, packets: &[EncodedPacket], frames: u64) {
    let mut decoder = MediaFoundationDecoding
        .open(&DecodedVideo {
            codec: VideoCodec::H264,
            width: 640,
            height: 360,
            frame_rate: FrameRate::FPS_30,
            color_space: ColorSpace::BT709_SDR,
            codec_config: Some(config.into()),
        })
        .expect("a decoder comes with the encoder");
    let mut pictures = Vec::new();
    for packet in packets {
        decoder.feed(packet).expect("a picture of the file decodes");
        decoder.drain(&mut pictures).expect("decoded");
    }
    decoder.flush(&mut pictures).expect("decoded to its end");
    assert_eq!(pictures.len() as u64, frames, "pictures decoded");
    let shown = corners(pictures.last().expect("a picture"));
    assert!(
        shown.iter().all(|luma| luma.abs_diff(SCENE_LUMA) <= 6),
        "the scene is not what the file shows: {shown:?}"
    );
}

/// The luma near each corner of `picture`.
#[cfg(windows)]
pub(in crate::recording) fn corners(picture: &VideoFrame) -> [u8; 4] {
    let VideoFrame::Cpu {
        width,
        height,
        stride,
        data,
        ..
    } = picture
    else {
        panic!("a decoded picture is on the CPU");
    };
    let (right, bottom) = (width - 8, height - 8);
    [(8, 8), (right, 8), (8, bottom), (right, bottom)].map(|(x, y)| data[(y * stride + x) as usize])
}

/// ffprobe names the picture and counts its packets, and ffmpeg decodes
/// every frame without an error.
fn check_with_ffmpeg(path: &Path, frames: u64) {
    if !tools_present() {
        println!("SKIPPED the external decode: ffprobe or ffmpeg is not on PATH");
        return;
    }
    let output = Command::new("ffprobe")
        .args(["-v", "error", "-count_packets", "-show_entries"])
        .arg("stream=codec_name,width,height,nb_read_packets")
        .args(["-of", "csv=p=0"])
        .arg(path)
        .output()
        .expect("ffprobe runs");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        format!("h264,640,360,{frames}"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let decoded = Command::new("ffmpeg")
        .args(["-v", "error", "-xerror", "-i"])
        .arg(path)
        .args(["-f", "null", "-"])
        .output()
        .expect("ffmpeg runs");
    let errors = String::from_utf8_lossy(&decoded.stderr);
    assert!(
        decoded.status.success() && errors.trim().is_empty(),
        "{errors}"
    );
}

/// Record on the program, a stream that joins and leaves it, and Record
/// to its end: one encoder, switched to the stream's rate and back, and a
/// file that decodes, in each container that takes H.264.
#[test]
fn record_and_go_live_share_a_media_foundation_encoder() {
    let test = "record_and_go_live_share_a_media_foundation_encoder";
    let Some(program) = program(test) else {
        return;
    };
    assert!(program.records(), "Record runs on the program");
    assert_eq!(
        ProgramLauncher::setup(program.as_ref()).unwrap(),
        "The active scene, 640×360 at 30 fps, H.264 (software)."
    );
    for container in [
        RecordingContainer::FragmentedMp4,
        RecordingContainer::Matroska,
    ] {
        let scratch = Scratch::new(container.extension());
        let outputs = Arc::new(ProgramOutputs::new(
            Arc::clone(&program) as Arc<dyn ProgramLauncher>,
            Arc::new(stamped_muxer()),
        ));
        let recorder = ProgramRecorder::new(
            Arc::clone(&program),
            Arc::clone(&outputs),
            Arc::new(Never) as _,
        );
        let path = scratch.0.join(format!("clip.{}", container.extension()));
        let run = recorder
            .launch_in(&path, container)
            .expect("the recording starts on the program");
        wait_for("half a second recorded", || {
            run.recorded() >= Duration::from_millis(500)
        });

        let sink = Arc::new(Sink::default());
        let received = Arc::clone(&sink.received);
        let streaming = StreamingService::new(sink, StreamingConfig::DEFAULT);
        outputs
            .start_stream(Some(1_500), |layout| {
                assert_eq!(layout.video.codec, VideoCodec::H264);
                streaming.start(vec![target()], layout)
            })
            .expect("the stream joins the recording");
        wait_for("a second of stream", || {
            received.video.load(Ordering::Relaxed) >= 30
        });
        assert_eq!(
            received.first_key.load(Ordering::Relaxed),
            1,
            "the stream starts at a keyframe"
        );
        outputs.stop_stream().expect("the stream leaves");
        let live_until = run.recorded();
        wait_for("the recording to go on alone", || {
            run.recorded() >= live_until + Duration::from_millis(500)
        });
        let file = run.stop().expect("the recording stops");
        assert!(file.complete, "{container}: {file:?}");
        // At least what the stream received of the encoder they share.
        assert!(file.frames >= 30, "{container}: {file:?}");
        check_file(&path, file.frames);
    }
}

/// Settings > Output sets this encoder, and Go Live switches it to a
/// constant bitrate under the destinations' limit.
#[test]
fn settings_and_go_live_know_the_media_foundation_encoder() {
    let test = "settings_and_go_live_know_the_media_foundation_encoder";
    let Some(program) = program(test) else {
        return;
    };
    let stream = ProgramRate::Stream {
        max_kbps: Some(2_500),
    };
    assert_eq!(
        program.rate_control(stream),
        Some(RateControlMode::ConstantBitrate {
            bitrate_kbps: 2_500,
            buffer_ms: 1_000
        })
    );
    let source = ProgramEncoder::new(Arc::clone(&program));
    let encoder = source.output_encoder().expect("already chosen");
    assert_eq!(encoder.controls.descriptor.id.as_str(), SOFTWARE_ENCODER_ID);
    let facts = source.program_facts().expect("already chosen");
    assert!(facts.draws_canvases && facts.shares_encoder);
}

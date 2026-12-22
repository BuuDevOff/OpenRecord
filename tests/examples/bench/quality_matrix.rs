//! `quality-matrix`: one clip encoded offline by several encoders at the
//! same bitrates, every frame of it, then decoded and compared with what
//! each encoder was given: PSNR, SSIM, VMAF when the installed ffmpeg has
//! libvmaf, the bitrate each one really reached, and a crop of one frame
//! of each for the eye (ADR-0326).
//!
//! An offline encode does not depend on how busy the machine is: nothing
//! is dropped and nothing is timed here. ffmpeg is the installed program;
//! nothing is linked, downloaded or shipped. `x264` is the encoder OBS
//! Studio uses in software, with the settings OBS gives it by default
//! (preset veryfast, CBR, a buffer of one second) and the protocol's own:
//! a keyframe every 2 s, no B-frames.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use futures::executor::block_on;
use openrecord_application::ports::encoding::{
    BackendId, EncodedPacket, EncoderError, EncodingPort, GopConfig, LatencyMode, QualityPreset,
    RateControlMode, VideoCodec, VideoEncoder, VideoEncoderConfig,
};
use openrecord_application::ports::muxing::{Container, MuxingPort, TrackConfig, VideoTrackConfig};
use openrecord_encoding::{Rav1eBackend, RAV1E_BACKEND_ID};
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, VideoFrame};
use openrecord_muxing::Muxer;
use openrecord_tests::quality::Y4mHeader;
use serde_json::{json, Value};

use crate::{environment, number, quality, results, value};

/// Side of the crop kept for the eye, before it is doubled.
const CROP: (usize, usize) = (480, 270);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Encoder {
    Rav1e,
    X264,
    NvencH264,
    NvencHevc,
}

impl Encoder {
    fn parse(name: &str) -> Result<Self, String> {
        match name {
            "rav1e" => Ok(Self::Rav1e),
            "x264" => Ok(Self::X264),
            "nvenc-h264" => Ok(Self::NvencH264),
            "nvenc-hevc" => Ok(Self::NvencHevc),
            other => Err(format!(
                "no encoder named {other}: rav1e, x264, nvenc-h264 or nvenc-hevc"
            )),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Rav1e => "rav1e",
            Self::X264 => "x264",
            Self::NvencH264 => "nvenc-h264",
            Self::NvencHevc => "nvenc-hevc",
        }
    }

    fn settings(self) -> &'static str {
        match self {
            Self::Rav1e => "Open Record, rav1e AV1 speed 10, VBR, low latency, 2 s GOP",
            Self::X264 => {
                "FFmpeg libx264 as OBS sets it: veryfast, High, CBR with a 1 s buffer, 2 s GOP, \
                 no B-frames"
            }
            Self::NvencH264 => {
                "Open Record, NVENC H.264 P4, low latency, CBR with a 1 s buffer, 2 s GOP, no \
                 B-frames"
            }
            Self::NvencHevc => {
                "Open Record, NVENC HEVC P4, low latency, CBR with a 1 s buffer, 2 s GOP, no \
                 B-frames"
            }
        }
    }
}

struct Options {
    reference: PathBuf,
    kbps: Vec<u32>,
    encoders: Vec<Encoder>,
    out: PathBuf,
    ffmpeg: String,
    frame: Option<u64>,
}

fn parse(args: &[String]) -> Result<Options, String> {
    let (mut reference, mut out, mut frame) = (None, None, None);
    let mut kbps = vec![2_500, 6_000];
    let mut encoders = vec![Encoder::Rav1e, Encoder::X264];
    let mut ffmpeg = "ffmpeg".to_owned();
    let mut args = args.iter();
    while let Some(flag) = args.next() {
        let text = value(&mut args, flag)?;
        match flag.as_str() {
            "--reference" => reference = Some(PathBuf::from(text)),
            "--out" => out = Some(PathBuf::from(text)),
            "--ffmpeg" => text.clone_into(&mut ffmpeg),
            "--frame" => frame = Some(number(text, flag)?),
            "--kbps" => {
                kbps = text
                    .split(',')
                    .map(|rate| {
                        u32::try_from(number(rate.trim(), flag)?).map_err(|error| error.to_string())
                    })
                    .collect::<Result<_, _>>()?;
            }
            "--encoders" => {
                encoders = text
                    .split(',')
                    .map(|name| Encoder::parse(name.trim()))
                    .collect::<Result<_, _>>()?;
            }
            _ => return Err(format!("unknown option {flag}")),
        }
    }
    // The ffmpeg commands run in the results folder.
    let reference = std::path::absolute(reference.ok_or("quality-matrix needs --reference")?)
        .map_err(|error| error.to_string())?;
    let out = std::path::absolute(out.ok_or("quality-matrix needs --out")?)
        .map_err(|error| error.to_string())?;
    Ok(Options {
        reference,
        kbps,
        encoders,
        out,
        ffmpeg,
        frame,
    })
}

/// Run ffmpeg in `folder`; an error holds what it printed last.
fn ffmpeg(options: &Options, args: &[&str]) -> Result<(), String> {
    let output = Command::new(&options.ffmpeg)
        .current_dir(&options.out)
        .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y"])
        .args(args)
        .output()
        .map_err(|error| format!("cannot start {}: {error}", options.ffmpeg))?;
    if output.status.success() {
        return Ok(());
    }
    let text = String::from_utf8_lossy(&output.stderr);
    Err(format!(
        "ffmpeg failed: {}",
        text.lines().last().unwrap_or("no message")
    ))
}

fn config(encoder: Encoder, header: Y4mHeader, kbps: u32) -> Result<VideoEncoderConfig, String> {
    let (num, den) = header.frame_rate;
    let size = |side: usize| u32::try_from(side).map_err(|error| error.to_string());
    let on_gpu = encoder != Encoder::Rav1e;
    Ok(VideoEncoderConfig {
        codec: match encoder {
            Encoder::Rav1e => VideoCodec::Av1,
            Encoder::NvencHevc => VideoCodec::Hevc,
            Encoder::X264 | Encoder::NvencH264 => VideoCodec::H264,
        },
        input_pixel_format: if on_gpu {
            PixelFormat::Nv12
        } else {
            PixelFormat::I420
        },
        width: size(header.width)?,
        height: size(header.height)?,
        frame_rate: FrameRate { num, den },
        color_space: ColorSpace::BT709_SDR,
        rate_control: if on_gpu {
            RateControlMode::ConstantBitrate {
                bitrate_kbps: kbps,
                buffer_ms: 1_000,
            }
        } else {
            RateControlMode::VariableBitrate {
                average_kbps: kbps,
                max_kbps: kbps,
            }
        },
        gop: GopConfig {
            keyframe_interval_frames: num * 2 / den.max(1),
            max_b_frames: 0,
            scene_cut_detection: false,
        },
        preset: if on_gpu {
            QualityPreset::Balanced
        } else {
            QualityPreset::UltraFast
        },
        latency: LatencyMode::LowLatency,
    })
}

/// Every frame of the clip through `encoder`, waiting whenever it is
/// busy, into a fragmented MP4 file. `given` turns the clip's planes into
/// the frame the encoder takes.
fn encode(
    clip: &Path,
    config: &VideoEncoderConfig,
    encoder: &mut (dyn VideoEncoder + Send),
    mut given: impl FnMut(Vec<u8>, i64) -> Result<VideoFrame, String>,
    file: &Path,
) -> Result<u32, String> {
    let mut reader = quality::open(clip)?;
    let mut planes = Vec::new();
    let mut packets: Vec<EncodedPacket> = Vec::new();
    let mut frames = 0_u32;
    while reader
        .read_frame(&mut planes)
        .map_err(|error| error.to_string())?
    {
        let frame = given(std::mem::take(&mut planes), i64::from(frames))?;
        loop {
            match encoder.feed(&frame) {
                Ok(()) => break,
                Err(EncoderError::EncoderBusy) => {
                    encoder.drain(&mut packets).map_err(|e| e.to_string())?;
                    std::thread::yield_now();
                }
                Err(error) => return Err(error.to_string()),
            }
        }
        encoder.drain(&mut packets).map_err(|e| e.to_string())?;
        frames += 1;
    }
    encoder.flush(&mut packets).map_err(|e| e.to_string())?;
    if packets.len() != frames as usize {
        return Err(format!("{frames} frames gave {} packets", packets.len()));
    }
    let track = VideoTrackConfig {
        codec: config.codec,
        width: config.width,
        height: config.height,
        frame_rate: config.frame_rate,
        timescale: config.frame_rate.num,
        codec_config: encoder.codec_config(),
        color_space: config.color_space,
    };
    let sink = std::fs::File::create(file).map_err(|error| error.to_string())?;
    let mut writer = Muxer::default()
        .open(
            Container::FMp4,
            vec![TrackConfig::Video(track)],
            Box::new(sink),
        )
        .map_err(|error| error.to_string())?;
    for packet in &packets {
        writer
            .write_packet(0, packet)
            .map_err(|error| error.to_string())?;
    }
    writer.finish().map_err(|error| error.to_string())?;
    Ok(frames)
}

/// The clip through rav1e: the encoder gets the clip's own planes.
fn encode_rav1e(options: &Options, config: &VideoEncoderConfig, file: &Path) -> Result<(), String> {
    let mut encoder = block_on(
        Rav1eBackend.open_video_encoder(&BackendId::new(RAV1E_BACKEND_ID), config.clone()),
    )
    .map_err(|error| error.to_string())?;
    let given = |planes: Vec<u8>, index: i64| {
        Ok(VideoFrame::Cpu {
            format: PixelFormat::I420,
            width: config.width,
            height: config.height,
            stride: config.width,
            data: Arc::from(planes.into_boxed_slice()),
            color_space: ColorSpace::BT709_SDR,
            pts: config.frame_rate.pts(index),
        })
    };
    encode(&options.reference, config, encoder.as_mut(), given, file)?;
    Ok(())
}

/// The clip through FFmpeg's libx264, with the settings of OBS.
fn encode_x264(
    options: &Options,
    config: &VideoEncoderConfig,
    kbps: u32,
    file: &str,
) -> Result<(), String> {
    let rate = format!("{kbps}k");
    let gop = config.gop.keyframe_interval_frames.to_string();
    let clip = options.reference.to_string_lossy();
    ffmpeg(
        options,
        &[
            "-i",
            &clip,
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-profile:v",
            "high",
            "-b:v",
            &rate,
            "-minrate",
            &rate,
            "-maxrate",
            &rate,
            "-bufsize",
            &rate,
            "-g",
            &gop,
            "-sc_threshold",
            "0",
            "-bf",
            "0",
            file,
        ],
    )
}

/// The clip through NVENC, on the NVIDIA GPU: each frame composed to NV12
/// as a recording composes it, and read back once, before it is encoded,
/// into `given_file`: that is what the result is compared with.
#[cfg(windows)]
fn encode_nvenc(
    options: &Options,
    config: &VideoEncoderConfig,
    file: &Path,
    given_file: &Path,
) -> Result<(), String> {
    use openrecord_gpu::d3d11::{AdapterPreference, D3d11Device, NVIDIA_VENDOR_ID};
    use openrecord_nvenc::{NvencBackend, NVENC_BACKEND_ID};

    let device = D3d11Device::create(AdapterPreference::Vendor(NVIDIA_VENDOR_ID))
        .map_err(|error| format!("no NVIDIA GPU: {error}"))?;
    let mut encoder = block_on(
        NvencBackend::new(Arc::clone(&device))
            .open_video_encoder(&BackendId::new(NVENC_BACKEND_ID), config.clone()),
    )
    .map_err(|error| error.to_string())?;
    let mut composed = gpu::Composed::new(&device, config, given_file)?;
    encode(
        &options.reference,
        config,
        encoder.as_mut(),
        |planes, index| composed.frame(&planes, index),
        file,
    )?;
    composed.finish()
}

#[cfg(not(windows))]
fn encode_nvenc(
    _options: &Options,
    _config: &VideoEncoderConfig,
    _file: &Path,
    _given_file: &Path,
) -> Result<(), String> {
    Err("NVENC needs Windows".into())
}

/// The GPU side of an NVENC encode.
#[cfg(windows)]
mod gpu {
    use std::fs::File;
    use std::io::{BufWriter, Write as _};
    use std::path::Path;
    use std::sync::Arc;

    use openrecord_application::ports::compositor::{CanvasFormat, FrameConverter};
    use openrecord_application::ports::encoding::VideoEncoderConfig;
    use openrecord_compositor::D3d11Compositor;
    use openrecord_gpu::d3d11::{read_texture, D3d11Device, PooledTexture};
    use openrecord_media_core::{ColorSpace, PixelFormat, VideoFrame};
    use openrecord_tests::planes::{bgra_of_i420, i420_of_nv12};
    use openrecord_tests::quality::{write_y4m_frame, write_y4m_header, Y4mHeader};

    /// Composes the clip's frames to NV12 textures and keeps a copy of
    /// each as the reference.
    pub struct Composed {
        device: Arc<D3d11Device>,
        compositor: D3d11Compositor,
        config: VideoEncoderConfig,
        given: BufWriter<File>,
    }

    impl Composed {
        pub fn new(
            device: &Arc<D3d11Device>,
            config: &VideoEncoderConfig,
            given: &Path,
        ) -> Result<Self, String> {
            let canvas = CanvasFormat {
                width: config.width,
                height: config.height,
                pixel_format: PixelFormat::Nv12,
                color_space: ColorSpace::BT709_SDR,
            };
            let mut given = BufWriter::new(File::create(given).map_err(|e| e.to_string())?);
            write_y4m_header(
                &mut given,
                &Y4mHeader {
                    width: config.width as usize,
                    height: config.height as usize,
                    frame_rate: (config.frame_rate.num, config.frame_rate.den),
                },
            )
            .map_err(|error| error.to_string())?;
            Ok(Self {
                device: Arc::clone(device),
                compositor: D3d11Compositor::new(Arc::clone(device), canvas)
                    .map_err(|error| error.to_string())?,
                config: config.clone(),
                given,
            })
        }

        pub fn frame(&mut self, planes: &[u8], index: i64) -> Result<VideoFrame, String> {
            let (width, height) = (self.config.width, self.config.height);
            let picture = VideoFrame::Cpu {
                format: PixelFormat::Bgra8,
                width,
                height,
                stride: width * 4,
                data: Arc::from(
                    bgra_of_i420(planes, width as usize, height as usize).into_boxed_slice(),
                ),
                color_space: ColorSpace::SRGB,
                pts: self.config.frame_rate.pts(index),
            };
            let frame = self
                .compositor
                .convert(&picture)
                .map_err(|error| error.to_string())?;
            let VideoFrame::Gpu { handle, .. } = &frame else {
                return Err("the Direct3D 11 compositor returned a CPU frame".into());
            };
            let texture = PooledTexture::from_handle(handle, &self.device)
                .map_err(|error| error.to_string())?;
            let image = read_texture(&self.device.lock_context(), texture.texture())
                .map_err(|error| error.to_string())?;
            let planar = i420_of_nv12(
                &image.data,
                image.stride as usize,
                width as usize,
                height as usize,
            );
            write_y4m_frame(&mut self.given, &planar).map_err(|error| error.to_string())?;
            Ok(frame)
        }

        pub fn finish(mut self) -> Result<(), String> {
            self.given.flush().map_err(|error| error.to_string())
        }
    }
}

/// The VMAF of `decoded` against `reference`, as the installed ffmpeg's
/// libvmaf computes it; `None` when it has none.
fn vmaf(options: &Options, decoded: &str, reference: &str, log: &str) -> Option<Value> {
    let filter = format!("[0:v][1:v]libvmaf=log_fmt=json:log_path={log}");
    ffmpeg(
        options,
        &[
            "-i", decoded, "-i", reference, "-lavfi", &filter, "-f", "null", "-",
        ],
    )
    .map_err(|error| eprintln!("bench: no VMAF: {error}"))
    .ok()?;
    let path = options.out.join(log);
    let text = std::fs::read_to_string(&path).ok()?;
    let _ = std::fs::remove_file(path);
    let log: Value = serde_json::from_str(&text).ok()?;
    let pooled = &log["pooled_metrics"]["vmaf"];
    Some(json!({
        "libvmaf": log["version"],
        "mean": pooled["mean"],
        "harmonic_mean": pooled["harmonic_mean"],
        "min_frame": pooled["min"],
    }))
}

/// Keep a crop of frame `index` of `clip`, doubled without smoothing.
fn look(
    options: &Options,
    clip: &str,
    header: Y4mHeader,
    index: u64,
    file: &str,
) -> Result<(), String> {
    let (width, height) = (CROP.0.min(header.width), CROP.1.min(header.height));
    let (x, y) = ((header.width - width) / 2, (header.height - height) / 2);
    let filter = format!(
        "select=eq(n\\,{index}),crop={width}:{height}:{x}:{y},scale=iw*2:ih*2:flags=neighbor"
    );
    ffmpeg(
        options,
        &[
            "-i",
            clip,
            "-vf",
            &filter,
            "-frames:v",
            "1",
            "-update",
            "1",
            file,
        ],
    )
}

/// Every frame of a clip.
fn count_frames(clip: &Path) -> Result<u64, String> {
    let mut reader = quality::open(clip)?;
    let (mut planes, mut frames) = (Vec::new(), 0);
    while reader
        .read_frame(&mut planes)
        .map_err(|error| error.to_string())?
    {
        frames += 1;
    }
    Ok(frames)
}

/// One encoder at one bitrate.
fn measure(
    options: &Options,
    encoder: Encoder,
    header: Y4mHeader,
    kbps: u32,
    (frames, looked): (u64, u64),
) -> Result<Value, String> {
    let label = format!("{}-{kbps}", encoder.name());
    eprintln!("bench: {label}");
    let config = config(encoder, header, kbps)?;
    let (file, decoded, given) = (
        format!("{label}.mp4"),
        format!("{label}.y4m"),
        format!("{label}-given.y4m"),
    );
    let path = options.out.join(&file);
    let mut reference = options.reference.clone();
    match encoder {
        Encoder::Rav1e => encode_rav1e(options, &config, &path)?,
        Encoder::X264 => encode_x264(options, &config, kbps, &file)?,
        Encoder::NvencH264 | Encoder::NvencHevc => {
            reference = options.out.join(&given);
            encode_nvenc(options, &config, &path, &reference)?;
        }
    }
    let bytes = std::fs::metadata(&path)
        .map_err(|error| error.to_string())?
        .len();
    ffmpeg(
        options,
        &[
            "-i",
            &file,
            "-f",
            "yuv4mpegpipe",
            "-pix_fmt",
            "yuv420p",
            &decoded,
        ],
    )?;
    let mut figures = quality::compare(&reference, &options.out.join(&decoded))?;
    if figures["frames_compared"].as_u64() != Some(frames) {
        return Err(format!(
            "{label}: {} of {frames} frames came back",
            figures["frames_compared"]
        ));
    }
    let vmaf = vmaf(
        options,
        &decoded,
        &reference.to_string_lossy(),
        &format!("{label}.vmaf.json"),
    );
    look(options, &decoded, header, looked, &format!("{label}.png"))?;
    let _ = std::fs::remove_file(options.out.join(&decoded));
    let _ = std::fs::remove_file(options.out.join(&given));

    let (num, den) = header.frame_rate;
    #[allow(clippy::cast_precision_loss)] // a frame count
    let seconds = frames as f64 * f64::from(den) / f64::from(num);
    let reached = openrecord_tests::bench::kbps(bytes, seconds).ok_or("an empty clip")?;
    figures["encoder"] = json!(encoder.name());
    figures["settings"] = json!(encoder.settings());
    figures["kbps_asked"] = json!(kbps);
    figures["kbps_reached"] = json!(reached);
    figures["bytes"] = json!(bytes);
    figures["vmaf"] = vmaf.unwrap_or(Value::Null);
    figures["picture"] = json!(format!("{label}.png"));
    Ok(figures)
}

fn markdown(results: &[Value]) -> String {
    let cell = |value: &Value, digits: usize| {
        value
            .as_f64()
            .map_or_else(|| "–".to_owned(), |value| format!("{value:.digits$}"))
    };
    let mut text = String::from(
        "| Asked, kb/s | Encoder | Reached, kb/s (of asked) | PSNR all, dB | SSIM all | \
         VMAF mean | VMAF worst frame |\n|---|---|---|---|---|---|---|\n",
    );
    for result in results {
        let asked = result["kbps_asked"].as_f64().unwrap_or(f64::NAN);
        let reached = result["kbps_reached"].as_f64().unwrap_or(f64::NAN);
        let _ = writeln!(
            text,
            "| {asked:.0} | {} | {reached:.0} ({:.0} %) | {} | {} | {} | {} |",
            result["encoder"].as_str().unwrap_or("?"),
            reached / asked * 100.0,
            cell(&result["psnr_db"]["all"], 2),
            cell(&result["ssim"]["all"], 4),
            cell(&result["vmaf"]["mean"], 2),
            cell(&result["vmaf"]["min_frame"], 2),
        );
    }
    text + &at_equal_bitrate(results)
}

/// A score, and where it is in a result.
type Score = (&'static str, fn(&Value) -> Option<f64>);

/// The scores compared.
const SCORES: [Score; 3] = [
    ("PSNR all, dB", |result| result["psnr_db"]["all"].as_f64()),
    ("SSIM all", |result| result["ssim"]["all"].as_f64()),
    ("VMAF mean", |result| result["vmaf"]["mean"].as_f64()),
];

/// The other encoders at the very bitrates the first one reached. An
/// encoder misses the bitrate it is asked by a few percent, each in its
/// own way, so the rows above are near one bitrate, not at one.
fn at_equal_bitrate(measured: &[Value]) -> String {
    let name = |result: &Value| result["encoder"].as_str().unwrap_or("?").to_owned();
    let Some(first) = measured.first().map(name) else {
        return String::new();
    };
    let mut others: Vec<String> = Vec::new();
    for result in measured {
        let other = name(result);
        if other != first && !others.contains(&other) {
            others.push(other);
        }
    }
    let mut text = String::new();
    for other in others {
        let _ = write!(
            text,
            "\n`{other}` minus `{first}` at the bitrates `{first}` reached, read between the \
             measured points of `{other}` on a logarithmic scale (– outside them):\n\n| kb/s |"
        );
        for (heading, _) in SCORES {
            let _ = write!(text, " {heading} |");
        }
        let _ = writeln!(text, "\n|---|---|---|---|");
        for reached in measured.iter().filter(|result| name(result) == first) {
            let Some(kbps) = reached["kbps_reached"].as_f64() else {
                continue;
            };
            let _ = write!(text, "| {kbps:.0} |");
            for (_, score) in SCORES {
                let points: Vec<(f64, f64)> = measured
                    .iter()
                    .filter(|result| name(result) == other)
                    .filter_map(|result| Some((result["kbps_reached"].as_f64()?, score(result)?)))
                    .collect();
                let difference = results::score_at(&points, kbps)
                    .zip(score(reached))
                    .map(|(theirs, ours)| theirs - ours);
                let _ = match difference {
                    Some(difference) => write!(text, " {difference:+.4} |"),
                    None => write!(text, " – |"),
                };
            }
            text.push('\n');
        }
    }
    text
}

/// `quality-table`: the tables of a `quality.json` again.
pub fn table(file: &Path) -> Result<(), String> {
    let text = std::fs::read_to_string(file)
        .map_err(|error| format!("cannot read {}: {error}", file.display()))?;
    let report: Value = serde_json::from_str(&text).map_err(|error| error.to_string())?;
    let measured = report["results"]
        .as_array()
        .ok_or("not a file of quality-matrix")?;
    println!("{}", markdown(measured));
    Ok(())
}

/// `quality-matrix`.
pub fn run(args: &[String]) -> Result<(), String> {
    let options = parse(args)?;
    std::fs::create_dir_all(&options.out)
        .map_err(|error| format!("cannot create the results folder: {error}"))?;
    let header = quality::open(&options.reference)?.header();
    if header.frame_rate.0 == 0 || header.frame_rate.1 == 0 {
        return Err("the reference names no frame rate, so no bitrate can be told".into());
    }
    let frames = count_frames(&options.reference)?;
    if frames == 0 {
        return Err("the reference holds no frame".into());
    }
    let looked = options.frame.unwrap_or(frames / 2).min(frames - 1);
    look(
        &options,
        &options.reference.to_string_lossy(),
        header,
        looked,
        "reference.png",
    )?;
    let mut results = Vec::new();
    for &kbps in &options.kbps {
        for &encoder in &options.encoders {
            results.push(measure(&options, encoder, header, kbps, (frames, looked))?);
        }
    }
    let version = Command::new(&options.ffmpeg)
        .arg("-version")
        .output()
        .ok()
        .and_then(|output| {
            String::from_utf8_lossy(&output.stdout)
                .lines()
                .next()
                .map(str::to_owned)
        });
    let table = markdown(&results);
    let report = json!({
        "harness": "openrecord-tests example bench, quality-matrix (ADR-0326)",
        "clip": {
            "size": [header.width, header.height],
            "frame_rate": [header.frame_rate.0, header.frame_rate.1],
            "frames": frames,
            "frame_kept_as_pictures": looked,
        },
        "ffmpeg": version,
        "environment": environment::collect(),
        "results": results,
    });
    let text = serde_json::to_string_pretty(&report).map_err(|error| error.to_string())?;
    std::fs::write(options.out.join("quality.json"), text + "\n")
        .map_err(|error| error.to_string())?;
    std::fs::write(options.out.join("quality.md"), &table).map_err(|error| error.to_string())?;
    println!("{table}");
    Ok(())
}

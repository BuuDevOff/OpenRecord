//! GPU against CPU parity of the P010 conversions (ADR-0105).
//!
//! Every case runs on WARP only, the software adapter every Windows
//! installation has; the hardware adapter is not used. Inputs are
//! synthetic: hash patterns, ramps and every corner of the code range.
//!
//! Tolerance, stated before measuring: the GPU computes in `f32` what the
//! CPU computes in `f64`, so a value that lands within float error of a
//! rounding boundary may round the other way.
//!
//! - Decode (P010 to BGRA8/RGBA8) against `p010_to_rgb8`: max |Δ| ≤ 1 on
//!   every channel.
//! - Encode (BGRA8/RGBA8 to P010) against `rgb8_to_p010`: max |Δ| ≤ 1
//!   10-bit code on every luma and chroma sample.
//! - An HDR source drawn on the SDR canvas (P010 decoded on the device,
//!   then a 1:1 layer of a limited- or full-range NV12 scene, ADR-0238)
//!   against `p010_to_rgb8` followed by `CpuSceneCompositor`: max |Δ| ≤ 2
//!   on every NV12 sample (1 from the decode, 1 from the scene canvas).
//!
//! Run with `--nocapture` to see the counts of samples that differ:
//!
//! ```text
//! cargo test -p openrecord-compositor --test d3d11_hdr_parity -- --nocapture
//! ```

#![cfg(windows)]

use std::sync::Arc;

use openrecord_application::ports::compositor::CanvasFormat;
use openrecord_compositor::hdr::{p010_to_rgb8, rgb8_to_p010, HdrOptions};
use openrecord_compositor::{
    CpuSceneCompositor, D3d11Compositor, D3d11HdrConverter, Layer, Rect, Scene,
};
use openrecord_gpu::d3d11::{
    create_p010_texture, dxgi_format, p010_bind_flags, read_p010, read_texture, upload_image,
    AdapterPreference, D3d11Device, PooledTexture,
};
use openrecord_media_core::{
    ColorPrimaries, ColorRange, ColorSpace, ContentLightLevel, HdrMetadata, MasteringDisplay,
    MatrixCoefficients, PixelFormat, Timestamp, TransferFunction, VideoFrame,
};

fn warp() -> Arc<D3d11Device> {
    D3d11Device::create(AdapterPreference::Warp).expect("WARP ships with Windows")
}

const HLG: ColorSpace = ColorSpace {
    transfer: TransferFunction::HlgBt2100,
    ..ColorSpace::BT2020_HDR10
};

/// P010 colour spaces the conversions accept, by name.
fn p010_spaces() -> Vec<(&'static str, ColorSpace)> {
    vec![
        ("HDR10 limited", ColorSpace::BT2020_HDR10),
        (
            "HDR10 full",
            ColorSpace {
                range: ColorRange::Full,
                ..ColorSpace::BT2020_HDR10
            },
        ),
        ("HLG limited", HLG),
        (
            "HLG full",
            ColorSpace {
                range: ColorRange::Full,
                ..HLG
            },
        ),
        ("SDR BT.709 limited", ColorSpace::BT709_SDR),
        (
            "SDR BT.2020 limited",
            ColorSpace {
                primaries: ColorPrimaries::Bt2020,
                matrix: MatrixCoefficients::Bt2020Ncl,
                ..ColorSpace::BT709_SDR
            },
        ),
        (
            "SDR BT.601 full",
            ColorSpace {
                matrix: MatrixCoefficients::Bt601,
                range: ColorRange::Full,
                ..ColorSpace::BT709_SDR
            },
        ),
    ]
}

fn hash(x: u32, y: u32, salt: u32) -> u32 {
    let mut h = x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77) ^ salt;
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h
}

/// A P010 frame of `space` whose samples are hashed 10-bit codes: every
/// code, in range or not, appears.
fn hashed_p010(width: u32, height: u32, space: ColorSpace) -> VideoFrame {
    let stride = width * 2;
    let mut data = Vec::with_capacity((stride * (height + height / 2)) as usize);
    for y in 0..height + height / 2 {
        for x in 0..width {
            let code = u16::try_from(hash(x, y, 7) % 1024).unwrap();
            data.extend_from_slice(&(code << 6).to_le_bytes());
        }
    }
    VideoFrame::Cpu {
        format: PixelFormat::P010,
        width,
        height,
        stride,
        data: Arc::from(data.into_boxed_slice()),
        color_space: space,
        pts: Timestamp::new(1, 60),
    }
}

/// An 8-bit frame: hashed pixels in the left half, a gray ramp in the
/// right half, every 2×2 block of the ramp one value.
fn pattern(width: u32, height: u32, format: PixelFormat, space: ColorSpace) -> VideoFrame {
    let mut data = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let [r, g, b] = if x < width / 2 {
                let h = hash(x, y, 3);
                [h, h >> 8, h >> 16].map(|c| u8::try_from(c & 0xFF).unwrap())
            } else {
                let level = u8::try_from(((x / 2) * 2 * 255 / width.max(1)) % 256).unwrap();
                [level; 3]
            };
            let bytes = if format == PixelFormat::Bgra8 {
                [b, g, r, 255]
            } else {
                [r, g, b, 255]
            };
            data.extend_from_slice(&bytes);
        }
    }
    VideoFrame::Cpu {
        format,
        width,
        height,
        stride: width * 4,
        data: Arc::from(data.into_boxed_slice()),
        color_space: space,
        pts: Timestamp::new(1, 60),
    }
}

fn cpu_bytes(frame: &VideoFrame) -> &[u8] {
    let VideoFrame::Cpu { data, .. } = frame else {
        unreachable!("CPU frames only")
    };
    data
}

/// A BGRA8 or RGBA8 texture the GPU can render into and read.
fn rgb8_target(
    device: &D3d11Device,
    width: u32,
    height: u32,
    format: PixelFormat,
) -> PooledTexture {
    let texture = device
        .create_texture(
            width,
            height,
            dxgi_format(format).unwrap(),
            p010_bind_flags(),
            0,
        )
        .unwrap();
    PooledTexture::standalone(device, texture).unwrap()
}

#[test]
fn decoding_on_warp_matches_the_cpu() {
    let device = warp();
    let converter = D3d11HdrConverter::new(Arc::clone(&device), HdrOptions::default())
        .expect("WARP runs the P010 passes");
    for (name, space) in p010_spaces() {
        for (width, height, format) in [(64, 48, PixelFormat::Bgra8), (130, 34, PixelFormat::Rgba8)]
        {
            let frame = hashed_p010(width, height, space);
            let expected = p010_to_rgb8(&frame, format, HdrOptions::default()).unwrap();

            let source = {
                let texture = create_p010_texture(
                    &device,
                    width,
                    height,
                    Some((cpu_bytes(&frame), width * 2)),
                )
                .unwrap();
                PooledTexture::standalone(&device, texture).unwrap()
            };
            let output = rgb8_target(&device, width, height, format);
            converter.decode(&source, space, &output).unwrap();
            let image = read_texture(&device.lock_context(), output.texture()).unwrap();

            let (mut differing, mut worst) = (0_usize, 0_u8);
            for y in 0..height {
                let gpu = image.row(y);
                let row = (y * width * 4) as usize;
                let cpu = &cpu_bytes(&expected)[row..row + (width * 4) as usize];
                for (a, b) in gpu.iter().zip(cpu) {
                    let difference = a.abs_diff(*b);
                    worst = worst.max(difference);
                    differing += usize::from(difference != 0);
                }
            }
            println!(
                "decode {name} {width}x{height} {format:?}: {differing} of {} channels differ, \
                 max {worst}",
                width * height * 4
            );
            assert!(worst <= 1, "decode {name}: max |Δ| {worst}");
        }
    }
}

#[test]
fn encoding_on_warp_matches_the_cpu() {
    let device = warp();
    let converter = D3d11HdrConverter::new(Arc::clone(&device), HdrOptions::default())
        .expect("WARP runs the P010 passes");
    let bt709_video = ColorSpace {
        primaries: ColorPrimaries::Bt709,
        transfer: TransferFunction::Bt709,
        matrix: MatrixCoefficients::Identity,
        range: ColorRange::Full,
    };
    for (name, target) in p010_spaces() {
        for (input, width, height, format) in [
            (ColorSpace::SRGB, 64, 48, PixelFormat::Bgra8),
            (bt709_video, 130, 34, PixelFormat::Rgba8),
        ] {
            let frame = pattern(width, height, format, input);
            let expected = rgb8_to_p010(&frame, target, HdrOptions::default()).unwrap();
            let VideoFrame::Cpu { data, .. } = &frame else {
                unreachable!()
            };
            let source = upload_image(
                &device.lock_context(),
                width,
                height,
                format,
                data,
                width * 4,
            )
            .unwrap();
            let output = {
                let texture = create_p010_texture(&device, width, height, None).unwrap();
                PooledTexture::standalone(&device, texture).unwrap()
            };
            converter.encode(&source, input, &output, target).unwrap();
            let image = read_p010(&device.lock_context(), output.texture()).unwrap();

            let expected = cpu_bytes(&expected);
            let cpu = |at: usize| u16::from_le_bytes([expected[at], expected[at + 1]]) >> 6;
            let (mut differing, mut worst) = (0_usize, 0_u16);
            let mut compare = |gpu: u16, cpu: u16| {
                let difference = gpu.abs_diff(cpu);
                worst = worst.max(difference);
                differing += usize::from(difference != 0);
            };
            for y in 0..height {
                for x in 0..width {
                    compare(image.luma(x, y), cpu(((y * width + x) * 2) as usize));
                }
            }
            let chroma_start = (width * height * 2) as usize;
            for y in 0..height / 2 {
                for x in 0..width / 2 {
                    let at = chroma_start + ((y * width + x * 2) * 2) as usize;
                    let [cb, cr] = image.chroma(x, y);
                    compare(cb, cpu(at));
                    compare(cr, cpu(at + 2));
                }
            }
            println!(
                "encode {name} from {:?} {width}x{height} {format:?}: {differing} of {} samples \
                 differ, max {worst}",
                input.transfer,
                width * height * 3 / 2
            );
            assert!(worst <= 1, "encode {name}: max |Δ| {worst}");
        }
    }
}

#[test]
fn mismatched_textures_are_refused() {
    let device = warp();
    let converter = D3d11HdrConverter::new(Arc::clone(&device), HdrOptions::default()).unwrap();
    let p010 =
        PooledTexture::standalone(&device, create_p010_texture(&device, 16, 16, None).unwrap())
            .unwrap();
    // Wrong size.
    let small = rgb8_target(&device, 8, 8, PixelFormat::Bgra8);
    assert!(converter
        .decode(&p010, ColorSpace::BT2020_HDR10, &small)
        .is_err());
    // Swapped roles: an 8-bit texture is not P010.
    let rgb = rgb8_target(&device, 16, 16, PixelFormat::Bgra8);
    assert!(converter
        .decode(&rgb, ColorSpace::BT2020_HDR10, &p010)
        .is_err());
    // A colour space P010 cannot hold.
    let rgb_space = ColorSpace {
        matrix: MatrixCoefficients::Identity,
        ..ColorSpace::BT2020_HDR10
    };
    assert!(converter.decode(&p010, rgb_space, &rgb).is_err());
    // Odd sizes have no P010 texture.
    assert!(create_p010_texture(&device, 15, 16, None).is_err());
    // A texture of another device.
    let other = warp();
    let foreign =
        PooledTexture::standalone(&other, create_p010_texture(&other, 16, 16, None).unwrap())
            .unwrap();
    assert!(converter
        .decode(&foreign, ColorSpace::BT2020_HDR10, &rgb)
        .is_err());
}

/// Y, Cb and Cr planes of an NV12 frame, CPU or `"d3d11"`.
fn nv12_planes(device: &D3d11Device, frame: &VideoFrame) -> [Vec<u8>; 3] {
    let (width, height) = frame.size();
    let (width, height) = (width as usize, height as usize);
    let (luma, chroma): (Vec<u8>, Vec<u8>) = match frame {
        VideoFrame::Cpu { data, .. } => (
            data[..width * height].to_vec(),
            data[width * height..width * height * 3 / 2].to_vec(),
        ),
        VideoFrame::Gpu { handle, .. } => {
            let texture = PooledTexture::from_handle(handle, device).unwrap();
            let image = read_texture(&device.lock_context(), texture.texture()).unwrap();
            let rows = u32::try_from(height).unwrap();
            (
                (0..rows).flat_map(|y| image.row(y).to_vec()).collect(),
                (rows..rows + rows / 2)
                    .flat_map(|y| image.row(y).to_vec())
                    .collect(),
            )
        }
    };
    [
        luma,
        chroma.iter().step_by(2).copied().collect(),
        chroma.iter().skip(1).step_by(2).copied().collect(),
    ]
}

#[test]
fn an_hdr_source_on_the_sdr_canvas_matches_the_cpu_path() {
    let device = warp();
    // The tone mapping takes its source peak from the stream's metadata:
    // MaxCLL 600 cd/m² within a 1000 cd/m² mastering display.
    let metadata = HdrMetadata {
        mastering_display: Some(
            MasteringDisplay::from_nits(ColorPrimaries::DisplayP3, 1000.0, 0.0001).unwrap(),
        ),
        content_light: Some(ContentLightLevel::new(600, 180).unwrap()),
    };
    let options = HdrOptions::default().with_metadata(&metadata);
    let converter = D3d11HdrConverter::new(Arc::clone(&device), options).unwrap();
    let (width, height) = (64, 48);
    let scene = Scene {
        background: [10, 20, 30],
        layers: vec![Layer::new(0, Rect::new(32.0, 24.0, 64.0, 48.0))],
    };
    let pts = Timestamp::new(1, 60);
    for (name, space) in [("HDR10", ColorSpace::BT2020_HDR10), ("HLG", HLG)] {
        let frame = hashed_p010(width, height, space);
        let decoded = p010_to_rgb8(&frame, PixelFormat::Bgra8, options).unwrap();

        let source = PooledTexture::standalone(
            &device,
            create_p010_texture(&device, width, height, Some((cpu_bytes(&frame), width * 2)))
                .unwrap(),
        )
        .unwrap();
        let output = rgb8_target(&device, width, height, PixelFormat::Bgra8);
        converter.decode(&source, space, &output).unwrap();
        let VideoFrame::Cpu {
            color_space: sdr, ..
        } = &decoded
        else {
            unreachable!("CPU frames only")
        };
        let on_device = VideoFrame::Gpu {
            format: PixelFormat::Bgra8,
            width,
            height,
            handle: output.into_handle(),
            color_space: *sdr,
            pts,
        };

        for range in [ColorRange::Limited, ColorRange::Full] {
            let canvas = CanvasFormat {
                width: 128,
                height: 96,
                pixel_format: PixelFormat::Nv12,
                color_space: ColorSpace {
                    range,
                    ..ColorSpace::BT709_SDR
                },
            };
            let expected = nv12_planes(
                &device,
                &CpuSceneCompositor::new(canvas)
                    .unwrap()
                    .compose(&scene, std::slice::from_ref(&decoded), pts)
                    .unwrap(),
            );
            let got = nv12_planes(
                &device,
                &D3d11Compositor::new(Arc::clone(&device), canvas)
                    .unwrap()
                    .compose(&scene, std::slice::from_ref(&on_device), pts)
                    .unwrap(),
            );
            let (mut differing, mut worst) = (0_usize, 0_u8);
            for (gpu, cpu) in got.iter().zip(&expected) {
                assert_eq!(gpu.len(), cpu.len());
                for (a, b) in gpu.iter().zip(cpu) {
                    worst = worst.max(a.abs_diff(*b));
                    differing += usize::from(a != b);
                }
            }
            println!(
                "{name} on a {range:?} SDR canvas: {differing} of {} samples differ, max {worst}",
                128 * 96 * 3 / 2
            );
            assert!(worst <= 2, "{name} {range:?}: max |Δ| {worst}");
        }
    }
}

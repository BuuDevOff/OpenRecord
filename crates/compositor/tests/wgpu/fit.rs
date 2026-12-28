//! `FrameConverter::convert`, bit-exact with the CPU converter.

use openrecord_application::ports::compositor::{CanvasFormat, CompositorError, FrameConverter};
use openrecord_compositor::{CpuConverter, WgpuCompositor};
use openrecord_media_core::{
    ColorRange, FrameStorage, MatrixCoefficients, PixelFormat, VideoFrame,
};

use crate::common::{bytes, canvas, compositor, devices, gradient, hash, image, name, padded_rgba};

/// `format` with another pixel format, matrix or range.
fn with(
    mut format: CanvasFormat,
    pixels: PixelFormat,
    matrix: MatrixCoefficients,
    range: ColorRange,
) -> CanvasFormat {
    format.pixel_format = pixels;
    format.color_space.matrix = matrix;
    format.color_space.range = range;
    format
}

#[test]
fn a_fit_is_bit_exact_with_the_cpu_converter() {
    use ColorRange::{Full, Limited};
    use MatrixCoefficients::{Bt601, Bt709};
    use PixelFormat::{Nv12, I420};

    let large = image(3440, 1440, hash);
    let full_hd = image(1920, 1080, hash);
    let hd = image(1280, 720, hash);
    let portrait = image(1080, 1920, gradient(1080, 1920));
    let odd = image(1001, 777, hash);
    let rgba = padded_rgba(&full_hd);
    let cases: [(&str, &VideoFrame, CanvasFormat); 16] = [
        ("3440x1440", &large, canvas(640, 360)),
        ("3440x1440", &large, canvas(1280, 720)),
        ("3440x1440", &large, canvas(1920, 1080)),
        ("1920x1080", &full_hd, canvas(640, 360)),
        ("1920x1080", &full_hd, canvas(1280, 720)),
        ("1920x1080", &full_hd, canvas(1920, 1080)),
        ("1280x720, enlarged", &hd, canvas(1920, 1080)),
        ("1080x1920, pillars", &portrait, canvas(1280, 720)),
        ("1001x777", &odd, canvas(640, 360)),
        // Rows that do not fill their last word, in luma and in chroma.
        ("1001x777", &odd, canvas(642, 362)),
        (
            "1001x777",
            &odd,
            with(canvas(642, 362), I420, Bt709, Limited),
        ),
        (
            "1001x777",
            &odd,
            with(canvas(644, 362), I420, Bt709, Limited),
        ),
        (
            "1920x1080",
            &full_hd,
            with(canvas(1280, 720), I420, Bt709, Limited),
        ),
        ("RGBA", &rgba, with(canvas(1280, 720), Nv12, Bt601, Limited)),
        ("RGBA", &rgba, with(canvas(640, 360), Nv12, Bt709, Full)),
        ("RGBA", &rgba, with(canvas(640, 360), I420, Bt601, Full)),
    ];
    let expected: Vec<VideoFrame> = cases
        .iter()
        .map(|(_, source, format)| {
            let mut reference = CpuConverter::new(*format).expect("reference");
            reference.convert(source).expect("converted")
        })
        .collect();
    for device in devices() {
        for ((label, source, format), want) in cases.iter().zip(&expected) {
            let mut compositor = compositor(&device, *format);
            assert_eq!(
                FrameConverter::output_storage(&compositor),
                FrameStorage::Cpu
            );
            // Twice: the second frame reuses every buffer.
            for _ in 0..2 {
                let got = compositor.convert(source).expect("converted");
                assert_eq!(got.pts(), source.pts());
                assert_eq!(got.size(), (format.width, format.height));
                assert_eq!(got.format(), format.pixel_format);
                assert!(
                    bytes(&got) == bytes(want),
                    "{}: {label} to {format:?} differs",
                    name(&device)
                );
            }
        }
        println!("{}: {} fits bit-exact", name(&device), cases.len());
    }
}

#[test]
fn what_cannot_be_drawn_is_refused_and_the_next_frame_is_drawn() {
    for device in devices() {
        for bad in [canvas(641, 360), canvas(0, 0), canvas(65_536, 65_536)] {
            assert!(matches!(
                WgpuCompositor::new(device.clone(), bad),
                Err(CompositorError::Unsupported(_))
            ));
        }
        let mut compositor = compositor(&device, canvas(64, 36));
        // Wider than any texture.
        assert!(compositor.convert(&image(20_000, 1, hash)).is_err());
        let nv12 = compositor.convert(&image(8, 8, hash)).expect("converted");
        assert!(matches!(
            compositor.convert(&nv12),
            Err(CompositorError::Unsupported(_))
        ));
        compositor.convert(&image(8, 8, hash)).expect("converted");
        device.trim();
        device.removed_reason().expect("the device works");
    }
}

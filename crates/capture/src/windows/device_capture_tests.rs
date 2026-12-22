//! The Media Foundation device capture without a device: synthetic
//! buffers laid out as a camera's `IMFSample` hands them (NV12 rows with
//! a padded pitch, RGB32 stored bottom-up) become BGRA frames, and the
//! errors of an unplugged or held device become port errors.

use windows::Win32::Foundation::{ERROR_DEVICE_REMOVED, E_ACCESSDENIED, E_FAIL};
use windows::Win32::Media::MediaFoundation::{
    MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED, MF_E_VIDEO_RECORDING_DEVICE_PREEMPTED,
};

use openrecord_media_core::hdr::{HdrOptions, P010ToBgra};

use super::*;
use crate::video_file::yuv::YuvMatrix;
use crate::video_file::Output;

fn area(width: u32, height: u32) -> Area {
    Area {
        x: 0,
        y: 0,
        width,
        height,
    }
}

fn pixels(frame: &VideoFrame) -> (u32, u32, Vec<u8>, i64) {
    match frame {
        VideoFrame::Cpu {
            format,
            width,
            height,
            stride,
            data,
            pts,
            ..
        } => {
            assert_eq!(*format, PixelFormat::Bgra8);
            assert_eq!(*stride, width * 4);
            (*width, *height, data.to_vec(), pts.as_nanos().unwrap())
        }
        VideoFrame::Gpu { .. } => panic!("a device frame must be on the CPU"),
    }
}

#[test]
fn an_nv12_sample_with_a_padded_pitch_becomes_bgra() {
    // 4 × 2 NV12 as a camera hands it: luma rows of 8 bytes (4 used),
    // then one chroma row of 8 bytes. Left half black, right half white,
    // no colour, limited range.
    let mut bytes = vec![0_u8; 8 * 2 + 8];
    for row in 0..2 {
        bytes[row * 8..row * 8 + 4].copy_from_slice(&[16, 16, 235, 235]);
    }
    bytes[16..20].copy_from_slice(&[128, 128, 128, 128]);
    let geometry = Geometry {
        output: Output::Nv12,
        coded: (4, 2),
        area: area(4, 2),
        matrix: YuvMatrix::Bt601,
        full_range: false,
        ten_bit: None,
    };
    let frame = frame_of(&bytes, &geometry, 333_667).unwrap();
    let (width, height, data, pts) = pixels(&frame);
    assert_eq!((width, height), (4, 2));
    assert_eq!(pts, 33_366_700, "100 ns units become nanoseconds");
    for row in data.as_chunks::<16>().0 {
        assert_eq!(&row[..8], &[0, 0, 0, 255, 0, 0, 0, 255]);
        assert_eq!(&row[8..], &[255, 255, 255, 255, 255, 255, 255, 255]);
    }
}

#[test]
fn an_hdr10_sample_is_tone_mapped_to_sdr() {
    // 4 × 2 P010 as a capture card hands it: luma rows of 12 bytes (8
    // used), then one chroma row. Left half black, right half the 1000
    // cd/m² peak assumed when the card states none, no colour.
    let sample = |code: u16| (code << 6).to_le_bytes();
    let mut bytes = Vec::new();
    for _ in 0..2 {
        for code in [64, 64, 723, 723] {
            bytes.extend_from_slice(&sample(code));
        }
        bytes.extend_from_slice(&[0; 4]);
    }
    for _ in 0..4 {
        bytes.extend_from_slice(&sample(512));
    }
    bytes.extend_from_slice(&[0; 4]);
    let geometry = Geometry {
        output: Output::P010,
        coded: (4, 2),
        area: area(4, 2),
        matrix: YuvMatrix::Bt709,
        full_range: false,
        ten_bit: Some(std::sync::Arc::new(
            P010ToBgra::new(ColorSpace::BT2020_HDR10, HdrOptions::default()).unwrap(),
        )),
    };
    let (width, height, data, _) = pixels(&frame_of(&bytes, &geometry, 0).unwrap());
    assert_eq!((width, height), (4, 2));
    for row in data.as_chunks::<16>().0 {
        assert_eq!(&row[..8], &[0, 0, 0, 255, 0, 0, 0, 255]);
        assert!(row[8..].iter().all(|&c| c >= 254), "{row:?}");
    }
    // Short of its chroma row: no frame rather than a wrong one.
    assert!(frame_of(&bytes[..20], &geometry, 0).is_none());
}

#[test]
fn an_rgb32_sample_stored_bottom_up_is_turned_upright_and_opaque() {
    // 2 × 2 BGRX, the bottom row first in memory.
    let bytes = [
        1, 2, 3, 0, 4, 5, 6, 0, // bottom row
        7, 8, 9, 0, 10, 11, 12, 0, // top row
    ];
    let geometry = Geometry {
        output: Output::Rgb32 { bottom_up: true },
        coded: (2, 2),
        area: area(2, 2),
        matrix: YuvMatrix::Bt709,
        full_range: false,
        ten_bit: None,
    };
    let (_, _, data, _) = pixels(&frame_of(&bytes, &geometry, 0).unwrap());
    assert_eq!(
        data,
        [7, 8, 9, 255, 10, 11, 12, 255, 1, 2, 3, 255, 4, 5, 6, 255]
    );
}

#[test]
fn a_sample_too_short_for_its_format_gives_no_frame() {
    let geometry = Geometry {
        output: Output::Rgb32 { bottom_up: false },
        coded: (4, 4),
        area: area(4, 4),
        matrix: YuvMatrix::Bt709,
        full_range: false,
        ten_bit: None,
    };
    assert!(frame_of(&[0; 12], &geometry, 0).is_none());
}

#[test]
fn a_negative_sample_time_is_stamped_at_zero() {
    let geometry = Geometry {
        output: Output::Rgb32 { bottom_up: false },
        coded: (1, 1),
        area: area(1, 1),
        matrix: YuvMatrix::Bt709,
        full_range: false,
        ten_bit: None,
    };
    let (_, _, _, pts) = pixels(&frame_of(&[1, 2, 3, 0], &geometry, -5).unwrap());
    assert_eq!(pts, 0);
}

#[test]
fn a_device_held_elsewhere_unplugged_or_refused_maps_to_port_errors() {
    for held in [
        MF_E_VIDEO_RECORDING_DEVICE_PREEMPTED,
        MF_E_HW_MFT_FAILED_START_STREAMING,
        MF_E_VIDEO_DEVICE_LOCKED,
        ERROR_SHARING_VIOLATION.to_hresult(),
    ] {
        assert_eq!(capture_error("x", held), VideoDeviceError::Busy, "{held:?}");
    }
    for gone in [
        MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED,
        ERROR_DEVICE_REMOVED.to_hresult(),
    ] {
        assert_eq!(capture_error("x", gone), VideoDeviceError::NotFound);
    }
    assert_eq!(
        capture_error("x", E_ACCESSDENIED),
        VideoDeviceError::AccessDenied
    );
    assert_eq!(
        capture_error("reading the device", E_FAIL).to_string(),
        "media-foundation failed: reading the device failed with HRESULT 0x80004005"
    );
}

#[test]
fn the_capture_names_its_backend() {
    assert_eq!(
        MediaFoundationVideoCapture::new().backend_id(),
        "media-foundation"
    );
}

#[test]
fn a_read_that_never_returns_is_a_gap_and_does_not_hold_the_stream() {
    // A stalled driver: the first read gives a picture, the second blocks
    // until the test lets it go.
    let (release, stalled) = crossbeam_channel::bounded::<()>(0);
    let mut first = true;
    let reads = Reads::spawn(move || {
        if !std::mem::take(&mut first) {
            let _ = stalled.recv();
        }
        Ok(Some(VideoFrame::Cpu {
            format: PixelFormat::Bgra8,
            width: 1,
            height: 1,
            stride: 4,
            data: std::sync::Arc::from(vec![0_u8; 4].into_boxed_slice()),
            color_space: ColorSpace::SRGB,
            pts: Timestamp::from_nanos(0),
        }))
    })
    .unwrap();
    let picture = reads.next(Duration::from_secs(30)).unwrap();
    assert!(picture.is_some());
    assert!(reads.next(Duration::from_millis(20)).unwrap().is_none());
    // Closing does not wait for the stuck read either.
    reads.settle(Duration::from_millis(20));
    drop(release);
    assert!(reads.next(Duration::from_secs(30)).unwrap().is_some());
}

#[test]
fn a_failed_read_ends_the_stream() {
    let reads = Reads::spawn(|| Err(VideoDeviceError::NotFound)).unwrap();
    let wait = Duration::from_secs(30);
    assert_eq!(reads.next(wait).err(), Some(VideoDeviceError::NotFound));
    assert!(matches!(
        reads.next(wait),
        Err(VideoDeviceError::Backend { .. })
    ));
}

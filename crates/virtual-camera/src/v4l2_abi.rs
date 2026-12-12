//! The part of the Video4Linux2 ABI the loopback writer needs.
//!
//! Plain `#[repr(C)]` mirrors of `include/uapi/linux/videodev2.h` and the
//! ioctl request numbers, kept OS-neutral so that their sizes and values
//! are tested on every platform. Request numbers follow the asm-generic
//! `_IOC` encoding used by x86, x86_64, arm, aarch64 and riscv (not by
//! powerpc, mips or sparc).
//!
//! Source: <https://raw.githubusercontent.com/torvalds/linux/master/include/uapi/linux/videodev2.h>
//! and <https://docs.kernel.org/userspace-api/media/v4l/dev-output.html>.

/// `struct v4l2_capability`, 104 bytes.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Capability {
    /// Driver name, NUL-terminated.
    pub driver: [u8; 16],
    /// Device name, NUL-terminated.
    pub card: [u8; 32],
    /// Bus location, NUL-terminated.
    pub bus_info: [u8; 32],
    /// Driver version.
    pub version: u32,
    /// Capabilities of the physical device.
    pub capabilities: u32,
    /// Capabilities of this device node, valid with `CAP_DEVICE_CAPS`.
    pub device_caps: u32,
    /// Reserved, zero.
    pub reserved: [u32; 3],
}

impl Capability {
    /// The driver name up to its NUL.
    #[must_use]
    pub fn driver_name(&self) -> String {
        let end = self
            .driver
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(self.driver.len());
        String::from_utf8_lossy(&self.driver[..end]).into_owned()
    }

    /// Capabilities of this node: `device_caps` when announced, else
    /// `capabilities`.
    #[must_use]
    pub fn node_caps(&self) -> u32 {
        if self.capabilities & CAP_DEVICE_CAPS != 0 {
            self.device_caps
        } else {
            self.capabilities
        }
    }
}

/// `struct v4l2_pix_format`, 48 bytes.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PixFormat {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// FOURCC of the pixel format.
    pub pixelformat: u32,
    /// Field order, `FIELD_NONE` for progressive.
    pub field: u32,
    /// Bytes per row.
    pub bytesperline: u32,
    /// Bytes per frame.
    pub sizeimage: u32,
    /// Colour space.
    pub colorspace: u32,
    /// Private, zero.
    pub priv_: u32,
    /// Flags, zero.
    pub flags: u32,
    /// Y'CbCr encoding (union with the HSV encoding).
    pub ycbcr_enc: u32,
    /// Quantization range.
    pub quantization: u32,
    /// Transfer function.
    pub xfer_func: u32,
}

/// Bytes of the `fmt` union of `struct v4l2_format`.
const FORMAT_UNION_BYTES: usize = 200;
/// Padding between `type` and the union: the union holds pointers
/// (`struct v4l2_window`), so it is 8-byte aligned on 64-bit targets.
#[cfg(target_pointer_width = "64")]
const FORMAT_PADDING: usize = 4;
#[cfg(not(target_pointer_width = "64"))]
const FORMAT_PADDING: usize = 0;

/// `struct v4l2_format` with the union seen as `pix`: 208 bytes on 64-bit
/// targets, 204 on 32-bit ones.
#[repr(C)]
#[cfg_attr(target_pointer_width = "64", repr(align(8)))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Format {
    /// Buffer type, `BUF_TYPE_VIDEO_OUTPUT` here.
    pub type_: u32,
    padding: [u8; FORMAT_PADDING],
    /// The single-planar pixel format.
    pub pix: PixFormat,
    rest: [u8; FORMAT_UNION_BYTES - std::mem::size_of::<PixFormat>()],
}

impl Format {
    /// A format of `type_` holding `pix`, other bytes zero.
    #[must_use]
    pub fn new(type_: u32, pix: PixFormat) -> Self {
        Self {
            type_,
            padding: [0; FORMAT_PADDING],
            pix,
            rest: [0; FORMAT_UNION_BYTES - std::mem::size_of::<PixFormat>()],
        }
    }
}

/// `v4l2_fourcc(a, b, c, d)`.
#[must_use]
pub const fn fourcc(code: [u8; 4]) -> u32 {
    u32::from_le_bytes(code)
}

/// `V4L2_PIX_FMT_YUYV`: 4:2:2 packed Y0 Cb Y1 Cr.
pub const PIX_FMT_YUYV: u32 = fourcc(*b"YUYV");
/// `V4L2_BUF_TYPE_VIDEO_OUTPUT`.
pub const BUF_TYPE_VIDEO_OUTPUT: u32 = 2;
/// `V4L2_FIELD_NONE`: progressive.
pub const FIELD_NONE: u32 = 1;
/// `V4L2_COLORSPACE_REC709`.
pub const COLORSPACE_REC709: u32 = 3;
/// `V4L2_YCBCR_ENC_709`.
pub const YCBCR_ENC_709: u32 = 2;
/// `V4L2_QUANTIZATION_LIM_RANGE`.
pub const QUANTIZATION_LIM_RANGE: u32 = 2;
/// `V4L2_XFER_FUNC_709`.
pub const XFER_FUNC_709: u32 = 1;

/// `V4L2_CAP_VIDEO_OUTPUT`.
pub const CAP_VIDEO_OUTPUT: u32 = 0x0000_0002;
/// `V4L2_CAP_READWRITE`: `write()` is supported.
pub const CAP_READWRITE: u32 = 0x0100_0000;
/// `V4L2_CAP_DEVICE_CAPS`: `device_caps` is valid.
pub const CAP_DEVICE_CAPS: u32 = 0x8000_0000;

/// Driver name v4l2loopback reports in `VIDIOC_QUERYCAP`.
pub const LOOPBACK_DRIVER: &str = "v4l2 loopback";

const IOC_WRITE: u32 = 1;
const IOC_READ: u32 = 2;

/// `_IOC(dir, type, nr, size)` in the asm-generic encoding.
const fn ioc(dir: u32, kind: u8, nr: u8, size: usize) -> u32 {
    // Sizes are at most 14 bits; the structs here are far smaller.
    #[allow(clippy::cast_possible_truncation)]
    let size = (size as u32) & 0x3FFF;
    (dir << 30) | (size << 16) | ((kind as u32) << 8) | nr as u32
}

/// `VIDIOC_QUERYCAP = _IOR('V', 0, struct v4l2_capability)`.
pub const VIDIOC_QUERYCAP: u32 = ioc(IOC_READ, b'V', 0, std::mem::size_of::<Capability>());
/// `VIDIOC_G_FMT = _IOWR('V', 4, struct v4l2_format)`.
pub const VIDIOC_G_FMT: u32 = ioc(IOC_READ | IOC_WRITE, b'V', 4, std::mem::size_of::<Format>());
/// `VIDIOC_S_FMT = _IOWR('V', 5, struct v4l2_format)`.
pub const VIDIOC_S_FMT: u32 = ioc(IOC_READ | IOC_WRITE, b'V', 5, std::mem::size_of::<Format>());

/// The output format for `width`x`height` YUYV, BT.709 limited range.
#[must_use]
pub fn yuyv_output_format(width: u32, height: u32) -> Format {
    let bytesperline = width.saturating_mul(2);
    Format::new(
        BUF_TYPE_VIDEO_OUTPUT,
        PixFormat {
            width,
            height,
            pixelformat: PIX_FMT_YUYV,
            field: FIELD_NONE,
            bytesperline,
            sizeimage: bytesperline.saturating_mul(height),
            colorspace: COLORSPACE_REC709,
            ycbcr_enc: YCBCR_ENC_709,
            quantization: QUANTIZATION_LIM_RANGE,
            xfer_func: XFER_FUNC_709,
            ..PixFormat::default()
        },
    )
}

#[cfg(test)]
mod tests {
    use std::mem::{align_of, size_of};

    use super::*;

    #[test]
    fn struct_sizes_match_the_kernel() {
        assert_eq!(size_of::<Capability>(), 104);
        assert_eq!(size_of::<PixFormat>(), 48);
        #[cfg(target_pointer_width = "64")]
        {
            assert_eq!(size_of::<Format>(), 208);
            assert_eq!(align_of::<Format>(), 8);
            assert_eq!(std::mem::offset_of!(Format, pix), 8);
        }
        #[cfg(target_pointer_width = "32")]
        assert_eq!(size_of::<Format>(), 204);
    }

    #[test]
    #[cfg(target_pointer_width = "64")]
    fn request_numbers_match_the_kernel_on_64_bit() {
        assert_eq!(VIDIOC_QUERYCAP, 0x8068_5600);
        assert_eq!(VIDIOC_G_FMT, 0xC0D0_5604);
        assert_eq!(VIDIOC_S_FMT, 0xC0D0_5605);
    }

    #[test]
    fn codes_and_formats() {
        assert_eq!(PIX_FMT_YUYV, 0x5659_5559);
        let format = yuyv_output_format(1280, 720);
        assert_eq!(format.type_, BUF_TYPE_VIDEO_OUTPUT);
        assert_eq!(format.pix.bytesperline, 2560);
        assert_eq!(format.pix.sizeimage, 2560 * 720);
        assert_eq!(format.pix.field, FIELD_NONE);
        assert!(format.rest.iter().all(|&b| b == 0));
    }

    #[test]
    fn capabilities_prefer_the_node_caps() {
        let mut cap = Capability::default();
        cap.driver[..13].copy_from_slice(LOOPBACK_DRIVER.as_bytes());
        assert_eq!(cap.driver_name(), LOOPBACK_DRIVER);
        cap.capabilities = CAP_VIDEO_OUTPUT | CAP_READWRITE;
        assert_eq!(cap.node_caps(), CAP_VIDEO_OUTPUT | CAP_READWRITE);
        cap.capabilities |= CAP_DEVICE_CAPS;
        cap.device_caps = CAP_READWRITE;
        assert_eq!(cap.node_caps(), CAP_READWRITE);
    }
}

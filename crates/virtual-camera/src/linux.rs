//! The Linux system calls behind [`crate::loopback`]: open, `ioctl` and
//! `write()` on a v4l2loopback node.
//!
//! Only the two `ioctl` calls need `unsafe`. This module is first compiled
//! by CI: the development machine this was written on has only the Windows
//! target installed.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::os::fd::AsRawFd;
use std::path::Path;

use crate::loopback::{DeviceOpener, LoopbackCamera, OutputDevice};
use crate::v4l2_abi::{Capability, Format, VIDIOC_QUERYCAP, VIDIOC_S_FMT};

/// The Linux virtual camera: v4l2loopback devices found under `/sys`.
pub type LinuxVirtualCamera = LoopbackCamera<V4l2Opener>;

/// The camera scanning the real `/sys`.
#[must_use]
pub fn linux_virtual_camera() -> LinuxVirtualCamera {
    LoopbackCamera::new("/sys", V4l2Opener)
}

/// Opens device nodes for reading and writing (close-on-exec, as std
/// always does).
#[derive(Debug, Default, Clone, Copy)]
pub struct V4l2Opener;

/// An open v4l2loopback node.
#[derive(Debug)]
pub struct V4l2Device {
    file: File,
}

impl DeviceOpener for V4l2Opener {
    type Device = V4l2Device;

    fn open(&self, node: &Path) -> io::Result<V4l2Device> {
        let file = OpenOptions::new().read(true).write(true).open(node)?;
        Ok(V4l2Device { file })
    }
}

/// The request number in the type `ioctl` takes: `c_ulong` on glibc,
/// `c_int` on musl.
#[allow(
    clippy::cast_lossless,
    clippy::cast_possible_wrap,
    clippy::cast_possible_truncation
)]
fn request(number: u32) -> libc::Ioctl {
    number as libc::Ioctl
}

fn check(result: libc::c_int) -> io::Result<()> {
    if result == -1 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

impl OutputDevice for V4l2Device {
    fn query_capability(&mut self) -> io::Result<Capability> {
        let mut capability = Capability::default();
        // SAFETY: the descriptor is open for the lifetime of `self.file`;
        // VIDIOC_QUERYCAP writes one `struct v4l2_capability`, which
        // `Capability` mirrors exactly (104 bytes, checked by the v4l2_abi
        // tests), into the live local passed by pointer.
        let result = unsafe {
            libc::ioctl(
                self.file.as_raw_fd(),
                request(VIDIOC_QUERYCAP),
                std::ptr::from_mut(&mut capability).cast::<libc::c_void>(),
            )
        };
        check(result)?;
        Ok(capability)
    }

    fn set_format(&mut self, format: &mut Format) -> io::Result<()> {
        // SAFETY: the descriptor is open for the lifetime of `self.file`;
        // VIDIOC_S_FMT reads and writes one `struct v4l2_format`, which
        // `Format` mirrors exactly (208 bytes on 64-bit targets, checked by
        // the v4l2_abi tests), through the exclusive reference.
        let result = unsafe {
            libc::ioctl(
                self.file.as_raw_fd(),
                request(VIDIOC_S_FMT),
                std::ptr::from_mut(format).cast::<libc::c_void>(),
            )
        };
        check(result)
    }

    fn write_frame(&mut self, frame: &[u8]) -> io::Result<()> {
        self.file.write_all(frame)
    }
}

//! The requests to the kernel's video devices (`linux/videodev2.h`) this
//! backend makes. The layouts and numbers are those of 64-bit systems,
//! which are all Open Record is built for; the tests hold them to the
//! values the C header gives.

#![allow(unsafe_code)]

use std::ffi::c_ulong;
use std::fs::{File, OpenOptions};
use std::io::{self, ErrorKind};
use std::os::fd::AsRawFd as _;
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::Path;
use std::time::Duration;

/// `V4L2_BUF_TYPE_VIDEO_CAPTURE`.
const VIDEO_CAPTURE: u32 = 1;
/// `V4L2_MEMORY_MMAP`.
const MEMORY_MMAP: u32 = 1;
const CAP_VIDEO_CAPTURE: u32 = 0x0000_0001;
const CAP_STREAMING: u32 = 0x0400_0000;
const CAP_DEVICE_CAPS: u32 = 0x8000_0000;
const CAP_TIMEPERFRAME: u32 = 0x1000;
const BUF_FLAG_ERROR: u32 = 0x40;

/// Requests that write to the device and read from it back.
const QUERYCAP: c_ulong = 0x8068_5600;
const ENUM_FMT: c_ulong = 0xC040_5602;
const G_FMT: c_ulong = 0xC0D0_5604;
const S_FMT: c_ulong = 0xC0D0_5605;
const REQBUFS: c_ulong = 0xC014_5608;
const QUERYBUF: c_ulong = 0xC058_5609;
const QBUF: c_ulong = 0xC058_560F;
const DQBUF: c_ulong = 0xC058_5611;
const STREAMON: c_ulong = 0x4004_5612;
const STREAMOFF: c_ulong = 0x4004_5613;
const G_PARM: c_ulong = 0xC0CC_5615;
const S_PARM: c_ulong = 0xC0CC_5616;
const ENUM_FRAMESIZES: c_ulong = 0xC02C_564A;
const ENUM_FRAMEINTERVALS: c_ulong = 0xC034_564B;

/// A structure of integers alone, for which zeros are a value.
///
/// # Safety
///
/// Every bit pattern must be a valid value of the type, and its size the
/// one its request number holds.
unsafe trait Plain: Sized {
    fn zeroed() -> Self {
        // SAFETY: the trait's promise.
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
struct Capability {
    driver: [u8; 16],
    card: [u8; 32],
    bus_info: [u8; 32],
    version: u32,
    capabilities: u32,
    device_caps: u32,
    reserved: [u32; 3],
}

#[repr(C)]
struct FormatDescription {
    index: u32,
    kind: u32,
    flags: u32,
    description: [u8; 32],
    fourcc: u32,
    mbus_code: u32,
    reserved: [u32; 3],
}

#[repr(C)]
struct FrameSizes {
    index: u32,
    fourcc: u32,
    kind: u32,
    /// The width then the height, or the smallest, the largest and the step
    /// of the width, then of the height.
    values: [[u32; 3]; 2],
    reserved: [u32; 2],
}

#[repr(C)]
struct FrameIntervals {
    index: u32,
    fourcc: u32,
    width: u32,
    height: u32,
    kind: u32,
    /// One fraction, or the shortest, the longest and the step.
    values: [[u32; 2]; 3],
    reserved: [u32; 2],
}

/// `v4l2_pix_format`: the format of a stream of pictures.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct PixelLayout {
    pub width: u32,
    pub height: u32,
    pub fourcc: u32,
    pub field: u32,
    pub bytes_per_line: u32,
    pub size_image: u32,
    pub colorspace: u32,
    pub private: u32,
    pub flags: u32,
    pub ycbcr_encoding: u32,
    pub quantization: u32,
    pub transfer: u32,
}

#[repr(C, align(8))]
struct Format {
    kind: u32,
    // The union that follows holds pointers, which align it.
    align: u32,
    pixels: PixelLayout,
    rest: [u8; 152],
}

#[repr(C)]
struct StreamParameters {
    kind: u32,
    capability: u32,
    capture_mode: u32,
    /// Seconds per frame, as a fraction.
    time_per_frame: [u32; 2],
    rest: [u8; 184],
}

#[repr(C)]
struct RequestBuffers {
    count: u32,
    kind: u32,
    memory: u32,
    capabilities: u32,
    flags: u32,
}

#[repr(C)]
struct Buffer {
    index: u32,
    kind: u32,
    bytes_used: u32,
    flags: u32,
    field: u32,
    seconds: i64,
    microseconds: i64,
    timecode: [u32; 4],
    sequence: u32,
    memory: u32,
    offset: u64,
    length: u32,
    reserved: [u32; 2],
}

// SAFETY: integers and arrays of integers, of the size of their requests
// (see the tests).
unsafe impl Plain for Capability {}
// SAFETY: as above.
unsafe impl Plain for FormatDescription {}
// SAFETY: as above.
unsafe impl Plain for FrameSizes {}
// SAFETY: as above.
unsafe impl Plain for FrameIntervals {}
// SAFETY: as above.
unsafe impl Plain for Format {}
// SAFETY: as above.
unsafe impl Plain for StreamParameters {}
// SAFETY: as above.
unsafe impl Plain for RequestBuffers {}
// SAFETY: as above.
unsafe impl Plain for Buffer {}

/// The values a device offers for something.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Offer<T> {
    /// These ones.
    These(Vec<T>),
    /// Everything from the first to the second, by steps of the third.
    Range(T, T, T),
}

/// An open video device.
#[derive(Debug)]
pub(super) struct Device {
    file: File,
}

impl Device {
    pub(super) fn open(path: &Path) -> io::Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(path)?;
        Ok(Self { file })
    }

    fn request<T: Plain>(&self, request: c_ulong, value: &mut T) -> io::Result<()> {
        loop {
            // SAFETY: an open device, and a structure of the size the
            // request number holds, which the kernel reads and writes
            // during the call only.
            let done = unsafe { libc::ioctl(self.file.as_raw_fd(), request, &raw mut *value) };
            if done >= 0 {
                return Ok(());
            }
            let error = io::Error::last_os_error();
            if error.kind() != ErrorKind::Interrupted {
                return Err(error);
            }
        }
    }

    /// Whether this node streams pictures from a camera or a capture card:
    /// one device has other nodes besides, for its metadata.
    pub(super) fn captures_video(&self) -> io::Result<bool> {
        let mut found = Capability::zeroed();
        self.request(QUERYCAP, &mut found)?;
        let of_node = if found.capabilities & CAP_DEVICE_CAPS == 0 {
            found.capabilities
        } else {
            found.device_caps
        };
        let needed = CAP_VIDEO_CAPTURE | CAP_STREAMING;
        Ok(of_node & needed == needed)
    }

    /// The FOURCC of each format, in the device's order.
    pub(super) fn formats(&self) -> io::Result<Vec<u32>> {
        listed(|index| {
            let mut format = FormatDescription {
                index,
                kind: VIDEO_CAPTURE,
                ..Plain::zeroed()
            };
            self.request(ENUM_FMT, &mut format)?;
            Ok(format.fourcc)
        })
    }

    /// The sizes the device offers in the format `fourcc`.
    pub(super) fn sizes(&self, fourcc: u32) -> io::Result<Offer<(u32, u32)>> {
        let mut range = None;
        let sizes = listed(|index| {
            let mut sizes = FrameSizes {
                index,
                fourcc,
                ..Plain::zeroed()
            };
            self.request(ENUM_FRAMESIZES, &mut sizes)?;
            let [width, height] = sizes.values;
            if sizes.kind != 1 {
                let of = |at: usize| (width[at], height[at]);
                range = Some(Offer::Range(of(0), of(1), of(2)));
                return Err(end());
            }
            Ok((width[0], width[1]))
        })?;
        Ok(range.unwrap_or(Offer::These(sizes)))
    }

    /// The times between two pictures, in seconds as fractions, the device
    /// offers at `size` in the format `fourcc`.
    pub(super) fn intervals(
        &self,
        fourcc: u32,
        (width, height): (u32, u32),
    ) -> io::Result<Offer<(u32, u32)>> {
        let mut range = None;
        let intervals = listed(|index| {
            let mut intervals = FrameIntervals {
                index,
                fourcc,
                width,
                height,
                ..Plain::zeroed()
            };
            self.request(ENUM_FRAMEINTERVALS, &mut intervals)?;
            let [least, most, step] = intervals.values.map(Into::into);
            if intervals.kind != 1 {
                range = Some(Offer::Range(least, most, step));
                return Err(end());
            }
            Ok(least)
        })?;
        Ok(range.unwrap_or(Offer::These(intervals)))
    }

    /// The format the device has now.
    pub(super) fn layout(&self) -> io::Result<PixelLayout> {
        let mut format = Format {
            kind: VIDEO_CAPTURE,
            ..Plain::zeroed()
        };
        self.request(G_FMT, &mut format)?;
        Ok(format.pixels)
    }

    /// Ask for pictures of this format and size, and get what the device
    /// made of it.
    pub(super) fn set_layout(&self, fourcc: u32, size: (u32, u32)) -> io::Result<PixelLayout> {
        let mut format = Format {
            kind: VIDEO_CAPTURE,
            pixels: PixelLayout {
                width: size.0,
                height: size.1,
                fourcc,
                ..PixelLayout::default()
            },
            ..Plain::zeroed()
        };
        self.request(S_FMT, &mut format)?;
        Ok(format.pixels)
    }

    /// The time between two pictures now, in seconds as a fraction.
    pub(super) fn interval(&self) -> io::Result<(u32, u32)> {
        let mut parameters = StreamParameters {
            kind: VIDEO_CAPTURE,
            ..Plain::zeroed()
        };
        self.request(G_PARM, &mut parameters)?;
        Ok(parameters.time_per_frame.into())
    }

    /// Ask for one picture every `interval`. A device without the choice
    /// keeps its own.
    pub(super) fn set_interval(&self, interval: (u32, u32)) -> io::Result<()> {
        let mut parameters = StreamParameters {
            kind: VIDEO_CAPTURE,
            ..Plain::zeroed()
        };
        if self.request(G_PARM, &mut parameters).is_err()
            || parameters.capability & CAP_TIMEPERFRAME == 0
        {
            return Ok(());
        }
        parameters.time_per_frame = interval.into();
        self.request(S_PARM, &mut parameters)
    }

    /// Start the stream, into `count` buffers or as many as the driver
    /// gives.
    pub(super) fn stream(self, count: u32) -> io::Result<Stream> {
        let mut asked = RequestBuffers {
            count,
            kind: VIDEO_CAPTURE,
            memory: MEMORY_MMAP,
            capabilities: 0,
            flags: 0,
        };
        self.request(REQBUFS, &mut asked)?;
        let mut stream = Stream {
            device: self,
            buffers: Vec::new(),
        };
        for index in 0..asked.count {
            let mut buffer = capture_buffer(index);
            stream.device.request(QUERYBUF, &mut buffer)?;
            let mapped = Mapping::new(&stream.device.file, buffer.offset, buffer.length)?;
            stream.buffers.push(mapped);
            stream.device.request(QBUF, &mut buffer)?;
        }
        stream.switch(STREAMON)?;
        Ok(stream)
    }
}

/// The end of a list, as the kernel says it.
fn end() -> io::Error {
    io::Error::from_raw_os_error(libc::EINVAL)
}

/// What `item` gives for 0, 1, 2 and so on, until it says there is no more.
fn listed<T>(mut item: impl FnMut(u32) -> io::Result<T>) -> io::Result<Vec<T>> {
    /// More than any device has: a driver that never ends is not followed.
    const MOST: u32 = 256;
    let mut items = Vec::new();
    for index in 0..MOST {
        match item(index) {
            Ok(item) => items.push(item),
            // ENOTTY: the driver has no such list.
            Err(error) if matches!(error.raw_os_error(), Some(libc::EINVAL | libc::ENOTTY)) => {
                break;
            }
            Err(error) => return Err(error),
        }
    }
    Ok(items)
}

fn capture_buffer(index: u32) -> Buffer {
    Buffer {
        index,
        kind: VIDEO_CAPTURE,
        memory: MEMORY_MMAP,
        ..Plain::zeroed()
    }
}

/// One of the driver's buffers, seen from this process.
#[derive(Debug)]
struct Mapping {
    address: *mut libc::c_void,
    len: usize,
}

// SAFETY: the mapping belongs to the process, not to a thread.
unsafe impl Send for Mapping {}

impl Mapping {
    fn new(file: &File, offset: u64, length: u32) -> io::Result<Self> {
        let len = length as usize;
        let offset = libc::off_t::try_from(offset & u64::from(u32::MAX))
            .map_err(|_| ErrorKind::InvalidData)?;
        // SAFETY: a new shared mapping of the driver's buffer, where the
        // system likes; the driver checks the offset and the length.
        let address = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ,
                libc::MAP_SHARED,
                file.as_raw_fd(),
                offset,
            )
        };
        if address == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        Ok(Self { address, len })
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        // SAFETY: mapped in `new`, unmapped once.
        unsafe { libc::munmap(self.address, self.len) };
    }
}

/// A picture the driver filled, given back to it with [`Stream::give_back`].
#[derive(Debug)]
pub(super) struct Filled {
    index: u32,
    used: usize,
    /// The driver says its content is damaged.
    pub damaged: bool,
    /// When it was taken, on the system's monotonic clock.
    pub at: Duration,
}

/// A running stream. It ends when dropped.
#[derive(Debug)]
pub(super) struct Stream {
    device: Device,
    buffers: Vec<Mapping>,
}

impl Stream {
    fn switch(&self, request: c_ulong) -> io::Result<()> {
        let mut kind = libc::c_int::try_from(VIDEO_CAPTURE).unwrap_or_default();
        // SAFETY: an open device and a request that reads one integer.
        let done = unsafe { libc::ioctl(self.device.file.as_raw_fd(), request, &raw mut kind) };
        if done < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// Wait until a picture is there, or `wait` is over.
    pub(super) fn wait(&self, wait: Duration) -> io::Result<()> {
        let mut asked = libc::pollfd {
            fd: self.device.file.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        let millis = libc::c_int::try_from(wait.as_millis()).unwrap_or(libc::c_int::MAX);
        // SAFETY: one descriptor, alive during the call.
        if unsafe { libc::poll(&raw mut asked, 1, millis) } < 0 {
            let error = io::Error::last_os_error();
            if error.kind() != ErrorKind::Interrupted {
                return Err(error);
            }
        }
        Ok(())
    }

    /// The oldest picture ready, `None` when there is none.
    pub(super) fn take(&self) -> io::Result<Option<Filled>> {
        let mut buffer = capture_buffer(0);
        match self.device.request(DQBUF, &mut buffer) {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::WouldBlock => return Ok(None),
            Err(error) => return Err(error),
        }
        let seconds = Duration::from_secs(buffer.seconds.max(0).cast_unsigned());
        let rest = Duration::from_micros(buffer.microseconds.max(0).cast_unsigned());
        Ok(Some(Filled {
            index: buffer.index,
            used: buffer.bytes_used as usize,
            damaged: buffer.flags & BUF_FLAG_ERROR != 0,
            at: seconds.saturating_add(rest),
        }))
    }

    /// The bytes of `filled`.
    pub(super) fn bytes<'a>(&'a self, filled: &'a Filled) -> &'a [u8] {
        let Some(mapping) = self.buffers.get(filled.index as usize) else {
            return &[];
        };
        // SAFETY: a mapping of `len` bytes that lasts as long as `self`.
        // The driver writes to a buffer only while it holds it: `filled`
        // came from it, and `give_back` takes it away.
        let bytes = unsafe { std::slice::from_raw_parts(mapping.address.cast(), mapping.len) };
        &bytes[..filled.used.min(mapping.len)]
    }

    /// Let the driver fill this buffer again.
    #[allow(clippy::needless_pass_by_value)] // Its bytes are no longer ours.
    pub(super) fn give_back(&self, filled: Filled) -> io::Result<()> {
        self.device.request(QBUF, &mut capture_buffer(filled.index))
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        let _ = self.switch(STREAMOFF);
    }
}

#[cfg(test)]
mod tests {
    use std::mem::{offset_of, size_of};

    use super::*;

    /// The size a request number holds.
    fn size_in(request: c_ulong) -> usize {
        usize::try_from(request >> 16 & 0x3FFF).unwrap()
    }

    /// Sizes and offsets printed by a C program over Debian 12's header.
    #[test]
    fn the_layouts_are_those_of_the_c_header() {
        assert_eq!(size_of::<Capability>(), size_in(QUERYCAP));
        assert_eq!(size_of::<FormatDescription>(), size_in(ENUM_FMT));
        assert_eq!(size_of::<FrameSizes>(), size_in(ENUM_FRAMESIZES));
        assert_eq!(size_of::<FrameIntervals>(), size_in(ENUM_FRAMEINTERVALS));
        assert_eq!(size_of::<Format>(), size_in(S_FMT));
        assert_eq!(size_of::<Format>(), size_in(G_FMT));
        assert_eq!(size_of::<StreamParameters>(), size_in(S_PARM));
        assert_eq!(size_of::<StreamParameters>(), size_in(G_PARM));
        assert_eq!(size_of::<RequestBuffers>(), size_in(REQBUFS));
        for request in [QUERYBUF, QBUF, DQBUF] {
            assert_eq!(size_of::<Buffer>(), size_in(request));
        }
        assert_eq!(size_of::<PixelLayout>(), 48);
        assert_eq!(offset_of!(Format, pixels), 8);
        assert_eq!(offset_of!(FrameSizes, values), 12);
        assert_eq!(offset_of!(FrameIntervals, values), 20);
        assert_eq!(offset_of!(Buffer, seconds), 24);
        assert_eq!(offset_of!(Buffer, sequence), 56);
        assert_eq!(offset_of!(Buffer, memory), 60);
        assert_eq!(offset_of!(Buffer, offset), 64);
        assert_eq!(offset_of!(Buffer, length), 72);
    }

    #[test]
    fn a_list_ends_where_the_kernel_says_so() {
        let three = listed(|index| if index < 3 { Ok(index) } else { Err(end()) });
        assert_eq!(three.unwrap(), [0, 1, 2]);
        let none = listed::<u32>(|_| Err(io::Error::from_raw_os_error(libc::ENOTTY)));
        assert_eq!(none.unwrap(), [] as [u32; 0]);
        let gone = listed::<u32>(|_| Err(io::Error::from_raw_os_error(libc::ENODEV)));
        assert_eq!(gone.unwrap_err().raw_os_error(), Some(libc::ENODEV));
    }

    #[test]
    fn a_file_that_is_no_device_is_refused() {
        let device = Device::open(Path::new("/dev/null")).unwrap();
        assert!(device.captures_video().is_err());
    }
}

//! AV1 through rav1d, the dav1d decoder in Rust (BSD-2-Clause), built
//! without its assembly.
//!
//! rav1d is called as dav1d is, through its C interface, the only one it
//! has; it is linked in as a Rust crate all the same. Every `unsafe` block
//! states why it is sound.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::collections::VecDeque;
use std::mem::MaybeUninit;
use std::ptr::NonNull;

use rav1d::include::dav1d::data::Dav1dData;
use rav1d::include::dav1d::dav1d::{Dav1dContext, Dav1dLogger, Dav1dSettings};
use rav1d::include::dav1d::headers::{
    DAV1D_PIXEL_LAYOUT_I400, DAV1D_PIXEL_LAYOUT_I420, DAV1D_PIXEL_LAYOUT_I444,
};
use rav1d::include::dav1d::picture::Dav1dPicture;
use rav1d::{
    dav1d_close, dav1d_data_create, dav1d_data_unref, dav1d_default_settings, dav1d_flush,
    dav1d_get_picture, dav1d_open, dav1d_picture_unref, dav1d_send_data,
};

use tracing::debug;

use super::super::media::{Colour, Packet};
use super::{Fault, Picture, PictureDecoder, Planes, Surface};

/// Threads one decoder may use.
const MOST_THREADS: usize = 16;

/// Largest picture taken, in pixels: 8K and its room.
const MOST_PIXELS: u32 = 8_192 * 8_192;

/// dav1d's answer when more must be done first: the system's `EAGAIN`.
const AGAIN: i32 = if cfg!(target_os = "macos") { -35 } else { -11 };

/// An open decoder.
pub(super) struct Av1 {
    context: Option<Dav1dContext>,
    /// The sequence header of the container, given before the first packet
    /// of a run.
    header: Vec<u8>,
    fresh: bool,
    ready: VecDeque<Picture>,
}

// SAFETY: a dav1d context may be used from any thread, one at a time; the
// type is not `Sync` and every call takes `&mut self`.
unsafe impl Send for Av1 {}

impl Av1 {
    /// `setup` is the `av1C` record of the track, when it has one.
    pub(super) fn open(setup: &[u8]) -> Option<Self> {
        let mut settings = MaybeUninit::<Dav1dSettings>::uninit();
        // SAFETY: `settings` is room for the structure, which the call
        // writes whole.
        let mut settings = unsafe {
            dav1d_default_settings(NonNull::from(&mut settings).cast());
            settings.assume_init()
        };
        let threads = std::thread::available_parallelism().map_or(4, usize::from);
        settings.n_threads = i32::try_from(threads.clamp(1, MOST_THREADS)).unwrap_or(1);
        settings.frame_size_limit = MOST_PIXELS;
        // One picture at a time, over several threads: the least memory, and
        // a damaged picture can make the other way wait for ever.
        settings.max_frame_delay = 1;
        settings.all_layers = 0;
        // SAFETY: no callback is given, so none is ever called.
        settings.logger = unsafe { Dav1dLogger::new(None, None) };
        let mut context = None;
        // SAFETY: both point at live values; `settings` was filled above.
        let result = unsafe {
            dav1d_open(
                Some(NonNull::from(&mut context)),
                Some((&mut settings).into()),
            )
        };
        (result.0 == 0).then(|| Self {
            context,
            header: setup.get(4..).unwrap_or(&[]).to_vec(),
            fresh: true,
            ready: VecDeque::new(),
        })
    }

    /// Give the decoder `data`, taking the pictures it must be rid of.
    fn give(&mut self, bytes: &[u8], at: i64) -> Result<(), Fault> {
        if bytes.is_empty() {
            return Ok(());
        }
        let mut data = Dav1dData::default();
        // SAFETY: `data` is a live value; what is returned is null or room
        // for as many bytes as asked.
        let room = unsafe { dav1d_data_create(Some((&mut data).into()), bytes.len()) };
        if room.is_null() {
            return Err("no memory for a packet");
        }
        // SAFETY: `room` has `bytes.len()` bytes of its own.
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), room, bytes.len()) };
        data.m.timestamp = at;
        let mut result = Ok(());
        while data.sz > 0 {
            // SAFETY: the context is open and `data` a live value made
            // above, of which the decoder takes what it uses.
            let sent = unsafe { dav1d_send_data(self.context, Some((&mut data).into())) };
            let took = self.collect();
            if sent.0 == 0 {
                result = took.map(|_| ());
                if result.is_ok() {
                    continue;
                }
                break;
            }
            if sent.0 != AGAIN {
                result = Err("a packet that cannot be decoded");
                break;
            }
            if !took? {
                result = Err("a decoder that takes nothing more");
                break;
            }
        }
        // SAFETY: `data` is a live value; nothing is left in it or what is
        // left is let go.
        unsafe { dav1d_data_unref(Some((&mut data).into())) };
        result
    }

    /// Take the pictures that are ready; whether there was one.
    fn collect(&mut self) -> Result<bool, Fault> {
        let mut any = false;
        loop {
            let mut picture = Dav1dPicture::default();
            // SAFETY: the context is open and `picture` a live value.
            let result = unsafe { dav1d_get_picture(self.context, Some((&mut picture).into())) };
            match result.0 {
                0 => {
                    any = true;
                    self.ready.push_back(picture_of(Held(picture)));
                }
                AGAIN => return Ok(any),
                code => {
                    debug!(code, "rav1d did not give a picture");
                    return Err("a picture that cannot be decoded");
                }
            }
        }
    }
}

impl Drop for Av1 {
    fn drop(&mut self) {
        // SAFETY: the context is from `dav1d_open` and not used after; the
        // pictures still held have their memory to themselves.
        unsafe { dav1d_close(Some(NonNull::from(&mut self.context))) };
    }
}

impl PictureDecoder for Av1 {
    fn send(&mut self, packet: &Packet) -> Result<(), Fault> {
        if std::mem::take(&mut self.fresh) {
            // A header no picture follows gives nothing; a damaged one is
            // in the packets too.
            let header = std::mem::take(&mut self.header);
            let _ = self.give(&header, packet.at);
            self.header = header;
        }
        self.give(&packet.data, packet.at)
    }

    fn receive(&mut self) -> Result<Option<Picture>, Fault> {
        Ok(self.ready.pop_front())
    }

    fn finish(&mut self) -> Result<(), Fault> {
        // Asked again without new data, the decoder ends what it holds.
        while self.collect()? {}
        Ok(())
    }

    fn reset(&mut self) {
        self.ready.clear();
        self.fresh = true;
        if let Some(context) = self.context {
            // SAFETY: the context is open.
            unsafe { dav1d_flush(context) };
        }
    }
}

/// A picture of the decoder, let go when dropped.
struct Held(Dav1dPicture);

// SAFETY: the memory of a finished picture is counted across threads and
// only read from then on.
unsafe impl Send for Held {}

impl Drop for Held {
    fn drop(&mut self) {
        // SAFETY: the picture is live and not used after.
        unsafe { dav1d_picture_unref(Some((&mut self.0).into())) };
    }
}

fn picture_of(held: Held) -> Picture {
    let picture = &held.0;
    // SAFETY: a picture given by the decoder has its sequence header, kept
    // as long as itself.
    let header = picture.seq_hdr.map(|header| unsafe { header.as_ref() });
    let code = |code: u32| u8::try_from(code).unwrap_or(2);
    let colour = header.map_or_else(Colour::default, |header| Colour {
        primaries: code(header.pri),
        transfer: code(header.trc),
        matrix: code(header.mtrx),
        full: Some(header.color_range != 0),
    });
    let side = |side: i32| u32::try_from(side).unwrap_or(0);
    Picture {
        at: picture.m.timestamp,
        size: (side(picture.p.w), side(picture.p.h)),
        colour,
        surface: Box::new(held),
    }
}

impl Held {
    /// The row `row` of the plane `plane`: `width` samples of `bytes`
    /// bytes.
    fn row(&self, plane: usize, row: usize, width: usize, bytes: usize) -> Option<&[u8]> {
        let start = self.0.data[plane]?.cast::<u8>();
        let stride = self.0.stride[usize::from(plane > 0)];
        let offset = stride.checked_mul(isize::try_from(row).ok()?)?;
        // SAFETY: the plane holds rows of at least `width` samples, one
        // every `stride` bytes, and the caller asks for rows it has; they
        // are no longer written.
        Some(unsafe { std::slice::from_raw_parts(start.as_ptr().offset(offset), width * bytes) })
    }
}

impl Surface for Held {
    /// Other layouts are brought to 4:2:0: of the colour of the pixels it
    /// covers, a sample keeps the mean.
    fn planes(&self) -> Option<Planes> {
        let shape = &self.0.p;
        let (width, height) = (
            usize::try_from(shape.w).ok()?,
            usize::try_from(shape.h).ok()?,
        );
        let bytes = if shape.bpc > 8 { 2 } else { 1 };
        // Into the high bits.
        let up = 16_u32.checked_sub(u32::try_from(shape.bpc).ok()?)?;
        let (across, down) = (width.div_ceil(2), height.div_ceil(2));
        let mut luma = Vec::with_capacity(width * height * bytes);
        let put = |out: &mut Vec<u8>, row: &[u8]| {
            if bytes == 1 {
                out.extend_from_slice(row);
            } else {
                out.extend(
                    row.as_chunks::<2>()
                        .0
                        .iter()
                        .flat_map(|&sample| (u16::from_le_bytes(sample) << up).to_le_bytes()),
                );
            }
        };
        for row in 0..height {
            put(&mut luma, self.row(0, row, width, bytes)?);
        }
        let mut chroma = Vec::with_capacity(across * 2 * down * bytes);
        let layout = shape.layout;
        if layout == DAV1D_PIXEL_LAYOUT_I400 {
            let grey = if bytes == 1 {
                &[128][..]
            } else {
                &[0, 128][..]
            };
            chroma.extend(grey.iter().cycle().take(across * 2 * down * bytes));
        } else {
            let wide = layout == DAV1D_PIXEL_LAYOUT_I444;
            let tall = layout != DAV1D_PIXEL_LAYOUT_I420;
            let columns = if wide { width } else { across };
            let rows = if tall { height } else { down };
            let read = |row: &[u8], at: usize| match bytes {
                1 => u32::from(row[at]),
                _ => u32::from(u16::from_le_bytes([row[at * 2], row[at * 2 + 1]])) << up,
            };
            for row in 0..down {
                let first = if tall { row * 2 } else { row };
                let second = if tall {
                    (first + 1).min(rows - 1)
                } else {
                    first
                };
                let pairs = [1, 2].map(|plane| {
                    Some((
                        self.row(plane, first, columns, bytes)?,
                        self.row(plane, second, columns, bytes)?,
                    ))
                });
                let [Some(cb), Some(cr)] = pairs else {
                    return None;
                };
                for column in 0..across {
                    let left = if wide { column * 2 } else { column };
                    let right = if wide {
                        (left + 1).min(columns - 1)
                    } else {
                        left
                    };
                    for (upper, lower) in [cb, cr] {
                        let sum = read(upper, left)
                            + read(upper, right)
                            + read(lower, left)
                            + read(lower, right);
                        let [low, high, ..] = (sum.div_ceil(4)).to_le_bytes();
                        chroma.push(low);
                        if bytes == 2 {
                            chroma.push(high);
                        }
                    }
                }
            }
        }
        Some(Planes {
            ten: bytes == 2,
            luma,
            luma_pitch: width * bytes,
            chroma,
            chroma_pitch: across * 2 * bytes,
        })
    }
}

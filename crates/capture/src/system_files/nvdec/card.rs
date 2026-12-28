//! An NVIDIA card that decodes one format: its CUDA context, its decoder,
//! and the pictures in it.

use std::ffi::{c_int, c_short, c_ulong};
use std::marker::PhantomData;
use std::ptr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use super::super::video::{Fault, Planes, Surface};
use super::library::{check, Library};
use super::sys::{self, Handle, Plain, RawDevice};

/// What a card is asked to decode, always in 4:2:0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Format {
    /// One of the driver's codecs.
    pub(super) codec: c_int,
    /// 10 bits a sample rather than 8.
    pub(super) ten: bool,
    /// The size pictures are stored in, or 0 when it is not known yet.
    pub(super) size: (u32, u32),
}

impl Format {
    const fn over_eight(self) -> u8 {
        if self.ten {
            2
        } else {
            0
        }
    }
}

pub(super) fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A CUDA context. It takes memory of the card, so the decoders of a card
/// share one, destroyed with the last of them.
pub(super) struct Context {
    pub(super) driver: &'static Library,
    raw: Handle,
}

// SAFETY: the handle is opaque, and the driver allows a context to be used
// and destroyed from any thread, several at once.
unsafe impl Send for Context {}
// SAFETY: as above.
unsafe impl Sync for Context {}

impl Context {
    /// The first card that decodes `format`.
    pub(super) fn find(format: Format) -> Option<Arc<Self>> {
        let driver = Library::get()?;
        let mut count = 0;
        // SAFETY: an integer to write to.
        let status = unsafe { (driver.device_count)(&raw mut count) };
        check(status, "counting the cards").ok()?;
        let context = (0..count).find_map(|ordinal| {
            let mut device = 0;
            // SAFETY: an integer to write to and a card below their count.
            let status = unsafe { (driver.device)(&raw mut device, ordinal) };
            check(status, "choosing a card").ok()?;
            let context = Self::of(driver, device).ok()?;
            context.decodes(format).then_some(context)
        });
        if context.is_none() {
            tracing::info!(?format, "no NVIDIA card decodes this");
        }
        context
    }

    /// The context of `device` in use, or a new one.
    fn of(driver: &'static Library, device: RawDevice) -> Result<Arc<Self>, Fault> {
        static OPEN: Mutex<Vec<(RawDevice, Weak<Context>)>> = Mutex::new(Vec::new());
        let mut open = locked(&OPEN);
        open.retain(|(_, context)| context.strong_count() > 0);
        let known = open.iter().find(|(of, _)| *of == device);
        if let Some(context) = known.and_then(|(_, context)| context.upgrade()) {
            return Ok(context);
        }
        let mut raw = ptr::null_mut();
        // SAFETY: a handle to write to and a card the driver listed.
        let status =
            unsafe { (driver.context_create)(&raw mut raw, sys::SCHED_BLOCKING_SYNC, device) };
        check(status, "opening a card")?;
        let context = Arc::new(Self { driver, raw });
        // A new context is current on this thread: never left so.
        drop(Current(&context, PhantomData));
        open.push((device, Arc::downgrade(&context)));
        Ok(context)
    }

    /// Make the context current on this thread until the result is dropped.
    pub(super) fn enter(&self) -> Result<Current<'_>, Fault> {
        // SAFETY: a live context, taken off again by `Current`.
        let status = unsafe { (self.driver.context_push)(self.raw) };
        check(status, "using a card")?;
        Ok(Current(self, PhantomData))
    }

    fn decodes(&self, format: Format) -> bool {
        let mut caps = sys::CUVIDDECODECAPS::zeroed();
        caps.eCodecType = format.codec;
        caps.eChromaFormat = sys::CHROMA_420;
        caps.nBitDepthMinus8 = format.over_eight().into();
        let Ok(_current) = self.enter() else {
            return false;
        };
        // SAFETY: a context is current, and a structure of the size the
        // driver knows is read and written.
        let status = unsafe { (self.driver.decoder_caps)(&raw mut caps) };
        if check(status, "asking what a card decodes").is_err() || caps.bIsSupported == 0 {
            return false;
        }
        let (width, height) = format.size;
        let output = if format.ten {
            sys::SURFACE_P016
        } else {
            sys::SURFACE_NV12
        };
        u32::from(caps.nOutputFormatMask) & 1 << output != 0
            && (format.size == (0, 0)
                || (width >= caps.nMinWidth.into()
                    && height >= caps.nMinHeight.into()
                    && width <= caps.nMaxWidth
                    && height <= caps.nMaxHeight
                    && width.div_ceil(16) * height.div_ceil(16) <= caps.nMaxMBCount))
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: destroyed once, after all that was made in it: each holds
        // the context.
        let _ = check(
            unsafe { (self.driver.context_destroy)(self.raw) },
            "closing a card",
        );
    }
}

/// A context that is current on this thread, and so not `Send`.
pub(super) struct Current<'a>(&'a Context, PhantomData<*const ()>);

impl Drop for Current<'_> {
    fn drop(&mut self) {
        let mut popped = ptr::null_mut();
        // SAFETY: a handle to write to; this thread made it current.
        let status = unsafe { (self.0.driver.context_pop)(&raw mut popped) };
        let _ = check(status, "leaving a card");
    }
}

/// The context current on this thread, null without one: taken off, and put
/// back.
#[cfg(test)]
pub(super) fn current() -> Handle {
    let driver = Library::get().expect("the driver");
    let mut raw = ptr::null_mut();
    // SAFETY: a handle to write to; what was taken off is put back.
    unsafe {
        if (driver.context_pop)(&raw mut raw) != sys::SUCCESS {
            return ptr::null_mut();
        }
        if !raw.is_null() {
            (driver.context_push)(raw);
        }
    }
    raw
}

/// How the pictures of a stream are decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Shape {
    pub(super) format: Format,
    /// The left, top, right and bottom of what is shown.
    pub(super) area: [c_short; 4],
    /// The places pictures are decoded in.
    pub(super) places: u8,
}

impl Shape {
    pub(super) fn shown(&self) -> (u32, u32) {
        let [left, top, right, bottom] = self.area.map(i32::from);
        let side = |from: i32, to: i32| u32::try_from(to - from).unwrap_or(0);
        (side(left, right), side(top, bottom))
    }
}

/// A decoder on a card.
pub(super) struct Decoder {
    context: Arc<Context>,
    raw: Handle,
    pub(super) shape: Shape,
    /// The picture shown last from each place.
    held: Mutex<Vec<Weak<Held>>>,
}

// SAFETY: the driver allows a decoder to be used from any thread where its
// context is current; what is changed here is behind a lock.
unsafe impl Send for Decoder {}
// SAFETY: as above.
unsafe impl Sync for Decoder {}

impl Decoder {
    /// Open one. `context` is current.
    pub(super) fn open(context: &Arc<Context>, shape: Shape) -> Result<Arc<Self>, Fault> {
        let mut info = sys::CUVIDDECODECREATEINFO::zeroed();
        let (width, height) = shape.format.size;
        (info.ulWidth, info.ulHeight) = (width.into(), height.into());
        (info.ulMaxWidth, info.ulMaxHeight) = (width.into(), height.into());
        info.ulNumDecodeSurfaces = shape.places.into();
        info.CodecType = shape.format.codec;
        info.ChromaFormat = sys::CHROMA_420;
        info.ulCreationFlags = sys::PREFER_CUVID;
        info.bitDepthMinus8 = shape.format.over_eight().into();
        let [left, top, right, bottom] = shape.area;
        info.display_area = sys::ShortRect {
            left,
            top,
            right,
            bottom,
        };
        info.OutputFormat = if shape.format.ten {
            sys::SURFACE_P016
        } else {
            sys::SURFACE_NV12
        };
        info.DeinterlaceMode = sys::DEINTERLACE_WEAVE;
        // The size shown: the pictures are cut to it, never made larger or
        // smaller.
        let (width, height) = shape.shown();
        (info.ulTargetWidth, info.ulTargetHeight) = (width.into(), height.into());
        // Pictures are read one at a time.
        info.ulNumOutputSurfaces = 1;
        let mut raw = ptr::null_mut();
        // SAFETY: a handle to write to and a whole description.
        let status = unsafe { (context.driver.create_decoder)(&raw mut raw, &raw mut info) };
        check(status, "opening a decoder")?;
        Ok(Arc::new(Self {
            context: Arc::clone(context),
            raw,
            shape,
            held: Mutex::new((0..shape.places).map(|_| Weak::new()).collect()),
        }))
    }

    /// Decode what the parser made of a picture. The one shown from its
    /// place, when something still holds it, is copied to memory first.
    ///
    /// # Safety
    ///
    /// `picture` must be what the parser gave its callback, during it.
    pub(super) unsafe fn decode(&self, picture: *mut sys::PictureStart) -> Result<(), Fault> {
        // SAFETY: the parser gives a whole `CUVIDPICPARAMS`.
        let place = unsafe { (*picture).CurrPicIdx };
        let place = usize::try_from(place).map_err(|_| "a picture without a place")?;
        let held = locked(&self.held).get(place).map(Weak::upgrade);
        if let Some(held) = held.ok_or("a picture in a place that is not there")? {
            held.keep();
        }
        // SAFETY: a live decoder, and what the parser gave for it.
        check(
            unsafe { (self.context.driver.decode_picture)(self.raw, picture) },
            "decoding a picture",
        )
    }

    /// The picture `info` says is shown next.
    pub(super) fn hold(self: &Arc<Self>, info: sys::CUVIDPARSERDISPINFO) -> Option<Arc<Held>> {
        let mut held = locked(&self.held);
        let place = held.get_mut(usize::try_from(info.picture_index).ok()?)?;
        let picture = Arc::new(Held {
            decoder: Arc::clone(self),
            info,
            kept: Mutex::new(None),
        });
        *place = Arc::downgrade(&picture);
        Some(picture)
    }

    /// Copy the picture `info` is about to memory, with the rows as the
    /// card lays them.
    fn read(&self, info: &sys::CUVIDPARSERDISPINFO) -> Result<Planes, Fault> {
        let driver = self.context.driver;
        let _current = self.context.enter()?;
        let mut how = sys::CUVIDPROCPARAMS::zeroed();
        how.progressive_frame = info.progressive_frame;
        how.top_field_first = info.top_field_first;
        how.unpaired_field = c_int::from(info.repeat_first_field < 0);
        let (mut start, mut pitch) = (0, 0);
        // SAFETY: a live decoder and one of its places, two numbers to
        // write to, and a description that asks for nothing else.
        let status = unsafe {
            (driver.map_frame)(
                self.raw,
                info.picture_index,
                &raw mut start,
                &raw mut pitch,
                &raw mut how,
            )
        };
        check(status, "reaching a picture")?;
        let (_, height) = self.shape.shown();
        let pitch = pitch as usize;
        // The rows of colour follow those of luma, which are even in number.
        let luma = pitch * height.next_multiple_of(2) as usize;
        let copy = |from: usize, bytes: usize| -> Result<Vec<u8>, Fault> {
            let mut out = Vec::<u8>::with_capacity(bytes);
            // SAFETY: the mapped picture holds one and a half times `luma`
            // bytes, and `out` has room for those asked for, all written
            // when the call succeeds.
            unsafe {
                let status =
                    (driver.copy_to_memory)(out.as_mut_ptr().cast(), start + from as u64, bytes);
                check(status, "copying a picture")?;
                out.set_len(bytes);
            }
            Ok(out)
        };
        let planes = copy(0, luma).and_then(|first| Ok((first, copy(luma, luma / 2)?)));
        // SAFETY: mapped above, and no longer read.
        let _ = check(
            unsafe { (driver.unmap_frame)(self.raw, start) },
            "leaving a picture",
        );
        let (luma, chroma) = planes?;
        Ok(Planes {
            ten: self.shape.format.ten,
            luma,
            luma_pitch: pitch,
            chroma,
            chroma_pitch: pitch,
        })
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        let Ok(_current) = self.context.enter() else {
            return;
        };
        // SAFETY: destroyed once; no picture of it is mapped, and those
        // held hold it.
        let _ = check(
            unsafe { (self.context.driver.destroy_decoder)(self.raw) },
            "closing a decoder",
        );
    }
}

/// A picture on the card until its place is needed. The parser takes a place
/// again once the picture was shown, whoever still holds it.
pub(super) struct Held {
    decoder: Arc<Decoder>,
    info: sys::CUVIDPARSERDISPINFO,
    /// Its copy, once its place was taken, or why there is none.
    kept: Mutex<Option<Result<Planes, Fault>>>,
}

impl Held {
    fn keep(&self) {
        // Locked while it is read: it is not read again from its place once
        // another picture is there.
        locked(&self.kept).get_or_insert_with(|| self.decoder.read(&self.info));
    }
}

/// A picture as it is given.
pub(super) struct Shown(pub(super) Arc<Held>);

impl Surface for Shown {
    fn planes(&self) -> Option<Planes> {
        let kept = locked(&self.0.kept);
        let read = kept
            .clone()
            .unwrap_or_else(|| self.0.decoder.read(&self.0.info));
        read.inspect_err(|what| tracing::warn!(what, "a decoded picture could not be read"))
            .ok()
    }
}

/// `side` as the driver takes it.
pub(super) fn short(side: c_int) -> Result<c_short, Fault> {
    c_short::try_from(side).map_err(|_| "a picture too large")
}

// Sides are given as `unsigned long`, which holds them on every Linux.
const _: () = assert!(size_of::<c_ulong>() == 8);

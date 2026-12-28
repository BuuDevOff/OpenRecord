//! H.264 and HEVC decoded by VideoToolbox: by the chip that does it where
//! there is one, else by Apple's own decoders in software.

use std::ffi::c_void;
use std::ptr::{null, null_mut, NonNull};
use std::sync::Mutex;

use objc2_core_foundation::{CFDictionary, CFNumber, CFRetained, CFString, CFType};
use objc2_core_media::{
    kCMBlockBufferAssureMemoryNowFlag, kCMTimeInvalid, CMBlockBuffer, CMFormatDescription,
    CMSampleBuffer, CMSampleTimingInfo, CMTime,
    CMVideoFormatDescriptionCreateFromH264ParameterSets,
    CMVideoFormatDescriptionCreateFromHEVCParameterSets,
};
use objc2_core_video::{kCVPixelBufferPixelFormatTypeKey, CVImageBuffer};
use objc2_video_toolbox::{
    kVTInvalidSessionErr, kVTVideoDecoderMalfunctionErr, VTDecodeFrameFlags, VTDecodeInfoFlags,
    VTDecompressionOutputCallbackRecord, VTDecompressionSession,
};
use tracing::info;

use super::super::media::{Codec, Colour, Layout, Packet, Track};
use super::super::nal::{h264, hevc, of_avcc, of_hvcc, units};
use super::super::refusals;
use super::super::video::{Fault, Order, Picture, PictureDecoder};
use super::pixels::{layout, Pixels};
use super::time::from_nanos;

/// Bytes of the length before each unit given to VideoToolbox.
const LENGTH: usize = 4;

/// `kCMBlockBufferBlockAllocationFailedErr`.
const NO_MEMORY: i32 = -12_701;

/// Open a decoder of `track`, or say in one sentence why none is.
pub(crate) fn open(track: &Track) -> Result<Box<dyn PictureDecoder>, String> {
    let hevc = track.codec == Codec::Hevc;
    let mut sets = Sets::new(hevc);
    let setup = if track.setup.starts_with(&[0, 0]) {
        units(&track.setup, Layout::StartCodes).ok()
    } else if hevc {
        of_hvcc(&track.setup)
    } else {
        of_avcc(&track.setup)
    };
    for unit in setup.unwrap_or_default() {
        sets.keep(unit);
    }
    let mut decoder = Decoder {
        setup: sets.clone(),
        sets,
        layout: track.layout,
        session: None,
        order: Order::default(),
        first: None,
    };
    // One without its settings yet says them in its packets.
    if decoder.setup.complete() {
        decoder.renew().map_err(|what| {
            info!(what, "a video cannot be decoded");
            refusals::no_decoder(track.codec.name())
        })?;
    }
    Ok(Box::new(decoder))
}

/// The parameter sets of a stream, as they came: one of each number.
#[derive(Clone, PartialEq, Eq)]
struct Sets {
    hevc: bool,
    /// By kind and number, in the order VideoToolbox wants the kinds.
    held: Vec<((u8, u8), Vec<u8>)>,
}

impl Sets {
    const fn new(hevc: bool) -> Self {
        Self {
            hevc,
            held: Vec::new(),
        }
    }

    fn kind(&self, unit: &[u8]) -> u8 {
        if self.hevc {
            unit[0] >> 1 & 63
        } else {
            unit[0] & 31
        }
    }

    /// The kinds of parameter sets: the picture's last.
    const fn kinds(&self) -> &'static [u8] {
        if self.hevc {
            &[32, 33, 34]
        } else {
            &[7, 8]
        }
    }

    /// Whether `unit` is one, or says nothing of the pictures.
    fn beside(&self, unit: &[u8]) -> bool {
        let kind = self.kind(unit);
        let delimiter = if self.hevc { 35 } else { 9 };
        self.kinds().contains(&kind) || kind == delimiter
    }

    /// Keep `unit` when it is a parameter set.
    fn keep(&mut self, unit: &[u8]) {
        if unit.is_empty() || !self.kinds().contains(&self.kind(unit)) {
            return;
        }
        let kind = self.kind(unit);
        let id = match (self.hevc, kind) {
            (false, 7) => h264::Sps::read(unit).map(|sps| sps.id),
            (false, _) => h264::Pps::ids(unit).map(|(id, _)| id),
            (true, 32) => unit.get(2).map(|byte| byte >> 4),
            (true, 33) => hevc::Sps::read(unit).map(|sps| sps.id),
            (true, _) => hevc::Pps::ids(unit).map(|(id, _)| id),
        };
        let Some(id) = id else { return };
        match self.held.binary_search_by_key(&(kind, id), |held| held.0) {
            Ok(place) => unit.clone_into(&mut self.held[place].1),
            Err(place) => self.held.insert(place, ((kind, id), unit.to_vec())),
        }
    }

    fn complete(&self) -> bool {
        self.kinds()
            .iter()
            .all(|kind| self.held.iter().any(|held| held.0 .0 == *kind))
    }

    /// Whether the samples have more than 8 bits, the colour, and how many
    /// pictures the stream stores ahead.
    fn about(&self) -> Option<(bool, Colour, usize)> {
        let settings = self.kinds()[self.kinds().len() - 2];
        let held = self.held.iter().find(|held| held.0 .0 == settings)?;
        if self.hevc {
            let sps = hevc::Sps::read(&held.1)?;
            Some((sps.depth_luma > 8, sps.colour, sps.ahead.into()))
        } else {
            let sps = h264::Sps::read(&held.1)?;
            Some((sps.depth_luma > 8, sps.colour, sps.ahead()))
        }
    }

    fn describe(&self) -> Option<CFRetained<CMFormatDescription>> {
        let mut starts = Vec::with_capacity(self.held.len());
        let mut sizes = Vec::with_capacity(self.held.len());
        for (_, unit) in &self.held {
            starts.push(NonNull::from(unit.as_slice()).cast::<u8>());
            sizes.push(unit.len());
        }
        let starts = NonNull::from(starts.as_mut_slice()).cast();
        let sizes_at = NonNull::from(sizes.as_mut_slice()).cast();
        let mut out = null();
        #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)] // 4
        // SAFETY: `starts` and `sizes` have the count of units said, all of
        // them alive through the call, which copies them.
        let status = unsafe {
            if self.hevc {
                CMVideoFormatDescriptionCreateFromHEVCParameterSets(
                    None,
                    self.held.len(),
                    starts,
                    sizes_at,
                    LENGTH as i32,
                    None,
                    NonNull::from(&mut out),
                )
            } else {
                CMVideoFormatDescriptionCreateFromH264ParameterSets(
                    None,
                    self.held.len(),
                    starts,
                    sizes_at,
                    LENGTH as i32,
                    NonNull::from(&mut out),
                )
            }
        };
        let out = NonNull::new(out.cast_mut()).filter(|_| status == 0)?;
        // SAFETY: created just above, so its one reference is ours.
        Some(unsafe { CFRetained::from_raw(out) })
    }
}

/// Where a session leaves the picture of the packet being decoded.
type Given = Mutex<Option<Pixels>>;

/// A decompression session and the settings it is for.
struct Session {
    inner: CFRetained<VTDecompressionSession>,
    format: CFRetained<CMFormatDescription>,
    colour: Colour,
    ahead: usize,
    /// The callback writes there; it outlives `inner`.
    given: Box<Given>,
}

// SAFETY: a session may be used from any thread, one call at a time, which
// `&mut` gives; a description never changes.
unsafe impl Send for Session {}

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: the session lives. Every packet was decoded before the
        // call that gave it returned, so no callback is under way.
        unsafe { self.inner.invalidate() };
    }
}

/// Keeps the picture just decoded.
///
/// # Safety
///
/// VideoToolbox calls it with the `Given` of the session.
unsafe extern "C-unwind" fn decoded(
    given: *mut c_void,
    _: *mut c_void,
    status: i32,
    _: VTDecodeInfoFlags,
    image: *mut CVImageBuffer,
    _: CMTime,
    _: CMTime,
) {
    let Some(image) = NonNull::new(image).filter(|_| status == 0) else {
        return;
    };
    // SAFETY: the picture is alive during the call; this keeps it after.
    let image = unsafe { CFRetained::retain(image) };
    // SAFETY: the pointer the session was made with, see `Session::given`.
    let given = unsafe { &*given.cast_const().cast::<Given>() };
    if let Ok(mut given) = given.lock() {
        *given = Some(Pixels::new(image));
    }
}

impl Session {
    fn new(sets: &Sets) -> Result<Self, Fault> {
        let (ten, colour, ahead) = sets.about().ok_or("damaged settings")?;
        let format = sets.describe().ok_or("settings VideoToolbox refuses")?;
        // The range of the stream, so that nothing converts it.
        let layout = layout(ten, colour.full == Some(true));
        let layout = CFNumber::new_i64(i64::from(layout));
        // SAFETY: a constant of Core Video.
        let key = unsafe { kCVPixelBufferPixelFormatTypeKey };
        let wanted = CFDictionary::<CFString, CFType>::from_slices(&[key], &[&layout]);
        let given = Box::new(Given::default());
        let callback = VTDecompressionOutputCallbackRecord {
            decompressionOutputCallback: Some(decoded),
            decompressionOutputRefCon: (&raw const *given).cast_mut().cast(),
        };
        let mut session = null_mut();
        // SAFETY: the dictionary has a key and a value of the right types;
        // the record is copied, and what it points to outlives the session.
        let status = unsafe {
            VTDecompressionSession::create(
                None,
                &format,
                None,
                Some(wanted.as_opaque()),
                &raw const callback,
                NonNull::from(&mut session),
            )
        };
        let session = NonNull::new(session)
            .filter(|_| status == 0)
            .ok_or("VideoToolbox does not decode it")?;
        Ok(Self {
            // SAFETY: created just above, so its one reference is ours.
            inner: unsafe { CFRetained::from_raw(session) },
            format,
            colour,
            ahead,
            given,
        })
    }

    /// Decode `data`, the units of one picture after their lengths.
    fn decode(&mut self, data: &[u8], at: i64) -> Result<Option<Pixels>, i32> {
        let sample = sample(data, at, &self.format).ok_or(NO_MEMORY)?;
        if let Ok(mut given) = self.given.lock() {
            *given = None;
        }
        // SAFETY: the sample is of the format of the session. No flag is
        // set: the callback was called, or never is, once this returns.
        let status = unsafe {
            self.inner
                .decode_frame(&sample, VTDecodeFrameFlags::empty(), null_mut(), null_mut())
        };
        if status != 0 {
            return Err(status);
        }
        Ok(self.given.lock().ok().and_then(|mut given| given.take()))
    }
}

/// A sample of `format` with a copy of `data`.
fn sample(
    data: &[u8],
    at: i64,
    format: &CMFormatDescription,
) -> Option<CFRetained<CMSampleBuffer>> {
    let mut block = null_mut();
    // SAFETY: without memory given, Core Media allocates the length asked.
    let status = unsafe {
        CMBlockBuffer::create_with_memory_block(
            None,
            null_mut(),
            data.len(),
            None,
            null(),
            0,
            data.len(),
            kCMBlockBufferAssureMemoryNowFlag,
            NonNull::from(&mut block),
        )
    };
    let block = NonNull::new(block).filter(|_| status == 0)?;
    // SAFETY: created just above, so its one reference is ours.
    let block = unsafe { CFRetained::from_raw(block) };
    let bytes = NonNull::from(data).cast::<c_void>();
    // SAFETY: both have `data.len()` bytes; the source is only read.
    let status = unsafe { CMBlockBuffer::replace_data_bytes(bytes, &block, 0, data.len()) };
    if status != 0 {
        return None;
    }
    // SAFETY: a constant of Core Media.
    let unknown = unsafe { kCMTimeInvalid };
    let timing = CMSampleTimingInfo {
        duration: unknown,
        presentationTimeStamp: from_nanos(at),
        decodeTimeStamp: unknown,
    };
    let size = data.len();
    let mut sample = null_mut();
    // SAFETY: one sample, whose time and size are read during the call.
    let status = unsafe {
        CMSampleBuffer::create_ready(
            None,
            Some(&block),
            Some(format),
            1,
            1,
            &raw const timing,
            1,
            &raw const size,
            NonNull::from(&mut sample),
        )
    };
    let sample = NonNull::new(sample).filter(|_| status == 0)?;
    // SAFETY: created just above, so its one reference is ours.
    Some(unsafe { CFRetained::from_raw(sample) })
}

/// An open decoder.
struct Decoder {
    /// The settings of the container, and those in force.
    setup: Sets,
    sets: Sets,
    layout: Layout,
    session: Option<Session>,
    order: Order,
    /// The time of the first picture since the start or a seek, and
    /// whether those shown before it can be decoded.
    first: Option<(i64, bool)>,
}

impl Decoder {
    /// A session for the settings in force.
    fn renew(&mut self) -> Result<(), Fault> {
        self.session = None;
        let session = Session::new(&self.sets)?;
        self.order.set_ahead(session.ahead);
        self.session = Some(session);
        Ok(())
    }
}

/// Whether nothing before a picture made of `unit` is needed for it, nor
/// for those after it.
fn starts(hevc: bool, kind: u8) -> bool {
    if hevc {
        matches!(kind, 19 | 20)
    } else {
        kind == 5
    }
}

impl PictureDecoder for Decoder {
    fn send(&mut self, packet: &Packet) -> Result<(), Fault> {
        let units = units(&packet.data, self.layout)?;
        let before = self.sets.clone();
        let mut data = Vec::with_capacity(packet.data.len() + 16);
        let mut start = false;
        for unit in units {
            self.sets.keep(unit);
            if self.sets.beside(unit) {
                continue;
            }
            start |= starts(self.sets.hevc, self.sets.kind(unit));
            let length = u32::try_from(unit.len()).map_err(|_| "too long a unit")?;
            data.extend_from_slice(&length.to_be_bytes());
            data.extend_from_slice(unit);
        }
        self.order.before(packet.from);
        // Settings change where decoding can start alone; a session that
        // was lost is made again there too. So it is after a seek to a
        // picture that is not a real start: a session predicts from those
        // it decoded before the seek.
        let elsewhere = self.first.is_none() && !start;
        if self.sets != before || (packet.key && (self.session.is_none() || elsewhere)) {
            self.renew()?;
        }
        if data.is_empty() {
            return Ok(());
        }
        let Some(session) = self.session.as_mut() else {
            // Nothing until a key picture.
            return Ok(());
        };
        let (first, whole) = *self.first.get_or_insert((packet.at, start));
        // Those shown before a first picture that is not a real start are
        // made from others that were not read. VideoToolbox is not given
        // them: it does not refuse them all, and those after can be wrong.
        if !whole && packet.at < first {
            return Ok(());
        }
        let pixels = match session.decode(&data, packet.at) {
            Err(status) => {
                tracing::debug!(status, "VideoToolbox did not decode a picture");
                // A session that is gone, as after the computer slept, or
                // that broke: the next key picture gets another.
                if status == kVTInvalidSessionErr || status == kVTVideoDecoderMalfunctionErr {
                    self.session = None;
                    self.first = None;
                }
                return Err("VideoToolbox refused a picture");
            }
            Ok(pixels) => pixels,
        };
        let Some(pixels) = pixels else {
            return Ok(());
        };
        if start {
            self.order.starts_again();
        }
        self.order.push(Picture {
            at: packet.at,
            size: pixels.size(),
            colour: session.colour,
            surface: Box::new(pixels),
        });
        Ok(())
    }

    fn receive(&mut self) -> Result<Option<Picture>, Fault> {
        Ok(self.order.pop())
    }

    fn finish(&mut self) -> Result<(), Fault> {
        self.order.end();
        Ok(())
    }

    fn reset(&mut self) {
        self.order.clear();
        self.first = None;
        if self.sets != self.setup && self.setup.complete() {
            self.sets = self.setup.clone();
            self.session = None;
        }
    }
}

//! The driver's reader of H.264 and HEVC streams. It reads the headers,
//! keeps the pictures others are predicted from, and says through callbacks
//! what to decode and when each picture is shown.

use std::collections::VecDeque;
use std::ffi::{c_int, c_void};
use std::ptr;
use std::sync::{Arc, Mutex};

use super::super::media::Colour;
use super::super::video::{Fault, Picture};
use super::card::{locked, short, Context, Decoder, Format, Shape, Shown};
use super::library::check;
use super::sys::{self, Handle, Plain};

/// Places for pictures beyond those the stream needs: one waits to be shown
/// while the next is read, and is not copied because its place is taken.
const SPARE: u8 = 2;

/// Places when the driver is too old to say how many the stream needs: the
/// most pictures either codec keeps, and the one being decoded.
const UNKNOWN: u8 = 17;

/// What the callbacks change.
#[derive(Default)]
struct State {
    decoder: Option<Arc<Decoder>>,
    colour: Colour,
    /// Pictures in the order they are shown.
    ready: VecDeque<Picture>,
    /// The first thing that went wrong in the packet being read.
    fault: Option<Fault>,
}

/// What the parser is given to call back with.
struct Shared {
    context: Arc<Context>,
    state: Mutex<State>,
}

/// A parser of one stream.
pub(super) struct Parser {
    raw: Handle,
    shared: Arc<Shared>,
}

// SAFETY: the parser is used by one thread at a time (`&mut self`), and is
// not tied to the one that made it.
unsafe impl Send for Parser {}

impl Parser {
    pub(super) fn open(context: Arc<Context>, codec: c_int) -> Result<Self, Fault> {
        let shared = Arc::new(Shared {
            context,
            state: Mutex::default(),
        });
        let mut how = sys::CUVIDPARSERPARAMS::zeroed();
        how.CodecType = codec;
        // `sequence` says how many there are, once the stream does.
        how.ulMaxNumDecodeSurfaces = 1;
        how.pUserData = Arc::as_ptr(&shared).cast_mut().cast();
        how.pfnSequenceCallback = Some(on_sequence);
        how.pfnDecodePicture = Some(on_decode);
        how.pfnDisplayPicture = Some(on_display);
        let mut raw = ptr::null_mut();
        {
            let _current = shared.context.enter()?;
            // SAFETY: a handle to write to and a whole description. The
            // user data lives until the parser is destroyed.
            let status =
                unsafe { (shared.context.driver.create_parser)(&raw mut raw, &raw mut how) };
            check(status, "opening a parser")?;
        }
        Ok(Self { raw, shared })
    }

    /// Read `data`, whole pictures with start codes, shown at `at`.
    pub(super) fn send(&mut self, data: &[u8], at: i64) -> Result<(), Fault> {
        let mut packet = sys::CUVIDSOURCEDATAPACKET::zeroed();
        packet.flags = sys::PKT_TIMESTAMP | sys::PKT_ENDOFPICTURE;
        packet.payload_size = data.len() as u64;
        packet.payload = data.as_ptr();
        packet.timestamp = at;
        self.parse(packet)
    }

    /// The stream ends here: every picture left is shown. The parser then
    /// starts again from the headers of another.
    pub(super) fn end(&mut self) -> Result<(), Fault> {
        let mut packet = sys::CUVIDSOURCEDATAPACKET::zeroed();
        packet.flags = sys::PKT_ENDOFSTREAM;
        self.parse(packet)
    }

    fn parse(&mut self, mut packet: sys::CUVIDSOURCEDATAPACKET) -> Result<(), Fault> {
        let context = &self.shared.context;
        let _current = context.enter()?;
        // SAFETY: a live parser, and a packet whose bytes outlive the call.
        // The callbacks run during it, on this thread.
        let status = unsafe { (context.driver.parse)(self.raw, &raw mut packet) };
        let fault = locked(&self.shared.state).fault.take();
        check(status, "reading a packet")?;
        fault.map_or(Ok(()), Err)
    }

    pub(super) fn next(&mut self) -> Option<Picture> {
        locked(&self.shared.state).ready.pop_front()
    }

    pub(super) fn forget(&mut self) {
        locked(&self.shared.state).ready.clear();
    }
}

impl Drop for Parser {
    fn drop(&mut self) {
        let Ok(_current) = self.shared.context.enter() else {
            return;
        };
        // SAFETY: destroyed once, while what it calls back with lives.
        let _ = check(
            unsafe { (self.shared.context.driver.destroy_parser)(self.raw) },
            "closing a parser",
        );
    }
}

impl Shared {
    /// The stream starts or changes. Gives how many places it has.
    fn sequence(&self, about: &sys::CUVIDEOFORMAT) -> Result<c_int, Fault> {
        let shape = shape(about)?;
        let mut state = locked(&self.state);
        state.colour = Colour {
            primaries: about.color_primaries,
            transfer: about.transfer_characteristics,
            matrix: about.matrix_coefficients,
            // A stream that says nothing of its range reads the same as one
            // of limited range.
            full: (about.signal_bits >> 3 & 1 == 1).then_some(true),
        };
        if state
            .decoder
            .as_ref()
            .is_none_or(|open| open.shape != shape)
        {
            // The one before goes first, unless a picture in it is held.
            state.decoder = None;
            state.decoder = Some(Decoder::open(&self.context, shape)?);
        }
        Ok(shape.places.into())
    }

    fn display(&self, info: sys::CUVIDPARSERDISPINFO) -> Result<(), Fault> {
        let mut state = locked(&self.state);
        let decoder = state
            .decoder
            .as_ref()
            .ok_or("a picture before its headers")?;
        let size = decoder.shape.shown();
        let held = decoder.hold(info).ok_or("a picture that is not there")?;
        let colour = state.colour;
        state.ready.push_back(Picture {
            at: info.timestamp,
            size,
            colour,
            surface: Box::new(Shown(held)),
        });
        Ok(())
    }

    /// Keep what went wrong for [`Parser::parse`], and what to answer.
    fn answer(&self, done: Result<c_int, Fault>, failed: c_int) -> c_int {
        done.unwrap_or_else(|what| {
            locked(&self.state).fault.get_or_insert(what);
            failed
        })
    }
}

/// How the driver is to decode what `about` describes.
fn shape(about: &sys::CUVIDEOFORMAT) -> Result<Shape, Fault> {
    let ten = match (about.bit_depth_luma_minus8, about.bit_depth_chroma_minus8) {
        (0, 0) => false,
        (2, 2) => true,
        _ => return Err("a video of a depth nothing here decodes"),
    };
    if about.chroma_format != sys::CHROMA_420 {
        return Err("a video that is not 4:2:0");
    }
    let shown = about.display_area;
    let shape = Shape {
        format: Format {
            codec: about.codec,
            ten,
            size: (about.coded_width, about.coded_height),
        },
        area: [
            short(shown.left)?,
            short(shown.top)?,
            short(shown.right)?,
            short(shown.bottom)?,
        ],
        places: match about.min_num_decode_surfaces {
            0 => UNKNOWN,
            needed => needed,
        }
        .saturating_add(SPARE),
    };
    let (width, height) = shape.shown();
    if width == 0 || height == 0 {
        return Err("a video of no size");
    }
    Ok(shape)
}

/// What a callback was given: its user data and what it is told.
///
/// # Safety
///
/// Both must be null, or what the parser gives a callback during it.
unsafe fn given<'a, T>(user: *mut c_void, told: *mut T) -> Option<(&'a Shared, &'a T)> {
    // SAFETY: the user data is the `Shared` of the parser, which outlives
    // it and is only ever shared; the rest by this function's contract.
    unsafe { user.cast::<Shared>().as_ref().zip(told.as_ref()) }
}

/// 0 stops the parser; more is how many places pictures have.
unsafe extern "C" fn on_sequence(user: *mut c_void, about: *mut sys::CUVIDEOFORMAT) -> c_int {
    // SAFETY: called by the parser.
    unsafe { given(user, about) }.map_or(0, |(shared, about)| {
        shared.answer(shared.sequence(about), 0)
    })
}

/// A picture that cannot be decoded does not stop the parser.
unsafe extern "C" fn on_decode(user: *mut c_void, picture: *mut sys::PictureStart) -> c_int {
    // SAFETY: called by the parser.
    unsafe { given(user, picture) }.map_or(0, |(shared, _)| {
        let decoder = locked(&shared.state).decoder.clone();
        let done = decoder
            .ok_or("a picture before its headers")
            // SAFETY: what the parser gave, during its callback.
            .and_then(|decoder| unsafe { decoder.decode(picture) });
        shared.answer(done.map(|()| 1), 1)
    })
}

/// At the end of a stream there may be nothing to show.
unsafe extern "C" fn on_display(user: *mut c_void, info: *mut sys::CUVIDPARSERDISPINFO) -> c_int {
    // SAFETY: called by the parser.
    unsafe { given(user, info) }.map_or(1, |(shared, info)| {
        shared.answer(shared.display(*info).map(|()| 1), 1)
    })
}

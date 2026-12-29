//! What the app and a page's process say to each other (ADR-0313), over
//! the process's standard input and output.
//!
//! Every message is a byte saying which one, the length of its body on
//! four bytes, little-endian, and the body. A picture's body is its rows
//! of straight BGRA with nothing between them; its size is the one the
//! app asked for, so the app never takes a size from the process.
//!
//! The app reads as little as it can from the process, which holds a
//! browser: anything malformed, out of bounds or unknown ends it.

use std::fmt;
use std::io::{self, Read, Write};
use std::sync::Arc;

use openrecord_application::ports::browser_page::{BrowserPage, MAX_BROWSER_SIDE};

/// The first body a page's process sends: both sides are the same
/// program, and this tells a wrong one.
const GREETING: &[u8] = b"openrecord-page-1";

/// Longest body of a message that is no picture.
const MAX_BODY: usize = 64 * 1024;

/// Why a message could not be read.
#[derive(Debug)]
pub enum ProtocolError {
    /// The pipe closed or failed.
    Pipe(io::Error),
    /// The bytes are not a message.
    Malformed,
}

impl fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Pipe(error) => write!(f, "the pipe closed ({:?})", error.kind()),
            Self::Malformed => f.write_str("a message that is not of the protocol"),
        }
    }
}

impl std::error::Error for ProtocolError {}

impl From<io::Error> for ProtocolError {
    fn from(error: io::Error) -> Self {
        Self::Pipe(error)
    }
}

/// What a process is given to draw. Its text holds the address: not
/// logged, and hidden from [`fmt::Debug`].
#[derive(Clone, PartialEq, Eq)]
pub struct Opening {
    /// The page.
    pub page: BrowserPage,
    /// Width of the page and its pictures, in pixels.
    pub width: u32,
    /// Height of the page and its pictures, in pixels.
    pub height: u32,
    /// Most pictures per second.
    pub fps: u32,
    /// A style sheet added after the page's own.
    pub css: String,
    /// The folder of the browser's profile, the process's own.
    pub profile: String,
}

impl fmt::Debug for Opening {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Opening")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("fps", &self.fps)
            .finish_non_exhaustive()
    }
}

/// What the app tells a page's process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToHost {
    /// Open this page. The first message, sent once.
    Open(Opening),
    /// Load the page again.
    Reload,
}

/// Why a process shows nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostProblem {
    /// Nothing on this computer draws web pages.
    RuntimeMissing,
    /// The page did not load; the process stays.
    NotLoaded,
    /// Something else failed; the process ends.
    Failed,
}

/// What a page's process tells the app.
#[derive(Debug, Clone)]
pub enum FromHost {
    /// It runs. The first message.
    Ready,
    /// It still runs, sent while there is nothing else to say.
    Alive,
    /// The page loaded.
    Loaded,
    /// The page shows nothing.
    Problem(HostProblem),
    /// A picture of the page, rows of straight BGRA.
    Picture(Arc<[u8]>),
}

const OPEN: u8 = 1;
const RELOAD: u8 = 2;
const READY: u8 = 16;
const ALIVE: u8 = 17;
const LOADED: u8 = 18;
const PROBLEM: u8 = 19;
const PICTURE: u8 = 20;

/// Bytes of a picture of `width` by `height`; `None` past the largest.
#[must_use]
pub fn picture_bytes(width: u32, height: u32) -> Option<usize> {
    let side = 1..=MAX_BROWSER_SIDE;
    (side.contains(&width) && side.contains(&height)).then(|| width as usize * height as usize * 4)
}

fn write_message(output: &mut impl Write, tag: u8, body: &[u8]) -> io::Result<()> {
    let length = u32::try_from(body.len())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "a message too long"))?;
    let mut head = [tag, 0, 0, 0, 0];
    head[1..].copy_from_slice(&length.to_le_bytes());
    output.write_all(&head)?;
    output.write_all(body)?;
    output.flush()
}

/// The next message's tag and length; `None` at the end of the pipe.
fn read_head(input: &mut impl Read) -> Result<Option<(u8, usize)>, ProtocolError> {
    let mut head = [0; 5];
    if let Err(error) = input.read_exact(&mut head[..1]) {
        return if error.kind() == io::ErrorKind::UnexpectedEof {
            Ok(None)
        } else {
            Err(error.into())
        };
    }
    input.read_exact(&mut head[1..])?;
    let [tag, a, b, c, d] = head;
    let length =
        usize::try_from(u32::from_le_bytes([a, b, c, d])).map_err(|_| ProtocolError::Malformed)?;
    Ok(Some((tag, length)))
}

fn read_body(input: &mut impl Read, length: usize) -> Result<Vec<u8>, ProtocolError> {
    if length > MAX_BODY {
        return Err(ProtocolError::Malformed);
    }
    let mut body = vec![0; length];
    input.read_exact(&mut body)?;
    Ok(body)
}

impl ToHost {
    /// Write the message.
    pub fn write(&self, output: &mut impl Write) -> io::Result<()> {
        match self {
            Self::Reload => write_message(output, RELOAD, &[]),
            Self::Open(opening) => {
                let mut body = Vec::new();
                for number in [opening.width, opening.height, opening.fps] {
                    body.extend(number.to_le_bytes());
                }
                let (kind, page) = match &opening.page {
                    BrowserPage::Address(address) => (0, address),
                    BrowserPage::File(file) => (1, file),
                };
                body.push(kind);
                for text in [page, &opening.css, &opening.profile] {
                    let length = u32::try_from(text.len()).unwrap_or(u32::MAX);
                    body.extend(length.to_le_bytes());
                    body.extend(text.as_bytes());
                }
                if body.len() > MAX_BODY {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "a message too long",
                    ));
                }
                write_message(output, OPEN, &body)
            }
        }
    }

    /// Read the next message; `None` once the app closed the pipe.
    pub fn read(input: &mut impl Read) -> Result<Option<Self>, ProtocolError> {
        let Some((tag, length)) = read_head(input)? else {
            return Ok(None);
        };
        let body = read_body(input, length)?;
        match tag {
            RELOAD if body.is_empty() => Ok(Some(Self::Reload)),
            OPEN => Opening::parse(&body)
                .map(|opening| Some(Self::Open(opening)))
                .ok_or(ProtocolError::Malformed),
            _ => Err(ProtocolError::Malformed),
        }
    }
}

impl Opening {
    fn parse(mut body: &[u8]) -> Option<Self> {
        fn number(body: &mut &[u8]) -> Option<u32> {
            let (head, rest) = body.split_first_chunk::<4>()?;
            *body = rest;
            Some(u32::from_le_bytes(*head))
        }
        fn text(body: &mut &[u8]) -> Option<String> {
            let length = usize::try_from(number(body)?).ok()?;
            let (head, rest) = body.split_at_checked(length)?;
            *body = rest;
            String::from_utf8(head.to_vec()).ok()
        }
        let (width, height, fps) = (number(&mut body)?, number(&mut body)?, number(&mut body)?);
        picture_bytes(width, height).filter(|_| (1..=1000).contains(&fps))?;
        let (kind, rest) = body.split_first()?;
        body = rest;
        let page = text(&mut body)?;
        let page = match kind {
            0 => BrowserPage::Address(page),
            1 => BrowserPage::File(page),
            _ => return None,
        };
        let opening = Self {
            page,
            width,
            height,
            fps,
            css: text(&mut body)?,
            profile: text(&mut body)?,
        };
        body.is_empty().then_some(opening)
    }
}

/// Most pictures of a page whose memory is kept for the next ones: the one
/// shown, and those the views still hold.
const KEPT: usize = 3;

/// The memory of the last pictures of a page that moves.
#[derive(Debug, Default)]
pub struct Pictures(Vec<Arc<[u8]>>);

impl Pictures {
    /// Memory for `length` bytes, not cleared: that of a picture nothing
    /// shows any more, else new.
    fn room(&mut self, length: usize) -> Arc<[u8]> {
        self.0.retain(|kept| kept.len() == length);
        let free = self
            .0
            .iter_mut()
            .position(|kept| Arc::get_mut(kept).is_some());
        match free {
            Some(at) => self.0.swap_remove(at),
            // One allocation, the one the frame keeps.
            None => std::iter::repeat_n(0, length).collect(),
        }
    }

    fn keep(&mut self, picture: &Arc<[u8]>) {
        if self.0.len() < KEPT {
            self.0.push(Arc::clone(picture));
        }
    }
}

impl FromHost {
    /// Write the message.
    pub fn write(&self, output: &mut impl Write) -> io::Result<()> {
        match self {
            Self::Ready => write_message(output, READY, GREETING),
            Self::Alive => write_message(output, ALIVE, &[]),
            Self::Loaded => write_message(output, LOADED, &[]),
            Self::Problem(problem) => {
                let code = match problem {
                    HostProblem::RuntimeMissing => 0,
                    HostProblem::NotLoaded => 1,
                    HostProblem::Failed => 2,
                };
                write_message(output, PROBLEM, &[code])
            }
            Self::Picture(rows) => Self::write_picture(output, rows),
        }
    }

    /// Write a picture from its rows, without a copy.
    pub fn write_picture(output: &mut impl Write, rows: &[u8]) -> io::Result<()> {
        write_message(output, PICTURE, rows)
    }

    /// Read the next message of a process asked for pictures of
    /// `picture` bytes; `None` once it closed the pipe.
    pub fn read(input: &mut impl Read, picture: usize) -> Result<Option<Self>, ProtocolError> {
        Self::read_into(input, picture, &mut Pictures::default())
    }

    /// [`read`](Self::read), a picture taking the memory of one of `kept`
    /// nothing shows any more. A page that stands still has none kept.
    pub fn read_into(
        input: &mut impl Read,
        picture: usize,
        kept: &mut Pictures,
    ) -> Result<Option<Self>, ProtocolError> {
        let Some((tag, length)) = read_head(input)? else {
            return Ok(None);
        };
        if tag == PICTURE {
            if length != picture {
                return Err(ProtocolError::Malformed);
            }
            let mut rows = kept.room(length);
            if let Some(rows) = Arc::get_mut(&mut rows) {
                input.read_exact(rows)?;
            }
            kept.keep(&rows);
            return Ok(Some(Self::Picture(rows)));
        }
        let body = read_body(input, length)?;
        match (tag, body.as_slice()) {
            (READY, GREETING) => Ok(Some(Self::Ready)),
            (ALIVE, []) => {
                // Nothing changed for a while.
                *kept = Pictures::default();
                Ok(Some(Self::Alive))
            }
            (LOADED, []) => Ok(Some(Self::Loaded)),
            (PROBLEM, [0]) => Ok(Some(Self::Problem(HostProblem::RuntimeMissing))),
            (PROBLEM, [1]) => Ok(Some(Self::Problem(HostProblem::NotLoaded))),
            (PROBLEM, [2]) => Ok(Some(Self::Problem(HostProblem::Failed))),
            _ => Err(ProtocolError::Malformed),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opening() -> Opening {
        Opening {
            page: BrowserPage::Address("https://overlay.example/é?token=secret".into()),
            width: 640,
            height: 360,
            fps: 30,
            css: "body { color: red; }\n".into(),
            profile: "somewhere".into(),
        }
    }

    fn sent(message: &ToHost) -> Vec<u8> {
        let mut bytes = Vec::new();
        message.write(&mut bytes).unwrap();
        bytes
    }

    #[test]
    fn what_the_app_says_reads_back() {
        let file = Opening {
            page: BrowserPage::File("/srv/a.html".into()),
            ..opening()
        };
        let messages = [ToHost::Open(opening()), ToHost::Reload, ToHost::Open(file)];
        let bytes: Vec<u8> = messages.iter().flat_map(sent).collect();
        let mut input = bytes.as_slice();
        for message in &messages {
            assert_eq!(ToHost::read(&mut input).unwrap().as_ref(), Some(message));
        }
        assert!(ToHost::read(&mut input).unwrap().is_none());
    }

    #[test]
    fn a_message_cut_short_or_changed_is_never_an_opening_in_disguise() {
        let whole = sent(&ToHost::Open(opening()));
        for end in 1..whole.len() {
            assert!(ToHost::read(&mut &whole[..end]).is_err(), "cut at {end}");
        }
        let mut longer = whole.clone();
        longer.push(0);
        longer[1] = longer[1].wrapping_add(1);
        assert!(ToHost::read(&mut longer.as_slice()).is_err());
        let huge = [OPEN, 0xFF, 0xFF, 0xFF, 0x7F];
        assert!(matches!(
            ToHost::read(&mut huge.as_slice()),
            Err(ProtocolError::Malformed)
        ));
        for (width, height) in [(0, 10), (10, MAX_BROWSER_SIDE + 1)] {
            let wrong = Opening {
                width,
                height,
                ..opening()
            };
            assert!(ToHost::read(&mut sent(&ToHost::Open(wrong)).as_slice()).is_err());
        }
    }

    #[test]
    fn a_picture_is_taken_only_at_the_size_asked() {
        let rows: Vec<u8> = (0..32).collect();
        let mut bytes = Vec::new();
        FromHost::Ready.write(&mut bytes).unwrap();
        FromHost::write_picture(&mut bytes, &rows).unwrap();
        FromHost::Problem(HostProblem::NotLoaded)
            .write(&mut bytes)
            .unwrap();
        let mut input = bytes.as_slice();
        assert!(matches!(
            FromHost::read(&mut input, 32).unwrap(),
            Some(FromHost::Ready)
        ));
        let Some(FromHost::Picture(back)) = FromHost::read(&mut input, 32).unwrap() else {
            panic!("a picture");
        };
        assert_eq!(&*back, rows.as_slice());
        assert!(matches!(
            FromHost::read(&mut input, 32).unwrap(),
            Some(FromHost::Problem(HostProblem::NotLoaded))
        ));
        assert!(FromHost::read(&mut input, 32).unwrap().is_none());

        let mut other = Vec::new();
        FromHost::write_picture(&mut other, &rows).unwrap();
        for picture in [0, 31, 33] {
            assert!(matches!(
                FromHost::read(&mut other.as_slice(), picture),
                Err(ProtocolError::Malformed)
            ));
        }
    }

    #[test]
    fn a_picture_takes_the_memory_of_one_nobody_shows() {
        let mut said = Vec::new();
        for value in 1..=4_u8 {
            FromHost::write_picture(&mut said, &[value; 8]).unwrap();
        }
        FromHost::Alive.write(&mut said).unwrap();
        let mut input = said.as_slice();
        let mut kept = Pictures::default();
        let mut next = || match FromHost::read_into(&mut input, 8, &mut kept) {
            Ok(Some(FromHost::Picture(rows))) => rows,
            other => panic!("a picture: {other:?}"),
        };
        let (shown, second) = (next(), next());
        let at = second.as_ptr();
        drop(second);
        let third = next();
        assert_eq!((third.as_ptr(), &*third), (at, &[3; 8][..]));
        assert_eq!(*shown, [1; 8], "still shown");
        assert_eq!(*next(), [4; 8]);
        assert!(matches!(
            FromHost::read_into(&mut input, 8, &mut kept),
            Ok(Some(FromHost::Alive))
        ));
        assert_eq!(Arc::strong_count(&shown), 1, "none is kept");
    }

    #[test]
    fn unknown_bytes_from_a_process_are_refused() {
        for bytes in [
            &[0, 0, 0, 0, 0][..],
            &[ALIVE, 1, 0, 0, 0, 7],
            &[PROBLEM, 1, 0, 0, 0, 9],
            &[READY, 1, 0, 0, 0, b'x'],
            &[ALIVE, 0xFF, 0xFF, 0xFF, 0xFF],
            b"<html>",
        ] {
            assert!(FromHost::read(&mut &*bytes, 16).is_err(), "{bytes:?}");
        }
    }

    #[test]
    fn the_debug_text_holds_no_address() {
        let text = format!("{:?}", ToHost::Open(opening()));
        assert!(!text.contains("secret") && !text.contains("somewhere"));
    }
}

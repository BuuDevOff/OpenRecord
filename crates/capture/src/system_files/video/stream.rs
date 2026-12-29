//! The pictures of a container, one after another, as the scenes ask for
//! them.

use std::collections::VecDeque;
use std::sync::Arc;

use openrecord_application::ports::program::{VideoFileInfo, VideoFilePicture, VideoFileStream};
use openrecord_media_core::{ColorSpace, HdrMetadata, PixelFormat, Timestamp, VideoFrame};
use tracing::{debug, warn};

use super::super::media::{Colour, Container, Trouble};
use super::super::refusals;
use super::yuv::LetGo;
use super::{colour, Painter, Picture, PictureDecoder};

/// Shown when pictures stop.
pub(crate) const NOT_READ: &str = "The video file could not be read.";

/// Shown when a file cannot be sought in.
pub(crate) const NOT_FROM_THERE: &str = "The video file cannot be read from there.";

/// Packets in a row that may be damaged before the file is given up.
const MOST_DAMAGED: u32 = 120;

/// The decoded pictures of a file, in the order they are shown.
pub(crate) trait Pictures {
    /// The next one.
    fn read(&mut self) -> Result<Option<Picture>, String>;

    /// How long the picture at `at` shows, when the file says. Asked once
    /// for each picture shown.
    fn duration(&mut self, at: i64) -> Option<u64>;

    /// Go to the picture shown at `at`, or to one before it.
    fn seek(&mut self, at: i64) -> Result<(), String>;
}

/// The first video track of a container.
struct Decoded {
    container: Box<dyn Container>,
    track: usize,
    decoder: Box<dyn PictureDecoder>,
    /// How long the pictures of the packets given last, by their time.
    lasts: VecDeque<(i64, u64)>,
    /// A packet decoding can start at is waited for.
    waits: bool,
    ended: bool,
    damaged: u32,
    /// Taken off every time: what the network sends does not start at 0.
    base: i64,
}

/// The video of a file or of the network as the scenes read it.
pub(crate) struct Stream<P> {
    pictures: P,
    colour: Colour,
    painter: Painter,
    info: VideoFileInfo,
    base: i64,
    /// A picture read ahead of its turn.
    ahead: Option<Picture>,
    seek_to: Option<i64>,
    /// The memory of its pictures, used again while it is open.
    _pictures: LetGo,
}

/// The sentence for a container that does not open.
pub(crate) fn refusal(trouble: &Trouble) -> String {
    match trouble {
        Trouble::Unknown => refusals::UNKNOWN_KIND.to_owned(),
        Trouble::Damaged(what) => {
            warn!(what, "a video file cannot be read");
            "The video could not be opened.".to_owned()
        }
        Trouble::Io(error) => {
            warn!(kind = %error.kind(), "reading a video file failed");
            NOT_READ.to_owned()
        }
    }
}

/// The pictures of the first video track of `container`. The first is
/// decoded: it tells their size, and that they can be.
pub(crate) fn open(
    container: Box<dyn Container>,
    live: bool,
) -> Result<impl VideoFileStream + Send, String> {
    let tracks = container.tracks();
    let has_audio = tracks.iter().any(|track| !track.codec.is_video());
    let track = tracks.iter().position(|track| track.codec.is_video());
    let track = track.ok_or("This file has no video.")?;
    let about = &tracks[track];
    let decoder = super::open(about)?;
    let (colour, hdr) = (about.colour, about.hdr);
    let codec = about.codec;
    let duration_ns = container.length_ns();
    let mut pictures = Decoded {
        container,
        track,
        decoder,
        lasts: VecDeque::new(),
        waits: true,
        ended: false,
        damaged: 0,
        base: 0,
    };
    let first = pictures.read()?.ok_or_else(|| {
        if pictures.damaged > 0 {
            refusals::no_decoder(codec.name())
        } else {
            "The video could not be opened.".to_owned()
        }
    })?;
    if live {
        pictures.base = first.at;
    }
    let base = pictures.base;
    let mut stream = Stream::new(pictures, first, colour, hdr, (duration_ns, has_audio));
    stream.base = base;
    Ok(stream)
}

impl Decoded {
    /// A few damaged packets are left out.
    fn fault(&mut self, what: &'static str) -> Result<(), String> {
        debug!(what, "a packet of a video could not be decoded");
        self.damaged += 1;
        if self.damaged > MOST_DAMAGED {
            warn!(what, "a video cannot be decoded");
            return Err(NOT_READ.to_owned());
        }
        Ok(())
    }
}

impl Pictures for Decoded {
    fn read(&mut self) -> Result<Option<Picture>, String> {
        loop {
            match self.decoder.receive() {
                Ok(Some(picture)) => {
                    self.damaged = 0;
                    let at = picture.at - self.base;
                    let lasts = self.lasts.iter().find(|&&(time, _)| time == picture.at);
                    let lasts = lasts.map_or(0, |&(_, lasts)| lasts);
                    if at < 0 && at.saturating_add_unsigned(lasts) <= 0 {
                        // Decoded for those after it, never shown.
                        continue;
                    }
                    return Ok(Some(picture));
                }
                Ok(None) if self.ended => return Ok(None),
                Ok(None) => {}
                Err(what) => self.fault(what)?,
            }
            let next = self.container.next(self.track);
            let Some(packet) = next.map_err(|trouble| {
                match trouble {
                    Trouble::Io(error) => warn!(kind = %error.kind(), "reading a video failed"),
                    Trouble::Damaged(what) => warn!(what, "a video is damaged"),
                    Trouble::Unknown => {}
                }
                NOT_READ.to_owned()
            })?
            else {
                self.ended = true;
                if let Err(what) = self.decoder.finish() {
                    debug!(what, "the end of a video could not be decoded");
                }
                continue;
            };
            if std::mem::take(&mut self.waits) && !packet.key {
                self.waits = true;
                continue;
            }
            if let Some(lasts) = packet.lasts {
                if self.lasts.len() >= 256 {
                    self.lasts.pop_front();
                }
                self.lasts.push_back((packet.at, lasts));
            }
            if let Err(what) = self.decoder.send(&packet) {
                self.fault(what)?;
            }
        }
    }

    fn duration(&mut self, at: i64) -> Option<u64> {
        let place = self.lasts.iter().position(|&(time, _)| time == at)?;
        self.lasts.remove(place).map(|(_, lasts)| lasts)
    }

    fn seek(&mut self, at: i64) -> Result<(), String> {
        self.container.seek(self.track, at).map_err(|trouble| {
            let _ = refusal(&trouble);
            NOT_FROM_THERE.to_owned()
        })?;
        self.decoder.reset();
        self.lasts.clear();
        self.waits = true;
        self.ended = false;
        Ok(())
    }
}

impl<P: Pictures> Stream<P> {
    /// `pictures`, the first of which was read, in a file `length` long and
    /// that has sound or not.
    pub(crate) fn new(
        pictures: P,
        first: Picture,
        colour: Colour,
        hdr: HdrMetadata,
        (duration_ns, has_audio): (Option<u64>, bool),
    ) -> Self {
        Self {
            pictures,
            colour,
            painter: Painter::new(hdr),
            info: VideoFileInfo {
                width: first.size.0,
                height: first.size.1,
                duration_ns,
                has_audio,
            },
            base: 0,
            ahead: Some(first),
            seek_to: None,
            _pictures: LetGo,
        }
    }

    /// The next picture in order: one read ahead first.
    fn next_raw(&mut self) -> Result<Option<Picture>, String> {
        match self.ahead.take() {
            Some(picture) => Ok(Some(picture)),
            None => self.pictures.read(),
        }
    }

    /// `picture` as the scenes draw it.
    fn drawn(&mut self, picture: &Picture) -> Result<VideoFilePicture, String> {
        const UNREADABLE: &str = "A picture of the video could not be read.";
        if picture.size != (self.info.width, self.info.height) {
            warn!("a video changed its size");
            return Err(NOT_READ.to_owned());
        }
        let duration_ns = self.pictures.duration(picture.at);
        // The codec's own headers are right where a container is not, but
        // often say nothing.
        let space = colour::space(self.colour.or(picture.colour), picture.size.1);
        let planes = picture.surface.planes().ok_or(UNREADABLE)?;
        let data = self.painter.paint(&planes, picture.size, space);
        let at_ns = u64::try_from(picture.at - self.base).unwrap_or(0);
        Ok(VideoFilePicture {
            at_ns,
            duration_ns,
            frame: frame(data.ok_or(UNREADABLE)?, picture.size, at_ns),
        })
    }
}

/// Opaque BGRA rows as a frame shown at `at_ns`.
pub(crate) fn frame(data: Arc<[u8]>, (width, height): (u32, u32), at_ns: u64) -> VideoFrame {
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width,
        height,
        stride: width * 4,
        data,
        color_space: ColorSpace::SRGB,
        pts: Timestamp::from_nanos(i64::try_from(at_ns).unwrap_or(i64::MAX)),
    }
}

impl<P: Pictures> VideoFileStream for Stream<P> {
    fn info(&self) -> VideoFileInfo {
        self.info
    }

    fn next_picture(&mut self) -> Result<Option<VideoFilePicture>, String> {
        let picture = match self.seek_to.take() {
            None => self.next_raw()?,
            Some(target) => {
                let target = target.saturating_add(self.base);
                // Up to the last picture that starts at the target or
                // before; the one after it is kept for the next call.
                let mut held = self.next_raw()?;
                while held.as_ref().is_some_and(|current| current.at < target) {
                    match self.pictures.read()? {
                        None => break,
                        Some(next) if next.at > target => {
                            self.ahead = Some(next);
                            break;
                        }
                        Some(next) => held = Some(next),
                    }
                }
                held
            }
        };
        picture.map(|picture| self.drawn(&picture)).transpose()
    }

    fn seek(&mut self, at_ns: u64) -> Result<(), String> {
        let at = i64::try_from(at_ns).unwrap_or(i64::MAX);
        self.pictures.seek(at)?;
        self.ahead = None;
        self.seek_to = Some(at);
        Ok(())
    }

    /// The pictures before `at_ns` are decoded, for those after them, but
    /// neither read back nor converted.
    fn skip_to(&mut self, at_ns: u64) {
        let at = i64::try_from(at_ns).unwrap_or(i64::MAX);
        self.seek_to = Some(self.seek_to.map_or(at, |wanted| wanted.max(at)));
    }
}

//! A slideshow source's input (ADR-0165): which image shows comes from
//! [`Slideshow::at`], a pure function of the time since the input opened
//! on the clock the inputs were given, so the preview and the program
//! canvas show the same image for the same clock.
//!
//! A folder is listed once, on a thread of its own, by the
//! [`ImageFolderReader`]. Images are decoded one at a time on a helper
//! thread, only those shown, fading in or coming next, and at most
//! [`KEPT`] stay decoded: a slideshow of a thousand images holds three.
//! The slideshow takes the size of the first image it shows, at most
//! [`LARGEST`]; every other image is fit inside that size, centred, with
//! transparent bars, so a fade mixes two frames of one size and an item
//! keeps its size from one image to the next. An image that cannot be
//! decoded is skipped: the previous one stays on screen.
//! Its settings are followed while it plays ([`Player::follow`]).

mod edit;

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use crossbeam_channel::{Receiver, TryRecvError};
use openrecord_domain::scene::limits::MAX_SLIDES;
use openrecord_domain::source::{SlideAt, Slides, Slideshow};
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};
use tracing::warn;

use crate::ports::program::{ImageFolderReader, StillImageLoader};

/// Most images kept decoded: the one shown, the one fading in or coming
/// next, and one more while the slideshow moves on.
const KEPT: usize = 3;

/// Largest size a slideshow takes, in pixels: a larger first image is
/// scaled down to fit inside it.
pub(super) const LARGEST: (u32, u32) = (3840, 2160);

/// Steps of a fade: the mix is rounded to 1/256, so a fade redraws at
/// most 256 times however long it lasts.
const MIX_STEPS: u32 = 256;

/// What the folder listing gives back.
type Listed = Result<Vec<PathBuf>, String>;

enum Files {
    /// The folder is being listed.
    Listing(Receiver<Listed>),
    /// The images, in their listed order.
    Listed(Vec<PathBuf>),
    /// None can be shown, and why.
    Failed(String),
}

/// A decode under way.
struct Decoding {
    index: usize,
    result: Receiver<Result<VideoFrame, String>>,
}

/// What the current frame shows: the image, the one fading in and the
/// fade's step.
type Showing = (usize, Option<usize>, u32);

/// A running slideshow.
pub(super) struct Player {
    show: Slideshow,
    seed: u64,
    started: Timestamp,
    images: Arc<dyn StillImageLoader>,
    files: Files,
    /// The slideshow's size, once its first image is decoded.
    size: Option<(u32, u32)>,
    decoded: HashMap<usize, VideoFrame>,
    /// Images that could not be decoded, and why.
    failed: HashMap<usize, String>,
    decoding: Option<Decoding>,
    showing: Option<Showing>,
    frame: Option<VideoFrame>,
    /// The pictures of the fade under way, written over once nothing shows
    /// them any more.
    mixed: Mixed,
}

impl Player {
    /// Start `show` at `started`; `seed` draws its shuffled orders.
    /// Without `folders`, a folder slideshow says it cannot be read.
    pub(super) fn open(
        show: &Slideshow,
        seed: u64,
        started: Timestamp,
        images: Arc<dyn StillImageLoader>,
        folders: Option<&Arc<dyn ImageFolderReader>>,
    ) -> Self {
        let files = match &show.slides {
            Slides::Files(files) if files.is_empty() => {
                Files::Failed("Choose the slideshow's images.".into())
            }
            Slides::Files(files) => Files::Listed(files.iter().map(PathBuf::from).collect()),
            Slides::Folder(folder) => match folders {
                None => Files::Failed("Slideshow folders are not read in this build.".into()),
                Some(folders) => list(Arc::clone(folders), PathBuf::from(folder)),
            },
        };
        Self {
            show: show.clone(),
            seed,
            started,
            images,
            files,
            size: None,
            decoded: HashMap::new(),
            failed: HashMap::new(),
            decoding: None,
            showing: None,
            frame: None,
            mixed: Mixed::default(),
        }
    }

    /// The frame to draw, once an image is decoded.
    pub(super) fn frame(&self) -> Option<&VideoFrame> {
        self.frame.as_ref()
    }

    /// Why nothing is drawn, while nothing is.
    pub(super) fn problem(&self) -> Option<&str> {
        if self.frame.is_some() {
            return None;
        }
        match &self.files {
            Files::Failed(reason) => Some(reason),
            Files::Listing(_) => None,
            Files::Listed(files) => {
                // Every image failed: say why one of them did.
                (self.failed.len() == files.len())
                    .then(|| self.failed.values().next().map(String::as_str))
                    .flatten()
            }
        }
    }

    /// Move to `now`; `true` when the frame or the problem changed.
    pub(super) fn poll(&mut self, now: Timestamp) -> bool {
        let problem_before = self.problem().map(str::to_owned);
        if let Files::Listing(receiver) = &self.files {
            match receiver.try_recv() {
                Err(TryRecvError::Empty) => return false,
                Err(TryRecvError::Disconnected) => {
                    self.files = Files::Failed("The slideshow folder could not be read.".into());
                }
                Ok(Err(reason)) => self.files = Files::Failed(reason),
                Ok(Ok(files)) if files.is_empty() => {
                    self.files = Files::Failed("The slideshow folder holds no image.".into());
                }
                Ok(Ok(files)) => self.files = Files::Listed(files),
            }
        }
        let count = match &self.files {
            Files::Listed(files) => files.len(),
            _ => return self.problem().map(str::to_owned) != problem_before,
        };
        let elapsed = elapsed_ms(self.started, now);
        let Some(at) = self.show.at(count, elapsed, self.seed) else {
            return false;
        };
        self.take_decoded();
        let wanted = self.wanted(at, count, elapsed);
        self.decode_next(&wanted);
        self.decoded.retain(|index, _| wanted.contains(index));
        let changed = self.compose(at);
        changed || self.problem().map(str::to_owned) != problem_before
    }

    /// The images to keep decoded at `at`: the one shown, the one fading
    /// in, and the next one shown, first to last.
    fn wanted(&self, at: SlideAt, count: usize, elapsed: u64) -> Vec<usize> {
        let mut wanted = vec![at.slide];
        wanted.extend(at.next);
        let later = elapsed.saturating_add(u64::from(self.show.slide_ms));
        if let Some(coming) = self.show.at(count, later, self.seed) {
            wanted.push(coming.slide);
        }
        let mut seen = HashSet::new();
        wanted.retain(|index| seen.insert(*index));
        wanted.truncate(KEPT);
        wanted
    }

    /// Keep what the decode under way delivered.
    fn take_decoded(&mut self) {
        let Some(decoding) = &self.decoding else {
            return;
        };
        let index = decoding.index;
        let result = match decoding.result.try_recv() {
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("The image could not be decoded.".to_owned()),
            Ok(result) => result,
        };
        self.decoding = None;
        match result {
            Ok(frame) => {
                if self.size.is_none() {
                    let (width, height) = frame.size();
                    self.size = Some((width, height));
                }
                self.decoded.insert(index, frame);
            }
            Err(reason) => {
                let total = self.count();
                self.failed
                    .insert(index, format!("Image {} of {total}: {reason}", index + 1));
            }
        }
    }

    fn count(&self) -> usize {
        match &self.files {
            Files::Listed(files) => files.len(),
            _ => 0,
        }
    }

    /// Start decoding the first image of `wanted` not decoded yet, unless
    /// a decode is under way.
    fn decode_next(&mut self, wanted: &[usize]) {
        if self.decoding.is_some() {
            return;
        }
        let Files::Listed(files) = &self.files else {
            return;
        };
        let Some(&index) = wanted
            .iter()
            .find(|index| !self.decoded.contains_key(index) && !self.failed.contains_key(index))
        else {
            return;
        };
        let images = Arc::clone(&self.images);
        let path = files[index].clone();
        let size = self.size;
        let (sender, receiver) = crossbeam_channel::bounded(1);
        let spawned = std::thread::Builder::new()
            .name("openrecord-preview-slide".to_owned())
            .spawn(move || {
                let decoded = images.load(&path).and_then(|frame| match size {
                    Some(size) => fit(&frame, size),
                    None => fit(&frame, first_size(frame.size())),
                });
                let _ = sender.send(decoded);
            });
        match spawned {
            Ok(_) => {
                self.decoding = Some(Decoding {
                    index,
                    result: receiver,
                });
            }
            Err(error) => {
                warn!(%error, "could not start a slideshow helper thread");
                self.failed
                    .insert(index, "The image could not be decoded.".to_owned());
            }
        }
    }

    /// Make the frame `at` shows; `true` when it changed. An image not
    /// decoded yet keeps the previous frame on screen.
    fn compose(&mut self, at: SlideAt) -> bool {
        let Some(current) = self.decoded.get(&at.slide) else {
            return false;
        };
        let next = at
            .next
            .and_then(|index| self.decoded.get(&index).map(|frame| (index, frame)));
        let step = u32::from(at.mix_per_mille) * MIX_STEPS / 1000;
        let showing = match next {
            Some((index, _)) if step > 0 => (at.slide, Some(index), step),
            _ => (at.slide, None, 0),
        };
        if self.showing == Some(showing) {
            return false;
        }
        let frame = match next {
            Some((_, incoming)) if step > 0 => self.mixed.mix(current, incoming, step),
            _ => {
                self.mixed = Mixed::default();
                Some(current.clone())
            }
        };
        let Some(frame) = frame else {
            return false;
        };
        self.showing = Some(showing);
        self.frame = Some(frame);
        true
    }
}

/// List `folder` on a helper thread.
fn list(folders: Arc<dyn ImageFolderReader>, folder: PathBuf) -> Files {
    let (sender, receiver) = crossbeam_channel::bounded(1);
    let spawned = std::thread::Builder::new()
        .name("openrecord-preview-slides".to_owned())
        .spawn(move || {
            let _ = sender.send(folders.list(&folder, MAX_SLIDES));
        });
    match spawned {
        Ok(_) => Files::Listing(receiver),
        Err(error) => {
            warn!(%error, "could not start a slideshow helper thread");
            Files::Failed("The slideshow folder could not be read.".into())
        }
    }
}

/// Milliseconds from `started` to `now`; 0 when the clock went back.
pub(super) fn elapsed_ms(started: Timestamp, now: Timestamp) -> u64 {
    match (started.as_nanos(), now.as_nanos()) {
        (Ok(started), Ok(now)) => {
            u64::try_from(now.saturating_sub(started) / 1_000_000).unwrap_or(0)
        }
        _ => 0,
    }
}

/// The slideshow's size for a first image of `size`: the same, or
/// scaled down to fit inside [`LARGEST`].
pub(super) fn first_size((width, height): (u32, u32)) -> (u32, u32) {
    let (most_width, most_height) = LARGEST;
    if width <= most_width && height <= most_height {
        return (width.max(1), height.max(1));
    }
    let scale = f64::min(
        f64::from(most_width) / f64::from(width),
        f64::from(most_height) / f64::from(height),
    );
    (scaled(width, scale), scaled(height, scale))
}

/// `side * scale`, rounded, at least 1.
fn scaled(side: u32, scale: f64) -> u32 {
    // Within 1..=side, since 0 < scale <= 1.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let result = (f64::from(side) * scale)
        .round()
        .clamp(1.0, f64::from(side)) as u32;
    result
}

/// The pixels of a CPU frame as BGRA rows without padding, with straight
/// alpha.
fn bgra(frame: &VideoFrame) -> Result<(u32, u32, Cow<'_, [u8]>), String> {
    let VideoFrame::Cpu {
        format,
        width,
        height,
        stride,
        data,
        ..
    } = frame
    else {
        return Err("The image was not decoded into memory.".into());
    };
    let swap = match format {
        PixelFormat::Bgra8 => false,
        PixelFormat::Rgba8 => true,
        _ => return Err("The image was decoded into a format slideshows cannot show.".into()),
    };
    let (width, height) = (*width, *height);
    let row = width as usize * 4;
    let stride = *stride as usize;
    if stride < row || data.len() < stride * (height as usize).saturating_sub(1) + row {
        return Err("The decoded image is incomplete.".into());
    }
    if !swap && stride == row {
        return Ok((width, height, Cow::Borrowed(&data[..row * height as usize])));
    }
    let mut out = Vec::with_capacity(row * height as usize);
    for y in 0..height as usize {
        let line = &data[y * stride..y * stride + row];
        if swap {
            for pixel in line.as_chunks::<4>().0 {
                out.extend_from_slice(&[pixel[2], pixel[1], pixel[0], pixel[3]]);
            }
        } else {
            out.extend_from_slice(line);
        }
    }
    Ok((width, height, Cow::Owned(out)))
}

/// A BGRA frame of `width` × `height` from its rows.
fn frame_of(width: u32, height: u32, data: impl Into<Arc<[u8]>>) -> VideoFrame {
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width,
        height,
        stride: width * 4,
        data: data.into(),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::from_nanos(0),
    }
}

/// `frame` fit inside `size`: scaled to touch two of its edges, aspect
/// kept, centred, transparent around it; BGRA with straight alpha. A
/// frame of that size is only converted to BGRA.
pub(super) fn fit(frame: &VideoFrame, (width, height): (u32, u32)) -> Result<VideoFrame, String> {
    let (source_width, source_height, source) = bgra(frame)?;
    if (source_width, source_height) == (width, height) {
        let VideoFrame::Cpu { data, .. } = frame else {
            return Ok(frame_of(width, height, source));
        };
        return Ok(match source {
            // Its rows are right as they are: they are shared, not copied.
            Cow::Borrowed(rows) if rows.len() == data.len() => {
                frame_of(width, height, Arc::clone(data))
            }
            rows => frame_of(width, height, rows),
        });
    }
    if source_width == 0 || source_height == 0 {
        return Err("The image is empty.".into());
    }
    let scale = f64::min(
        f64::from(width) / f64::from(source_width),
        f64::from(height) / f64::from(source_height),
    );
    let inner_width = scaled_any(source_width, scale).min(width);
    let inner_height = scaled_any(source_height, scale).min(height);
    let left = (width - inner_width) / 2;
    let top = (height - inner_height) / 2;
    let mut out = vec![0_u8; width as usize * height as usize * 4];
    let sample = |x: i64, y: i64| -> [f64; 4] {
        let x = usize::try_from(x.clamp(0, i64::from(source_width) - 1)).unwrap_or(0);
        let y = usize::try_from(y.clamp(0, i64::from(source_height) - 1)).unwrap_or(0);
        let at = (y * source_width as usize + x) * 4;
        let alpha = f64::from(source[at + 3]) / 255.0;
        // Premultiplied, so transparent pixels lend no colour.
        [
            f64::from(source[at]) * alpha,
            f64::from(source[at + 1]) * alpha,
            f64::from(source[at + 2]) * alpha,
            f64::from(source[at + 3]),
        ]
    };
    for y in 0..inner_height {
        let source_y = (f64::from(y) + 0.5) / scale - 0.5;
        let y0 = source_y.floor();
        let fy = source_y - y0;
        // Pixel coordinates, far below i64's range.
        #[allow(clippy::cast_possible_truncation)]
        let y0 = y0 as i64;
        for x in 0..inner_width {
            let source_x = (f64::from(x) + 0.5) / scale - 0.5;
            let x0 = source_x.floor();
            let fx = source_x - x0;
            #[allow(clippy::cast_possible_truncation)]
            let x0 = x0 as i64;
            let corners = [
                (sample(x0, y0), (1.0 - fx) * (1.0 - fy)),
                (sample(x0 + 1, y0), fx * (1.0 - fy)),
                (sample(x0, y0 + 1), (1.0 - fx) * fy),
                (sample(x0 + 1, y0 + 1), fx * fy),
            ];
            let mut sum = [0.0_f64; 4];
            for (pixel, weight) in corners {
                for (total, value) in sum.iter_mut().zip(pixel) {
                    *total += value * weight;
                }
            }
            let at = (((top + y) * width + left + x) as usize) * 4;
            let alpha = sum[3];
            if alpha > 0.0 {
                for channel in 0..3 {
                    out[at + channel] = to_byte(sum[channel] * 255.0 / alpha);
                }
            }
            out[at + 3] = to_byte(alpha);
        }
    }
    Ok(frame_of(width, height, out))
}

/// `side * scale`, rounded, at least 1, for any scale.
fn scaled_any(side: u32, scale: f64) -> u32 {
    // Clamped into u32's range first.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let result = (f64::from(side) * scale)
        .round()
        .clamp(1.0, f64::from(u32::MAX)) as u32;
    result
}

/// A channel value rounded into a byte.
fn to_byte(value: f64) -> u8 {
    // Clamped into a byte's range first.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let byte = value.round().clamp(0.0, 255.0) as u8;
    byte
}

/// Most pictures of a fade kept to be written over: the one shown, and
/// those the views still hold.
const MIXED: usize = 3;

/// The pictures of a fade, whose memory serves the next ones.
#[derive(Default)]
pub(super) struct Mixed(Vec<Arc<[u8]>>);

impl Mixed {
    /// Memory for `len` bytes, not cleared: that of a picture nothing else
    /// holds, else new.
    fn room(&mut self, len: usize) -> Arc<[u8]> {
        self.0.retain(|kept| kept.len() == len);
        let free = self
            .0
            .iter_mut()
            .position(|kept| Arc::get_mut(kept).is_some());
        match free {
            Some(at) => self.0.swap_remove(at),
            None => std::iter::repeat_n(0, len).collect(),
        }
    }

    /// `incoming` mixed over `current` by `step` of [`MIX_STEPS`], both BGRA
    /// of one size with straight alpha; `None` when they differ in size or
    /// format, which [`fit`] rules out.
    pub(super) fn mix(
        &mut self,
        current: &VideoFrame,
        incoming: &VideoFrame,
        step: u32,
    ) -> Option<VideoFrame> {
        let (width, height, from) = bgra(current).ok()?;
        let (other_width, other_height, to) = bgra(incoming).ok()?;
        if (width, height) != (other_width, other_height) {
            return None;
        }
        let mut pixels = self.room(from.len());
        let out = Arc::get_mut(&mut pixels)?;
        let row = (width as usize * 4).max(1);
        for ((out, from), to) in out
            .chunks_exact_mut(row)
            .zip(from.chunks_exact(row))
            .zip(to.chunks_exact(row))
        {
            mix_row(out, from, to, step.min(MIX_STEPS));
        }
        if self.0.len() < MIXED {
            self.0.push(Arc::clone(&pixels));
        }
        Some(frame_of(width, height, pixels))
    }
}

/// Mix a row of `to` over one of `from` by `t` of [`MIX_STEPS`], writing
/// every byte of `out`.
fn mix_row(out: &mut [u8], from: &[u8], to: &[u8], t: u32) {
    let keep = MIX_STEPS - t;
    let alpha_of = |row: &[u8]| {
        let alphas = row.as_chunks::<4>().0.iter();
        alphas.fold(u8::MAX, |all, pixel| all & pixel[3])
    };
    if alpha_of(from) & alpha_of(to) == u8::MAX {
        // Opaque on both sides: what is below, without its divisions, and
        // written for the compiler to mix many bytes at once.
        for ((out, &a), &b) in out.iter_mut().zip(from).zip(to) {
            let mixed = (u32::from(a) * keep + u32::from(b) * t + MIX_STEPS / 2) / MIX_STEPS;
            // At most 255, since it is a weighted mean of bytes.
            *out = mixed.to_le_bytes()[0];
        }
        return;
    }
    for ((pixel, a), b) in out
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(from.as_chunks::<4>().0)
        .zip(to.as_chunks::<4>().0)
    {
        *pixel = mix_pixel(*a, *b, t);
    }
}

/// `b` mixed over `a` by `t` of [`MIX_STEPS`].
fn mix_pixel(a: [u8; 4], b: [u8; 4], t: u32) -> [u8; 4] {
    let keep = MIX_STEPS - t;
    let (alpha_a, alpha_b) = (u32::from(a[3]), u32::from(b[3]));
    // Alpha times MIX_STEPS.
    let alpha = alpha_a * keep + alpha_b * t;
    let mut pixel = [0; 4];
    if alpha == 0 {
        return pixel;
    }
    for channel in 0..3 {
        let premultiplied =
            u32::from(a[channel]) * alpha_a * keep + u32::from(b[channel]) * alpha_b * t;
        // At most 255, since it is a weighted mean of bytes.
        pixel[channel] = u8::try_from((premultiplied + alpha / 2) / alpha).unwrap_or(u8::MAX);
    }
    pixel[3] = u8::try_from((alpha + MIX_STEPS / 2) / MIX_STEPS).unwrap_or(u8::MAX);
    pixel
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opaque_rows_mix_like_single_pixels() {
        let from: Vec<u8> = (0..=u8::MAX).flat_map(|a| [a, a, a, u8::MAX]).collect();
        for b in 0..=u8::MAX {
            let to = [b, b, b, u8::MAX].repeat(256);
            for t in 0..=MIX_STEPS {
                let mut out = vec![7; from.len()];
                mix_row(&mut out, &from, &to, t);
                for (a, pixel) in (0..=u8::MAX).zip(out.as_chunks::<4>().0) {
                    let one = mix_pixel([a, a, a, u8::MAX], [b, b, b, u8::MAX], t);
                    assert_eq!(*pixel, one, "{a} to {b} at {t}");
                }
            }
        }
    }

    #[test]
    fn a_fade_writes_over_a_picture_only_once_nobody_shows_it() {
        let frame = |bgra: [u8; 4]| frame_of(2, 1, bgra.repeat(2));
        let (red, clear) = (frame([0, 0, 255, 255]), frame([0; 4]));
        let data = |frame: &VideoFrame| match frame {
            VideoFrame::Cpu { data, .. } => Arc::clone(data),
            VideoFrame::Gpu { .. } => panic!("in memory"),
        };
        let mut mixed = Mixed::default();
        let shown = mixed.mix(&red, &clear, 64).unwrap();
        let before = data(&shown).to_vec();
        let next = mixed.mix(&red, &clear, 128).unwrap();
        assert_eq!(data(&shown)[..], before, "still shown");
        let at = data(&shown).as_ptr();
        drop((shown, next));
        let again = mixed.mix(&clear, &clear, 128).unwrap();
        assert_eq!(data(&again).as_ptr(), at);
        assert_eq!(data(&again)[..], [0; 8], "nothing of before is left");
    }
}

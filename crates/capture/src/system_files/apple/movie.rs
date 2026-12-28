//! The pictures of a file as AVFoundation decodes them.

use std::path::Path;

use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::AnyObject;
use objc2_av_foundation::{
    AVAsset, AVAssetReader, AVAssetReaderOutput, AVAssetReaderStatus, AVAssetReaderTrackOutput,
    AVAssetTrack, AVMediaCharacteristicContainsHDRVideo, AVMediaType, AVMediaTypeAudio,
    AVMediaTypeVideo,
};
use objc2_core_media::CMSampleBuffer;
use objc2_core_video::kCVPixelBufferPixelFormatTypeKey;
use objc2_foundation::{NSDictionary, NSNumber, NSString, NSURL};
use openrecord_media_core::HdrMetadata;

use super::super::media::Colour;
use super::super::video::stream::{Pictures, Stream, NOT_FROM_THERE, NOT_READ};
use super::super::video::Picture;
use super::pixels::{layout, Pixels};
use super::time::{from_there, nanos};

/// How far before the time asked reading starts again: the picture that
/// shows then may have started earlier.
const BEFORE: i64 = 2_000_000_000;

/// The file at `path` as AVFoundation sees it.
pub(super) fn asset(path: &Path) -> Option<Retained<AVAsset>> {
    let path = std::path::absolute(path).ok()?;
    let url = NSURL::fileURLWithPath(&NSString::from_str(path.to_str()?));
    // SAFETY: a URL of a file; nothing is read before it is asked for.
    Some(unsafe { AVAsset::assetWithURL(&url) })
}

/// The first track of `kind` that can be decoded.
pub(super) fn track(
    asset: &AVAsset,
    kind: Option<&'static AVMediaType>,
) -> Option<Retained<AVAssetTrack>> {
    // Its replacement answers later, on another thread; this waits, on the
    // thread that reads the file.
    #[allow(deprecated)]
    // SAFETY: the kind is a constant of AVFoundation.
    let tracks = unsafe { asset.tracksWithMediaType(kind?) };
    // SAFETY: tracks of a living asset.
    tracks.iter().find(|track| unsafe { track.isDecodable() })
}

/// A reader of `asset` from `at` nanoseconds on, started, that gives
/// `output`.
pub(super) fn reader(
    asset: &AVAsset,
    output: &AVAssetReaderOutput,
    at: i64,
) -> Option<Retained<AVAssetReader>> {
    // SAFETY: the output is new and of a track of `asset`; the reader is
    // set up before it starts, and the range starts at a number.
    unsafe {
        output.setAlwaysCopiesSampleData(false);
        let reader = AVAssetReader::assetReaderWithAsset_error(asset).ok()?;
        if !reader.canAddOutput(output) {
            return None;
        }
        reader.addOutput(output);
        if at > 0 {
            reader.setTimeRange(from_there(at));
        }
        reader.startReading().then_some(reader)
    }
}

/// The next sample of `output`; `None` at the end, or an error when
/// `reader` stopped before.
pub(super) fn next(
    reader: &AVAssetReader,
    output: &AVAssetReaderOutput,
) -> Result<Option<Retained<CMSampleBuffer>>, ()> {
    // SAFETY: the output was added to the reader, which has started.
    let sample = unsafe { output.copyNextSampleBuffer() };
    // SAFETY: as above.
    if sample.is_none() && unsafe { reader.status() } == AVAssetReaderStatus::Failed {
        tracing::warn!("AVFoundation stopped reading a file");
        return Err(());
    }
    Ok(sample)
}

struct Movie {
    asset: Retained<AVAsset>,
    track: Retained<AVAssetTrack>,
    ten: bool,
    length: i64,
    reader: Retained<AVAssetReader>,
    output: Retained<AVAssetReaderOutput>,
    /// How long the last picture read shows, by its time.
    lasts: Option<(i64, u64)>,
}

fn output(track: &AVAssetTrack, ten: bool) -> Retained<AVAssetReaderOutput> {
    // SAFETY: a constant of Core Video.
    let key: &NSString = unsafe { kCVPixelBufferPixelFormatTypeKey }.as_ref();
    let layout = NSNumber::new_u32(layout(ten, false));
    let settings = NSDictionary::<NSString, AnyObject>::from_slices(&[key], &[&layout]);
    // SAFETY: the settings ask for a layout AVFoundation decodes to.
    let output = unsafe {
        AVAssetReaderTrackOutput::assetReaderTrackOutputWithTrack_outputSettings(
            track,
            Some(&settings),
        )
    };
    Retained::into_super(output)
}

/// The video of the file at `path`; `None` when AVFoundation does not
/// decode it either.
pub(super) fn open(path: &Path) -> Option<Stream<impl Pictures>> {
    autoreleasepool(|_| {
        let asset = asset(path)?;
        // SAFETY: constants of AVFoundation.
        let (video, audio, hdr) = unsafe {
            (
                AVMediaTypeVideo,
                AVMediaTypeAudio,
                AVMediaCharacteristicContainsHDRVideo,
            )
        };
        let track = track(&asset, video)?;
        // SAFETY: the characteristic is a constant of AVFoundation.
        let ten = hdr.is_some_and(|hdr| unsafe { track.hasMediaCharacteristic(hdr) });
        let has_audio = self::track(&asset, audio).is_some();
        #[allow(deprecated)]
        // SAFETY: a living asset; this waits, as `track` does.
        let length = nanos(unsafe { asset.duration() });
        let output = output(&track, ten);
        let reader = reader(&asset, &output, 0)?;
        let mut movie = Movie {
            asset,
            track,
            ten,
            length: length.unwrap_or(i64::MAX),
            reader,
            output,
            lasts: None,
        };
        let first = movie.read().ok()??;
        let length = length.and_then(|length| u64::try_from(length).ok());
        let about = (length, has_audio);
        Some(Stream::new(
            movie,
            first,
            Colour::default(),
            HdrMetadata::default(),
            about,
        ))
    })
}

impl Movie {
    /// Read from `at` on.
    fn restart(&mut self, at: i64) -> Option<()> {
        // SAFETY: a started reader may be stopped at any time.
        unsafe { self.reader.cancelReading() };
        self.output = output(&self.track, self.ten);
        self.reader = reader(&self.asset, &self.output, at)?;
        Some(())
    }
}

impl Pictures for Movie {
    fn read(&mut self) -> Result<Option<Picture>, String> {
        autoreleasepool(|_| loop {
            let sample = next(&self.reader, &self.output).map_err(|()| NOT_READ)?;
            let Some(sample) = sample else {
                return Ok(None);
            };
            // SAFETY: a sample just read.
            let (image, at, lasts) = unsafe {
                (
                    sample.image_buffer(),
                    nanos(sample.presentation_time_stamp()),
                    nanos(sample.duration()),
                )
            };
            // Some samples only mark a place.
            let (Some(image), Some(at)) = (image, at) else {
                continue;
            };
            let lasts = lasts.and_then(|lasts| u64::try_from(lasts).ok());
            self.lasts = lasts.filter(|&lasts| lasts > 0).map(|lasts| (at, lasts));
            let pixels = Pixels::new(image);
            return Ok(Some(Picture {
                at,
                size: pixels.size(),
                colour: pixels.colour(),
                surface: Box::new(pixels),
            }));
        })
    }

    fn duration(&mut self, at: i64) -> Option<u64> {
        let (time, lasts) = self.lasts?;
        (time == at).then_some(lasts)
    }

    fn seek(&mut self, at: i64) -> Result<(), String> {
        autoreleasepool(|_| {
            // Past the end, the last picture: some may last longer than
            // `BEFORE`, so the start is where none can be missed.
            let from = at.min(self.length).saturating_sub(BEFORE).max(0);
            self.restart(from).ok_or(NOT_FROM_THERE)?;
            if from == 0 {
                return Ok(());
            }
            let first = self.read()?;
            let missed = first.is_none_or(|first| first.at > at);
            self.restart(if missed { 0 } else { from })
                .ok_or(NOT_FROM_THERE)?;
            Ok(())
        })
    }
}

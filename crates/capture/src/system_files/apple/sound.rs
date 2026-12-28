//! The sound of a file as AVFoundation decodes it: stereo at the engine's
//! rate.

use std::path::Path;

use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::AnyObject;
use objc2_av_foundation::{
    AVAsset, AVAssetReader, AVAssetReaderAudioMixOutput, AVAssetReaderOutput, AVAssetTrack,
    AVMediaTypeAudio,
};
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString};
use openrecord_application::ports::audio_engine::sounds::{DECODED_CHANNELS, DECODED_RATE};

use super::super::media::Trouble;
use super::super::sound::{Runs, Stereo};
use super::movie::{asset, next, reader, track};
use super::time::nanos;

/// `kAudioFormatLinearPCM`.
const LINEAR_PCM: u32 = u32::from_be_bytes(*b"lpcm");

/// Read from a little before the time asked, for decoders that need it.
const BEFORE: i64 = 100_000_000;

#[link(name = "AVFoundation", kind = "framework")]
extern "C" {
    static AVFormatIDKey: &'static NSString;
    static AVSampleRateKey: &'static NSString;
    static AVNumberOfChannelsKey: &'static NSString;
    static AVLinearPCMBitDepthKey: &'static NSString;
    static AVLinearPCMIsBigEndianKey: &'static NSString;
    static AVLinearPCMIsFloatKey: &'static NSString;
    static AVLinearPCMIsNonInterleaved: &'static NSString;
}

pub(super) struct Reading {
    asset: Retained<AVAsset>,
    track: Retained<AVAssetTrack>,
    reader: Retained<AVAssetReader>,
    output: Retained<AVAssetReaderOutput>,
    bytes: Vec<u8>,
}

// SAFETY: AVFoundation's readers and tracks belong to no thread; they are
// used through `&mut` alone, by one at a time.
unsafe impl Send for Reading {}

fn output(track: &AVAssetTrack) -> Retained<AVAssetReaderOutput> {
    // SAFETY: constants of AVFAudio, which AVFoundation contains.
    let keys = unsafe {
        [
            AVFormatIDKey,
            AVSampleRateKey,
            AVNumberOfChannelsKey,
            AVLinearPCMBitDepthKey,
            AVLinearPCMIsBigEndianKey,
            AVLinearPCMIsFloatKey,
            AVLinearPCMIsNonInterleaved,
        ]
    };
    let values = [
        NSNumber::new_u32(LINEAR_PCM),
        NSNumber::new_f64(DECODED_RATE.into()),
        NSNumber::new_u32(DECODED_CHANNELS.into()),
        NSNumber::new_u32(32),
        NSNumber::new_bool(false),
        NSNumber::new_bool(true),
        NSNumber::new_bool(false),
    ];
    let values: [&AnyObject; 7] = std::array::from_fn(|at| values[at].as_ref());
    let settings = NSDictionary::<NSString, AnyObject>::from_slices(&keys, &values);
    let tracks = NSArray::from_slice(&[track]);
    // SAFETY: the settings are whole ones of linear PCM, as this asks.
    let output = unsafe {
        AVAssetReaderAudioMixOutput::assetReaderAudioMixOutputWithAudioTracks_audioSettings(
            &tracks,
            Some(&settings),
        )
    };
    Retained::into_super(output)
}

/// The sound of the file at `path`; `None` when AVFoundation does not
/// decode it either.
pub(super) fn open(path: &Path) -> Option<Reading> {
    autoreleasepool(|_| {
        let asset = asset(path)?;
        // SAFETY: a constant of AVFoundation.
        let track = track(&asset, unsafe { AVMediaTypeAudio })?;
        let output = output(&track);
        let reader = reader(&asset, &output, 0)?;
        Some(Reading {
            asset,
            track,
            reader,
            output,
            bytes: Vec::new(),
        })
    })
}

impl Runs for Reading {
    fn rate(&self) -> u32 {
        DECODED_RATE
    }

    fn next(&mut self, out: &mut Vec<Stereo>) -> Result<Option<i64>, Trouble> {
        autoreleasepool(|_| loop {
            let sample = next(&self.reader, &self.output)
                .map_err(|()| Trouble::Damaged("is not decoded to its end"))?;
            let Some(sample) = sample else {
                return Ok(None);
            };
            // SAFETY: a sample just read.
            let (block, at) = unsafe {
                (
                    sample.data_buffer(),
                    nanos(sample.presentation_time_stamp()),
                )
            };
            let (Some(block), Some(at)) = (block, at) else {
                continue;
            };
            // SAFETY: a block of a living sample.
            self.bytes.resize(unsafe { block.data_length() }, 0);
            if self.bytes.is_empty() {
                continue;
            }
            let to = std::ptr::NonNull::from(self.bytes.as_mut_slice()).cast();
            // SAFETY: `to` has room for the length of the block.
            if unsafe { block.copy_data_bytes(0, self.bytes.len(), to) } != 0 {
                return Err(Trouble::Damaged("has sound that cannot be read"));
            }
            out.extend(self.bytes.as_chunks::<8>().0.iter().map(|frame| {
                let [a, b, c, d, e, f, g, h] = *frame;
                [
                    f32::from_le_bytes([a, b, c, d]),
                    f32::from_le_bytes([e, f, g, h]),
                ]
            }));
            let rate = i128::from(DECODED_RATE);
            let frame = (i128::from(at) * rate + 500_000_000).div_euclid(1_000_000_000);
            return Ok(Some(i64::try_from(frame).unwrap_or(0)));
        })
    }

    fn seek(&mut self, at: i64) -> Result<(), Trouble> {
        autoreleasepool(|_| {
            // SAFETY: a started reader may be stopped at any time.
            unsafe { self.reader.cancelReading() };
            self.output = output(&self.track);
            let from = at.saturating_sub(BEFORE).max(0);
            self.reader = reader(&self.asset, &self.output, from)
                .ok_or(Trouble::Damaged("cannot be sought in"))?;
            Ok(())
        })
    }
}

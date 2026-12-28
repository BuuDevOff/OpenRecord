//! One `AudioConverter` and the packets its callback hands it (macOS).

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::ffi::c_void;
use std::ptr::NonNull;

use objc2_audio_toolbox::{
    kAudioConverterInputChannelLayout, kAudioConverterOutputChannelLayout, AudioConverterDispose,
    AudioConverterFillComplexBuffer, AudioConverterGetProperty, AudioConverterGetPropertyInfo,
    AudioConverterNew, AudioConverterPropertyID, AudioConverterRef, AudioConverterSetProperty,
};
use objc2_core_audio_types::{
    kAudioChannelLayoutTag_AAC_5_1, kAudioChannelLayoutTag_MPEG_3_0_A,
    kAudioChannelLayoutTag_MPEG_4_0_A, kAudioChannelLayoutTag_MPEG_5_0_A,
    kAudioChannelLayoutTag_MPEG_5_1_A, kAudioChannelLayoutTag_MPEG_7_1_A, kAudioFormatFlagIsFloat,
    kAudioFormatFlagIsPacked, kAudioFormatFlagIsSignedInteger, kAudioFormatLinearPCM,
    kAudioFormatMPEG4AAC, AudioBuffer, AudioBufferList, AudioChannelLayout, AudioChannelLayoutTag,
    AudioStreamBasicDescription, AudioStreamPacketDescription,
};

use crate::AAC_FRAME_SAMPLES;

/// What the callback answers when it has nothing more for now.
const NO_DATA_YET: i32 = i32::from_be_bytes(*b"wait");

/// A status of AudioToolbox and what was being done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AtError {
    /// What failed.
    pub context: &'static str,
    /// The status.
    pub status: i32,
}

impl std::fmt::Display for AtError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let code = self.status.to_be_bytes();
        if code
            .iter()
            .all(|byte| byte.is_ascii_graphic() || *byte == b' ')
        {
            let code = String::from_utf8_lossy(&code);
            write!(f, "{}: AudioToolbox status '{code}'", self.context)
        } else {
            write!(f, "{}: AudioToolbox status {}", self.context, self.status)
        }
    }
}

fn checked(context: &'static str, status: i32) -> Result<(), AtError> {
    if status == 0 {
        Ok(())
    } else {
        Err(AtError { context, status })
    }
}

/// Interleaved PCM of 16-bit integers, or of 32-bit floats.
pub fn pcm(rate: u32, channels: u8, float: bool) -> AudioStreamBasicDescription {
    let (flag, bytes) = if float {
        (kAudioFormatFlagIsFloat, 4)
    } else {
        (kAudioFormatFlagIsSignedInteger, 2)
    };
    let frame = bytes * u32::from(channels);
    AudioStreamBasicDescription {
        mSampleRate: f64::from(rate),
        mFormatID: kAudioFormatLinearPCM,
        mFormatFlags: flag | kAudioFormatFlagIsPacked,
        mBytesPerPacket: frame,
        mFramesPerPacket: 1,
        mBytesPerFrame: frame,
        mChannelsPerFrame: u32::from(channels),
        mBitsPerChannel: bytes * 8,
        mReserved: 0,
    }
}

/// AAC-LC in packets of 1024 samples.
pub fn aac(rate: u32, channels: u8) -> AudioStreamBasicDescription {
    AudioStreamBasicDescription {
        mSampleRate: f64::from(rate),
        mFormatID: kAudioFormatMPEG4AAC,
        mFormatFlags: 0,
        mBytesPerPacket: 0,
        mFramesPerPacket: AAC_FRAME_SAMPLES,
        mBytesPerFrame: 0,
        mChannelsPerFrame: u32::from(channels),
        mBitsPerChannel: 0,
        mReserved: 0,
    }
}

/// The order of the PCM channels past stereo, that of the WAVE masks:
/// left, right, centre, LFE, then the others.
fn pcm_layout(channels: u8) -> Option<AudioChannelLayoutTag> {
    match channels {
        3 => Some(kAudioChannelLayoutTag_MPEG_3_0_A),
        4 => Some(kAudioChannelLayoutTag_MPEG_4_0_A),
        5 => Some(kAudioChannelLayoutTag_MPEG_5_0_A),
        6 => Some(kAudioChannelLayoutTag_MPEG_5_1_A),
        8 => Some(kAudioChannelLayoutTag_MPEG_7_1_A),
        _ => None,
    }
}

/// The input the callback hands out.
#[derive(Debug)]
struct Feed {
    /// Samples or an encoded packet. Left alone while the converter may
    /// still read what it was last given, which is until it asks again.
    data: Vec<u8>,
    /// Bytes of `data` handed out.
    given: usize,
    /// Bytes of a frame of samples, or 0 for one encoded packet.
    frame: usize,
    channels: u32,
    /// The packet `data` holds, for encoded input.
    packet: AudioStreamPacketDescription,
    /// No input comes after `data`.
    ended: bool,
}

/// An audio converter with its input.
pub struct Converter {
    raw: AudioConverterRef,
    /// On the heap: the callback receives its address.
    feed: Box<Feed>,
    /// Channels of the output.
    channels: u32,
    /// Set once a conversion failed: the converter may still point at old
    /// input, so it is not used again.
    broken: Option<AtError>,
}

// SAFETY: an audio converter has no thread affinity; `&mut self` keeps its
// calls on one thread at a time, and the callback runs inside them.
unsafe impl Send for Converter {}

impl std::fmt::Debug for Converter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Converter").finish_non_exhaustive()
    }
}

impl Drop for Converter {
    fn drop(&mut self) {
        // SAFETY: the converter this value made, disposed of once.
        unsafe { AudioConverterDispose(self.raw) };
    }
}

impl Converter {
    /// A converter from `from` to `to`, one of which is PCM.
    pub fn new(
        mut from: AudioStreamBasicDescription,
        mut to: AudioStreamBasicDescription,
    ) -> Result<Self, AtError> {
        let mut raw: AudioConverterRef = std::ptr::null_mut();
        // SAFETY: two whole descriptions and a place for the converter,
        // all live for the call.
        let status = unsafe {
            AudioConverterNew(
                NonNull::from(&mut from),
                NonNull::from(&mut to),
                NonNull::from(&mut raw),
            )
        };
        checked("open the AAC converter", status)?;
        Ok(Self {
            raw,
            feed: Box::new(Feed {
                data: Vec::new(),
                given: 0,
                frame: from.mBytesPerFrame as usize,
                channels: from.mChannelsPerFrame,
                packet: AudioStreamPacketDescription {
                    mStartOffset: 0,
                    mVariableFramesInPacket: 0,
                    mDataByteSize: 0,
                },
                ended: false,
            }),
            channels: to.mChannelsPerFrame,
            broken: None,
        })
    }

    /// Set a property whose value is a plain `T`.
    pub fn set<T: Plain>(
        &self,
        context: &'static str,
        property: AudioConverterPropertyID,
        value: &T,
    ) -> Result<(), AtError> {
        let size = u32::try_from(size_of::<T>()).unwrap_or(u32::MAX);
        // SAFETY: `size` bytes of a live value of plain numbers, copied by
        // the call.
        let status = unsafe {
            AudioConverterSetProperty(self.raw, property, size, NonNull::from(value).cast())
        };
        checked(context, status)
    }

    /// Set a property whose value is bytes.
    pub fn set_bytes(
        &self,
        context: &'static str,
        property: AudioConverterPropertyID,
        value: &[u8],
    ) -> Result<(), AtError> {
        let size = u32::try_from(value.len()).unwrap_or(u32::MAX);
        // SAFETY: `size` bytes of a live slice, copied by the call.
        let status = unsafe {
            AudioConverterSetProperty(self.raw, property, size, NonNull::from(value).cast())
        };
        checked(context, status)
    }

    /// Read a property as a list of plain `T`.
    pub fn get<T: Plain>(
        &self,
        context: &'static str,
        property: AudioConverterPropertyID,
    ) -> Result<Vec<T>, AtError> {
        let mut size = 0_u32;
        // SAFETY: a place for the size; whether it can be written is not
        // asked.
        let status = unsafe {
            AudioConverterGetPropertyInfo(self.raw, property, &raw mut size, std::ptr::null_mut())
        };
        checked(context, status)?;
        let mut values = vec![T::default(); size as usize / size_of::<T>()];
        if values.is_empty() {
            return Ok(values);
        }
        let mut read = u32::try_from(size_of_val(values.as_slice())).unwrap_or(0);
        // SAFETY: `read` writable bytes of plain numbers, for which any
        // bytes are a value; the call says how many it wrote.
        let status = unsafe {
            AudioConverterGetProperty(
                self.raw,
                property,
                NonNull::from(&mut read),
                NonNull::from(values.as_mut_slice()).cast(),
            )
        };
        checked(context, status)?;
        values.truncate(read as usize / size_of::<T>());
        Ok(values)
    }

    /// Say the order of the channels of the PCM side and, for 5.1, of the
    /// AAC side; `encoding` when the input is the PCM.
    pub fn set_layouts(&self, channels: u8, encoding: bool) -> Result<(), AtError> {
        let Some(tag) = pcm_layout(channels) else {
            return Ok(());
        };
        let context = "set the channel layout";
        let (ours, theirs) = if encoding {
            (
                kAudioConverterInputChannelLayout,
                kAudioConverterOutputChannelLayout,
            )
        } else {
            (
                kAudioConverterOutputChannelLayout,
                kAudioConverterInputChannelLayout,
            )
        };
        self.set(context, ours, &Layout::of(tag))?;
        if encoding && channels == 6 {
            self.set(context, theirs, &Layout::of(kAudioChannelLayoutTag_AAC_5_1))?;
        }
        Ok(())
    }

    /// Give the converter `data`: whole frames of samples, or one encoded
    /// packet. What it was given before must have been converted, which
    /// [`convert`](Self::convert) giving nothing says.
    pub fn give(&mut self, data: impl Iterator<Item = u8>) {
        let feed = &mut *self.feed;
        feed.data.clear();
        feed.data.extend(data);
        feed.given = 0;
        feed.packet.mDataByteSize = u32::try_from(feed.data.len()).unwrap_or(u32::MAX);
    }

    /// Say that no input follows.
    pub fn end(&mut self) {
        self.feed.ended = true;
    }

    /// Convert into `out` at most `packets` packets: one AAC packet, or
    /// that many frames of samples. The packets and bytes written, or
    /// `None` once the converter wants input it does not have.
    pub fn convert(
        &mut self,
        packets: u32,
        out: &mut [u8],
    ) -> Result<Option<(usize, usize)>, AtError> {
        if let Some(error) = &self.broken {
            return Err(error.clone());
        }
        let mut count = packets;
        let mut list = AudioBufferList {
            mNumberBuffers: 1,
            mBuffers: [AudioBuffer {
                mNumberChannels: self.channels,
                mDataByteSize: u32::try_from(out.len()).unwrap_or(u32::MAX),
                mData: out.as_mut_ptr().cast(),
            }],
        };
        let mut description = AudioStreamPacketDescription {
            mStartOffset: 0,
            mVariableFramesInPacket: 0,
            mDataByteSize: 0,
        };
        let descriptions = if packets == 1 {
            &raw mut description
        } else {
            std::ptr::null_mut()
        };
        // SAFETY: the callback receives the address of `feed`, which lives
        // on the heap as long as the converter and which nothing else
        // touches during the call; one output buffer with its size, and a
        // description when one packet is asked for.
        let status = unsafe {
            AudioConverterFillComplexBuffer(
                self.raw,
                Some(input),
                (&raw mut *self.feed).cast(),
                NonNull::from(&mut count),
                NonNull::from(&mut list),
                descriptions,
            )
        };
        if status != 0 && status != NO_DATA_YET {
            let error = AtError {
                context: "convert the sound",
                status,
            };
            self.broken = Some(error.clone());
            return Err(error);
        }
        let bytes = list.mBuffers[0].mDataByteSize as usize;
        Ok((count > 0).then_some((count as usize, bytes.min(out.len()))))
    }
}

/// The converter asks for `packets` packets of input.
///
/// # Safety
///
/// `user` is the [`Feed`] of the converter, and the other pointers are
/// those AudioToolbox gives.
unsafe extern "C-unwind" fn input(
    _converter: AudioConverterRef,
    packets: NonNull<u32>,
    list: NonNull<AudioBufferList>,
    descriptions: *mut *mut AudioStreamPacketDescription,
    user: *mut c_void,
) -> i32 {
    // SAFETY: the address `convert` gave, whose `Feed` nothing else
    // touches until it returns.
    let feed = unsafe { &mut *user.cast::<Feed>() };
    let left = feed.data.len() - feed.given;
    if left == 0 {
        // SAFETY: AudioToolbox gives places for the count and the buffer.
        unsafe {
            packets.write(0);
            (*list.as_ptr()).mBuffers[0].mDataByteSize = 0;
        }
        return if feed.ended { 0 } else { NO_DATA_YET };
    }
    // SAFETY: as above.
    let asked = unsafe { packets.read() } as usize;
    // One encoded packet, or as many whole frames as asked for.
    let (count, bytes) = left.checked_div(feed.frame).map_or((1, left), |frames| {
        let count = asked.min(frames);
        (count, count * feed.frame)
    });
    // SAFETY: as above; the data stays where it is until the converter
    // asks again, and `given + bytes` is within it.
    unsafe {
        packets.write(u32::try_from(count).unwrap_or(0));
        (*list.as_ptr()).mBuffers[0] = AudioBuffer {
            mNumberChannels: feed.channels,
            mDataByteSize: u32::try_from(bytes).unwrap_or(0),
            mData: feed.data.as_mut_ptr().add(feed.given).cast(),
        };
        if !descriptions.is_null() {
            descriptions.write(&raw mut feed.packet);
        }
    }
    feed.given += bytes;
    0
}

/// A value made of numbers only, without padding: any bytes are one.
///
/// # Safety
///
/// Implemented for `repr(C)` types of integers and floats with no padding.
pub unsafe trait Plain: Copy + Default {}

// SAFETY: a number.
unsafe impl Plain for u8 {}
// SAFETY: a number.
unsafe impl Plain for u32 {}
// SAFETY: two `f64`.
unsafe impl Plain for Range {}
// SAFETY: two `u32`.
unsafe impl Plain for Prime {}
// SAFETY: 32-bit integers and floats only.
unsafe impl Plain for Layout {}

/// `AudioValueRange`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Range {
    /// The lowest value.
    pub least: f64,
    /// The highest value.
    pub most: f64,
}

/// `AudioConverterPrimeInfo`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Prime {
    /// Frames before the first one of the input.
    pub leading: u32,
    /// Frames after the last one.
    pub trailing: u32,
}

/// An `AudioChannelLayout` that names a layout by its tag.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Layout {
    tag: AudioChannelLayoutTag,
    bitmap: u32,
    descriptions: u32,
    first: ([u32; 2], [f32; 3]),
}

impl Layout {
    fn of(tag: AudioChannelLayoutTag) -> Self {
        const { assert!(size_of::<Layout>() == size_of::<AudioChannelLayout>()) };
        Self {
            tag,
            ..Self::default()
        }
    }
}

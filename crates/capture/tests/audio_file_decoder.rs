//! The sound of real files, written into a temporary folder by Windows'
//! own encoders and read back by [`MediaFoundationAudioFiles`]
//! (ADR-0304). No device is opened. A format this Windows has no encoder
//! for (an N edition without the media features) is said and skipped.

#![cfg(target_os = "windows")]
#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::path::{Path, PathBuf};

use openrecord_application::ports::audio_engine::AudioFileDecoder;
use openrecord_capture::audio_file::MediaFoundationAudioFiles;
use windows::core::{Interface, GUID, HSTRING};
use windows::Win32::Media::MediaFoundation::{
    IMFMediaType, IMFSinkWriter, MFAudioFormat_AAC, MFAudioFormat_FLAC, MFAudioFormat_MP3,
    MFAudioFormat_PCM, MFCreateMediaType, MFCreateMemoryBuffer, MFCreateSample,
    MFCreateSinkWriterFromURL, MFMediaType_Audio, MFShutdown, MFStartup,
    MFTranscodeGetAudioOutputAvailableTypes, MFSTARTUP_LITE, MFT_ENUM_FLAG_ALL,
    MF_MT_AUDIO_AVG_BYTES_PER_SECOND, MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_BLOCK_ALIGNMENT,
    MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
    MF_VERSION,
};
use windows::Win32::System::Com::{CoIncrementMTAUsage, CO_MTA_USAGE_COOKIE};

const RATE: u32 = 44_100;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("openrecord-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn pcm(channels: u32) -> windows::core::Result<IMFMediaType> {
    // SAFETY: attributes of a media type this thread owns.
    unsafe {
        let wanted = MFCreateMediaType()?;
        wanted.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        wanted.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
        wanted.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        wanted.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, channels)?;
        wanted.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE)?;
        wanted.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, channels * 2)?;
        wanted.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, channels * 2 * RATE)?;
        Ok(wanted)
    }
}

/// Whether `found` takes 16-bit samples: FLAC is offered at each depth it
/// can keep, and MP3 names none.
fn sixteen_bits(found: &IMFMediaType) -> bool {
    // SAFETY: an attribute of a live media type.
    let bits = unsafe { found.GetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE) };
    bits.map_or(true, |bits| matches!(bits, 0 | 16))
}

/// The first type an encoder of `format` offers for stereo at [`RATE`].
fn encoded(format: GUID) -> Option<IMFMediaType> {
    // SAFETY: Media Foundation runs; the collection's elements are live.
    unsafe {
        let types = MFTranscodeGetAudioOutputAvailableTypes(
            &raw const format,
            MFT_ENUM_FLAG_ALL.0.cast_unsigned(),
            None,
        )
        .ok()?;
        (0..types.GetElementCount().ok()?).find_map(|index| {
            let found: IMFMediaType = types.GetElement(index).ok()?.cast().ok()?;
            let is = |key: &GUID, value| found.GetUINT32(key).is_ok_and(|held| held == value);
            (is(&MF_MT_AUDIO_NUM_CHANNELS, 2)
                && is(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE)
                && sixteen_bits(&found))
            .then_some(found)
        })
    }
}

/// Write `samples`, interleaved stereo, as `format` at `path`. `None`
/// when this Windows has no encoder for it.
fn write(path: &Path, format: GUID, samples: &[i16]) -> Option<()> {
    // SAFETY: balanced by the process's end; the MTA is only kept.
    let _: CO_MTA_USAGE_COOKIE = unsafe { CoIncrementMTAUsage() }.unwrap();
    // SAFETY: balanced below.
    unsafe { MFStartup(MF_VERSION, MFSTARTUP_LITE) }.unwrap();
    let written = encoded(format).map(|target| {
        // SAFETY: every object is live and used from this thread; the
        // buffer is written within the length it was made with.
        unsafe {
            let writer: IMFSinkWriter =
                MFCreateSinkWriterFromURL(&HSTRING::from(path.as_os_str()), None, None).unwrap();
            let stream = writer.AddStream(&target).unwrap();
            writer
                .SetInputMediaType(stream, &pcm(2).unwrap(), None)
                .unwrap();
            writer.BeginWriting().unwrap();
            let mut at = 0_i64;
            for run in samples.chunks(RATE as usize / 5) {
                let bytes = u32::try_from(run.len() * 2).unwrap();
                let buffer = MFCreateMemoryBuffer(bytes).unwrap();
                let mut data = std::ptr::null_mut();
                buffer.Lock(&raw mut data, None, None).unwrap();
                std::ptr::copy_nonoverlapping(run.as_ptr().cast::<u8>(), data, bytes as usize);
                buffer.Unlock().unwrap();
                buffer.SetCurrentLength(bytes).unwrap();
                let sample = MFCreateSample().unwrap();
                sample.AddBuffer(&buffer).unwrap();
                let units = i64::try_from(run.len() / 2).unwrap() * 10_000_000 / i64::from(RATE);
                sample.SetSampleTime(at).unwrap();
                sample.SetSampleDuration(units).unwrap();
                at += units;
                writer.WriteSample(stream, &sample).unwrap();
            }
            writer.Finalize().unwrap();
        }
    });
    // SAFETY: balances the startup above.
    unsafe { MFShutdown() }.unwrap();
    written
}

/// Two seconds: silence, then from the first second on 1 kHz on the left
/// and 3 kHz, half as loud, on the right.
fn signal() -> Vec<i16> {
    (0..RATE * 2)
        .flat_map(|n| {
            let t = f64::from(n) / f64::from(RATE);
            let on = if n < RATE { 0.0 } else { 16_000.0 };
            let tone = |hz: f64| (t * hz * std::f64::consts::TAU).sin();
            #[allow(clippy::cast_possible_truncation)]
            [
                (on * tone(1_000.0)) as i16,
                (on * 0.5 * tone(3_000.0)) as i16,
            ]
        })
        .collect()
}

/// Everything from where `sound` is to its end, by channel.
fn rest(
    sound: &mut dyn openrecord_application::ports::audio_engine::DecodedAudio,
) -> [Vec<f32>; 2] {
    let mut heard = [Vec::new(), Vec::new()];
    let mut buffer = [0.0; 1_024 * 2];
    loop {
        let frames = sound.read(&mut buffer).unwrap();
        for frame in buffer[..frames * 2].as_chunks::<2>().0 {
            heard[0].push(frame[0]);
            heard[1].push(frame[1]);
        }
        if frames < 1_024 {
            return heard;
        }
    }
}

/// The amplitude of `hz` in `samples` at 48 kHz.
fn amplitude(samples: &[f32], hz: f64) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    for (n, &sample) in (0_u32..).zip(samples) {
        let phase = f64::from(n) * hz * std::f64::consts::TAU / 48_000.0;
        re += f64::from(sample) * phase.cos();
        im += f64::from(sample) * phase.sin();
    }
    #[allow(clippy::cast_precision_loss)]
    let count = samples.len() as f64;
    2.0 * re.hypot(im) / count
}

/// The first frame louder than a tenth of the tone.
fn onset(samples: &[f32]) -> usize {
    samples.iter().position(|s| s.abs() > 0.05).unwrap()
}

#[test]
fn compressed_files_are_heard_at_48_khz_in_stereo_and_from_any_frame() {
    let folder = Folder::new("audio-file-decoder");
    let decoder = MediaFoundationAudioFiles::new();
    let signal = signal();
    let mut tried = 0;
    // An MP3 or AAC file starts with its encoder's delay, up to 53 ms.
    for (name, format, delay) in [
        ("tone.mp3", MFAudioFormat_MP3, 2_600),
        ("tone.m4a", MFAudioFormat_AAC, 2_600),
        ("tone.flac", MFAudioFormat_FLAC, 60),
    ] {
        let path = folder.0.join(name);
        if write(&path, format, &signal).is_none() {
            eprintln!("{name}: this Windows has no encoder for it, skipped");
            continue;
        }
        tried += 1;
        let mut sound = decoder.open(&path).unwrap();
        let heard = rest(sound.as_mut());
        assert_eq!(
            sound.read(&mut [0.0; 64]).unwrap(),
            0,
            "{name}: past the end"
        );
        let frames = heard[0].len();
        assert!(
            (95_000..101_500).contains(&frames),
            "{name}: {frames} frames"
        );
        let first = onset(&heard[0]);
        assert!(
            (47_900..48_010 + delay).contains(&first),
            "{name}: heard at {first}"
        );
        let tone = first + 4_800..first + 33_600;
        let left = amplitude(&heard[0][tone.clone()], 1_000.0);
        let right = amplitude(&heard[1][tone.clone()], 3_000.0);
        assert!((0.47..0.51).contains(&left), "{name}: left {left}");
        assert!((0.23..0.26).contains(&right), "{name}: right {right}");
        assert!(amplitude(&heard[1][tone], 1_000.0) < 0.01, "{name}: apart");

        // From 0.9 s, the tone comes 0.1 s later, on the same frame.
        sound.seek(43_200).unwrap();
        let late = rest(sound.as_mut());
        let after = onset(&late[0]) + 43_200;
        assert!(
            after.abs_diff(first) <= 48,
            "{name}: {after} after a seek, {first}"
        );
        // Back to the start, and past the end.
        sound.seek(0).unwrap();
        assert!(
            onset(&rest(sound.as_mut())[0]).abs_diff(first) <= 48,
            "{name}"
        );
        sound.seek(200_000).unwrap();
        assert_eq!(rest(sound.as_mut())[0].len(), 0, "{name}: past the end");
    }
    assert!(tried > 0, "Windows encodes none of the three formats");
}

#[test]
fn a_file_without_sound_is_refused_in_words_that_never_name_it() {
    let folder = Folder::new("audio-file-refused");
    let decoder = MediaFoundationAudioFiles::new();
    let refusal = |path: &Path| decoder.open(path).err().unwrap();
    let missing = folder.0.join("private.mp3");
    assert_eq!(refusal(&missing), "The audio file is missing.");
    assert_eq!(refusal(&folder.0), "This is a folder, not an audio file.");
    let text = folder.0.join("private.txt");
    std::fs::write(&text, "not a sound").unwrap();
    let said = refusal(&text);
    assert!(!said.contains("private"), "{said}");
}

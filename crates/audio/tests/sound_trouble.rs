//! Why a file is not heard, as the engine says it (ADR-0333): files in a
//! temporary folder, a fake decoder, no device.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::ports::audio::{
    AudioDeviceBackend, AudioInputSink, InputPacket, StreamEnd,
};
use openrecord_application::ports::audio_engine::{
    AudioFileDecoder, AudioFileSource, DecodedAudio, SoundProblem, SourceKey,
};
use openrecord_audio::files::{AudioFileBackend, Pacing};
use openrecord_audio::testing::fake_backend::FakeDeviceBackend;
use openrecord_media_core::ManualMediaClock;

const KEY: SourceKey = SourceKey(3);

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let name = format!("openrecord-sound-{name}-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn file(&self, name: &str) -> String {
        let path = self.0.join(name);
        std::fs::write(&path, "not a WAV file").unwrap();
        path.to_str().unwrap().to_owned()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Refuses every file but `song.mp3`, and `torn.mp3`, which it cannot read.
struct Decoder;

struct Silence;

struct Torn;

impl AudioFileDecoder for Decoder {
    fn open(&self, path: &Path) -> Result<Box<dyn DecodedAudio>, String> {
        match path.file_name().and_then(|name| name.to_str()) {
            Some("song.mp3") => Ok(Box::new(Silence)),
            Some("torn.mp3") => Ok(Box::new(Torn)),
            Some("silent.mp4") => Err(SoundProblem::NoSound.reason().to_owned()),
            _ => Err("This system cannot read this kind of file.".to_owned()),
        }
    }
}

impl DecodedAudio for Silence {
    fn read(&mut self, out: &mut [f32]) -> Result<usize, String> {
        out.fill(0.0);
        Ok(out.len() / 2)
    }

    fn seek(&mut self, _frame: u64) -> Result<(), String> {
        Ok(())
    }
}

impl DecodedAudio for Torn {
    fn read(&mut self, _out: &mut [f32]) -> Result<usize, String> {
        Err(SoundProblem::Unreadable.reason().to_owned())
    }

    fn seek(&mut self, _frame: u64) -> Result<(), String> {
        Ok(())
    }
}

#[derive(Debug)]
struct Unheard;

impl AudioInputSink for Unheard {
    fn on_packet(&mut self, _packet: InputPacket<'_>) {}

    fn on_stream_end(&mut self, _end: StreamEnd) {}
}

#[test]
fn a_file_that_opens_and_cannot_be_read_says_so() {
    let folder = Folder::new("torn");
    let backend = AudioFileBackend::new(
        Arc::new(FakeDeviceBackend::new()),
        Arc::new(ManualMediaClock::new()),
        Pacing::Manual,
    );
    backend.set_decoder(Arc::new(Decoder));
    let source = AudioFileSource::new(KEY, folder.file("torn.mp3"), true);
    let endpoint = source.endpoint.clone();
    backend.set_files(vec![source]);
    let stream = backend.open_capture(&endpoint).unwrap();
    let _stream = stream.start(Box::new(Unheard)).unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    let trouble = loop {
        if let Some(trouble) = backend.trouble(KEY) {
            break trouble;
        }
        assert!(Instant::now() < deadline, "its problem is never said");
        std::thread::sleep(Duration::from_millis(2));
    };
    assert_eq!(trouble.problem, SoundProblem::Unreadable);
}

#[test]
fn the_engine_keeps_the_problem_of_the_file_it_tried_last() {
    let folder = Folder::new("trouble");
    let clock = Arc::new(ManualMediaClock::new());
    let devices = Arc::new(FakeDeviceBackend::new());
    let backend = AudioFileBackend::new(devices, clock, Pacing::Manual);
    // Open the file at `path` as the engine does; its problem after that.
    let tried = |path: &str| {
        let source = AudioFileSource::new(KEY, path, false);
        let endpoint = source.endpoint.clone();
        backend.set_files(vec![source]);
        let opened = backend.open_capture(&endpoint).is_ok();
        let trouble = backend.trouble(KEY);
        assert_eq!(opened, trouble.is_none());
        trouble.map(|trouble| {
            assert_eq!(trouble.path, path);
            trouble.problem
        })
    };
    let missing = folder.0.join("gone.wav");
    assert_eq!(
        tried(missing.to_str().unwrap()),
        Some(SoundProblem::Missing)
    );
    // Without a decoder, only WAV files are heard.
    let song = folder.file("song.mp3");
    assert_eq!(tried(&song), Some(SoundProblem::Format));
    backend.set_decoder(Arc::new(Decoder));
    assert_eq!(tried(&song), None);
    assert_eq!(
        tried(&folder.file("silent.mp4")),
        Some(SoundProblem::NoSound)
    );
    assert_eq!(tried(&folder.file("text.txt")), Some(SoundProblem::Format));
    backend.set_files(Vec::new());
    assert_eq!(backend.trouble(KEY), None, "no longer played");
}

//! Record as the app puts it together (ADR-0002, ADR-0084):
//! [`crate::record_control`] over [`super::launcher`], on a volume that
//! fills up. The valve between the writes and the space watch, left out of
//! either launcher, fails here, whatever its own tests say.
//!
//! The scenes are colours composed by WARP and encoded in software; no
//! audio device, display or hardware encoder is opened.

use std::io::{IoSlice, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::muxing::{DataSync, MuxSink, SyncWrite};
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::ports::recorder::{RecorderStatus, RecordingContainer};
use openrecord_application::services::recorder_space::STOPPED_FULL;
use openrecord_application::services::recording::RecordingOutput;
use openrecord_application::services::scene::SceneService;
use openrecord_media_core::{MediaClock, SystemMediaClock};
use openrecord_recovery::{journal_path_for, read_journal};

use super::windows::media_foundation_tests::{program_with, wait_for, Scratch};
use super::windows::software_scene_tests::{program_with_sound, small_canvases, white_corner};
use super::windows::WindowsProgram;
use super::{folder_service, Program};
use crate::sound::{AppAudio, AudioEncoders, NoSound};

fn no_sound() -> Arc<AppAudio> {
    let sound = AppAudio::unavailable(NoSound::NoDevices, AudioEncoders::platform());
    Arc::new(sound)
}

/// The reserve files the space watch holds in `dir`.
fn reserves_in(dir: &Path) -> usize {
    let files = std::fs::read_dir(dir).unwrap();
    let names = files.map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned());
    names
        .filter(|name| name.starts_with(".openrecord-reserve-"))
        .count()
}

/// A volume that may fill up.
#[derive(Clone)]
struct Volume {
    dir: PathBuf,
    full: Arc<AtomicBool>,
    refused: Arc<AtomicU64>,
    written: Arc<AtomicU64>,
}

/// A file on it: once the volume is full its writes fail, writing nothing,
/// for as long as a reserve file holds room beside it.
struct OnVolume {
    inner: MuxSink,
    volume: Volume,
}

impl OnVolume {
    fn check(&self) -> std::io::Result<()> {
        let volume = &self.volume;
        if volume.full.load(Ordering::SeqCst) && reserves_in(&volume.dir) > 0 {
            volume.refused.fetch_add(1, Ordering::SeqCst);
            return Err(std::io::ErrorKind::StorageFull.into());
        }
        Ok(())
    }

    fn count(&self, written: usize) -> usize {
        let bytes = u64::try_from(written).unwrap();
        self.volume.written.fetch_add(bytes, Ordering::SeqCst);
        written
    }
}

impl Write for OnVolume {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.check()?;
        self.inner.write(bytes).map(|written| self.count(written))
    }

    fn write_vectored(&mut self, bytes: &[IoSlice<'_>]) -> std::io::Result<usize> {
        self.check()?;
        let written = self.inner.write_vectored(bytes)?;
        Ok(self.count(written))
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

impl SyncWrite for OnVolume {
    fn sync_data(&mut self) -> std::io::Result<()> {
        self.inner.sync_data()
    }

    fn sync_handle(&self) -> std::io::Result<Option<Box<dyn DataSync>>> {
        self.inner.sync_handle()
    }

    // Overwrites take no new room: never refused.
    fn can_rewrite(&self) -> bool {
        self.inner.can_rewrite()
    }

    fn rewrite_behind(&mut self, distance: u64, bytes: &[u8]) -> std::io::Result<()> {
        self.inner.rewrite_behind(distance, bytes)
    }
}

/// Record with the app's own launcher on `windows`, fill the volume up,
/// and check that the reserve made room to finish the file.
fn records_to_a_full_volume(name: &str, windows: Arc<WindowsProgram>, clock: Arc<dyn MediaClock>) {
    let scratch = Scratch::new(name);
    let volume = Volume {
        dir: scratch.0.join("Open Record"),
        full: Arc::default(),
        refused: Arc::default(),
        written: Arc::default(),
    };
    let mut program = Program::over(windows);
    let on = volume.clone();
    program.volume = Some(Box::new(move || {
        let on = on.clone();
        Box::new(move |output: RecordingOutput| RecordingOutput {
            sink: Box::new(OnVolume {
                inner: output.sink,
                volume: on.clone(),
            }),
            journal: output.journal,
        })
    }));
    let preferences: Arc<dyn PreferencesStore> = Arc::new(InMemoryPreferencesStore::default());
    let recordings = folder_service(Arc::clone(&preferences), Some(volume.dir.clone()), None);
    recordings.choose_recording_container(RecordingContainer::FragmentedMp4);
    let control = crate::record_control(
        |valve| super::launcher(clock, no_sound(), &program, valve, None),
        &preferences,
        &recordings,
        &Arc::default(),
        Arc::new(SceneService::in_memory()),
        crate::notices::stop_notices(&Arc::default()),
    );
    let recorder = control.recorder;

    let media = recorder.start().expect("the recording starts");
    assert_eq!(reserves_in(&volume.dir), 1, "{name}: the reserve is held");
    // The header, then a fragment of pictures at least.
    wait_for("pictures in the file", || {
        volume.written.load(Ordering::SeqCst) > 4_096
    });
    volume.full.store(true, Ordering::SeqCst);
    wait_for("the watch to stop the recording", || {
        matches!(
            recorder.status(),
            RecorderStatus::Ready { problem: Some(ref problem), .. } if problem == STOPPED_FULL
        )
    });
    assert!(volume.refused.load(Ordering::SeqCst) >= 1, "{name}");
    assert_eq!(reserves_in(&volume.dir), 0, "{name}: the reserve stays");
    let file = recorder.stop().expect("the user's stop gets the file");
    assert_eq!(file.path, media);
    assert!(file.complete, "{name}: {file:?}");
    assert!(file.frames > 0, "{name}: {file:?}");
    let data = std::fs::read(&file.path).unwrap();
    assert_eq!(data.len() as u64, file.bytes, "{name}");
    let movie = openrecord_tests::fmp4::read(&data).expect("a readable file");
    assert_eq!(movie.tracks[0].samples.len() as u64, file.frames, "{name}");
    let journal = read_journal(&std::fs::read(journal_path_for(&file.path)).unwrap()).unwrap();
    let finalized = journal.finalized.expect("a final journal record");
    assert_eq!(finalized.committed.bytes_written, file.bytes, "{name}");
}

#[test]
fn a_recording_of_the_app_on_the_program_is_finished_when_its_volume_is_full() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let Some(program) = program_with("full-program", None, &clock) else {
        return;
    };
    assert!(program.records(), "Record runs on the program");
    records_to_a_full_volume("full-program", program, clock);
}

#[test]
fn a_recording_of_the_app_on_its_own_pipeline_is_finished_when_its_volume_is_full() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let program = program_with_sound(white_corner(), &clock, &small_canvases(), None);
    assert!(!program.records(), "Record runs beside the program");
    records_to_a_full_volume("full-own", program, clock);
}

//! Live recordings through the launcher the app uses (ADR-0027): the
//! recorder service, the Windows launcher and the recordings folder,
//! headless. Records the primary display for 5 s into a folder under the
//! system's temporary directory, checks the file and its journal, then
//! deletes them: they hold whatever was on the screen.
//!
//! Needs an interactive Windows desktop session, so the tests are ignored
//! by default:
//!
//! ```text
//! cargo test -p openrecord-desktop --release -- --ignored --nocapture --test-threads=1 live
//! ```
//!
//! `records_with_the_encoder_the_app_picks` takes NVENC H.264 on an
//! NVIDIA GPU, the software path otherwise;
//! `records_with_the_software_encoder` always takes the software path.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::recorder::{Recorder, RecorderStatus};
use openrecord_application::services::recorder::RecorderService;
use openrecord_media_core::{MediaClock, SystemMediaClock};
use openrecord_muxing::scan_fragmented_mp4;
use openrecord_recovery::{journal_path_for, read_journal};

use super::folder_service;
use super::launch::AvLauncher;
use super::system::{DisplayVideo, EncoderChoice};

const RECORD_FOR: Duration = Duration::from_secs(5);

/// The scratch folder, removed with everything in it when the test ends,
/// whether it passed or not.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn record(choice: EncoderChoice, name: &str) {
    let _ = tracing_subscriber::fmt()
        .with_env_filter("info,openrecord=debug")
        .with_test_writer()
        .try_init();
    let scratch = Scratch(
        std::env::temp_dir().join(format!("openrecord-live-{name}-{}", std::process::id())),
    );
    let _ = std::fs::remove_dir_all(&scratch.0);
    // The folder does not exist yet: the first start creates it.
    let folder = scratch.0.join("Open Record");
    let recorder = RecorderService::new(
        // The picture only: this test opens no audio endpoint.
        Arc::new(AvLauncher::new(
            DisplayVideo::new(choice),
            None,
            Arc::new(SystemMediaClock::new()) as Arc<dyn MediaClock>,
        )),
        folder_service(
            Arc::new(InMemoryPreferencesStore::default()),
            Some(folder.clone()),
            None,
        ),
    );

    let probing = Instant::now();
    let RecorderStatus::Ready { setup, .. } = recorder.status() else {
        panic!("nothing can be recorded: {:?}", recorder.status());
    };
    let probe = probing.elapsed();

    let starting = Instant::now();
    let path = recorder.start().expect("the recording starts");
    let start = starting.elapsed();
    assert_eq!(path.parent(), Some(folder.as_path()));
    std::thread::sleep(RECORD_FOR);
    let RecorderStatus::Recording { recorded, .. } = recorder.status() else {
        panic!("not recording: {:?}", recorder.status());
    };
    let stopping = Instant::now();
    let file = recorder.stop().expect("the recording stops");
    let drain = stopping.elapsed();
    let data = std::fs::read(&file.path).expect("read the recording");
    let scan = scan_fragmented_mp4(&data).expect("a fragmented MP4");

    // Printed before the checks, so a failing run still reports.
    let seconds = file.recorded.as_secs_f64();
    let frames = f64::from(u32::try_from(file.frames).unwrap_or(u32::MAX));
    println!(
        "\n== {name} ({} build) ==\nsetup: {setup}\nprobe {probe:?}, start {start:?}, \
         status while recording {:.2} s, stop drained in {drain:?}\n\
         recorded {seconds:.2} s (media clock), {:.2} s in the file; {} frames ({:.1} fps), \
         {} lost; {} bytes, {} fragments; complete: {}",
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        },
        recorded.as_secs_f64(),
        scan.duration.unwrap_or_default().as_secs_f64(),
        file.frames,
        frames / seconds,
        file.dropped,
        file.bytes,
        scan.fragments,
        file.complete,
    );

    assert!(file.complete, "{file:?}");
    assert!(matches!(
        recorder.status(),
        RecorderStatus::Ready {
            last: Some(_),
            problem: None,
            ..
        }
    ));
    assert!(file.frames > 0, "no frame was recorded");
    assert_eq!(file.dropped, 0, "frames were lost");
    assert_eq!(data.len() as u64, file.bytes);
    assert_eq!(scan.readable_len, file.bytes);
    assert_eq!(scan.samples, file.frames);

    let journal = read_journal(&std::fs::read(journal_path_for(&file.path)).expect("journal"))
        .expect("a readable journal");
    let finalized = journal.finalized.expect("a final journal record");
    assert!(finalized.durable);
    assert_eq!(finalized.committed.bytes_written, file.bytes);
    assert_eq!(finalized.committed.samples, file.frames);
    assert_eq!(finalized.committed.fragments, scan.fragments);
    assert_eq!(journal.trailing_bytes, 0);
    println!("journal: final record durable, matches the file");

    let named = file
        .path
        .file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    assert!(named.starts_with("Open Record "), "{named}");
    assert_eq!(
        file.path
            .extension()
            .and_then(|extension| extension.to_str()),
        Some("mp4")
    );
}

#[test]
#[ignore = "records the primary display for 5 s; run by hand, see the module docs"]
fn records_with_the_encoder_the_app_picks() {
    record(EncoderChoice::Auto, "auto");
}

#[test]
#[ignore = "records the primary display for 5 s; run by hand, see the module docs"]
fn records_with_the_software_encoder() {
    record(EncoderChoice::Software, "software");
}

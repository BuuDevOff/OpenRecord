//! Classic MP4 and MOV recordings through the app's own launcher and the
//! wrapper the composition root puts around it (ADR-0264): rav1e AV1 and
//! every routed track in Media Foundation AAC from the synthetic devices,
//! written as fragmented MP4, finished in place at the stop, then read
//! back by the recovery scan and, when they are on `PATH`, by ffprobe and
//! ffmpeg. The MOV recording is paused and resumed on the way. A MOV
//! recording cut as a crash leaves it is repaired, and its copy finished
//! and decoded.

use std::process::Command;

use openrecord_application::ports::recovery::{RecoveryPort, RepairExtent, SessionStatus};
use openrecord_recovery::{FileRecovery, RecoveryConfig};

use super::*;
use crate::recording::finish::FinishingLauncher;

/// The top-level boxes of `data`.
fn top_level(data: &[u8]) -> Vec<String> {
    let mut kinds = Vec::new();
    let mut at = 0;
    while at + 8 <= data.len() {
        let size = match u32::from_be_bytes(data[at..at + 4].try_into().unwrap()) {
            1 => usize::try_from(u64::from_be_bytes(
                data[at + 8..at + 16].try_into().unwrap(),
            ))
            .unwrap(),
            size => usize::try_from(size).unwrap(),
        };
        kinds.push(String::from_utf8_lossy(&data[at + 4..at + 8]).into_owned());
        at += size;
    }
    kinds
}

/// Whether ffprobe and ffmpeg both run.
fn tools_present() -> bool {
    let runs = |tool: &str| {
        Command::new(tool)
            .arg("-version")
            .output()
            .is_ok_and(|output| output.status.success())
    };
    runs("ffprobe") && runs("ffmpeg")
}

/// ffprobe's codec and packets of each stream, and the file's duration.
fn probed(path: &Path) -> (Vec<(String, u64)>, f64) {
    let output = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-count_packets",
            "-show_entries",
            "stream=codec_name,nb_read_packets:format=duration",
            "-of",
            "csv=p=0",
        ])
        .arg(path)
        .output()
        .expect("ffprobe runs");
    assert!(
        output.status.success() && output.stderr.is_empty(),
        "ffprobe: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    let mut lines: Vec<&str> = text.lines().map(str::trim).collect();
    let duration = lines.pop().unwrap().parse().unwrap();
    let streams = lines
        .into_iter()
        .map(|line| {
            let (codec, packets) = line.split_once(',').unwrap();
            (codec.to_owned(), packets.parse().unwrap())
        })
        .collect();
    (streams, duration)
}

/// ffprobe's streams and duration of the finished recording at `path`,
/// and ffmpeg's decode of every stream without an error.
fn read_back(path: &Path, file: &RecordedFile, container: RecordingContainer) {
    let (streams, duration) = probed(path);
    println!(
        "{container}: {streams:?}, {duration} s for {:?} recorded",
        file.recorded
    );
    // Every picture written, then the routed tracks in AAC.
    assert_eq!(streams[0], ("av1".to_owned(), file.frames), "{container}");
    assert!(streams.len() >= 2, "{container}: {streams:?}");
    assert!(
        streams[1..]
            .iter()
            .all(|(codec, packets)| codec == "aac" && *packets > 0),
        "{streams:?}"
    );
    // The file lasts no longer than the time recorded, pauses left
    // out, but for the last AAC packet the sound may run on by; the
    // first picture comes some time after the start.
    let span = file.recorded.as_secs_f64();
    assert!(
        duration > 0.25 && duration <= span + 0.1,
        "{container}: {duration} s in the file, {span} s recorded"
    );
    let decoded = Command::new("ffmpeg")
        .args(["-v", "error", "-xerror", "-i"])
        .arg(path)
        .args(["-map", "0", "-f", "null", "-"])
        .output()
        .expect("ffmpeg runs");
    let errors = String::from_utf8_lossy(&decoded.stderr);
    assert!(
        decoded.status.success() && errors.trim().is_empty(),
        "{container}: {errors}"
    );
}

#[test]
fn classic_recordings_with_their_tracks_are_finished_in_place_and_read_back() {
    if !mf_available() {
        return;
    }
    for (container, brand) in [
        (RecordingContainer::ClassicMp4, *b"isom"),
        (RecordingContainer::Mov, *b"qt  "),
    ] {
        let scratch = Scratch::new(&format!("finished-{container:?}"));
        let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
        let backend = devices();
        let feeder = Feeder::start(backend.clone(), Arc::clone(&clock));
        let audio = Arc::new(
            AppAudio::start(
                engine_parts(&backend, &clock),
                Some(saved_routing(&scratch.0)),
                AudioEncoders::platform(),
            )
            .with_hold_blocks(30_000),
        );
        let launcher = FinishingLauncher::new(Arc::new(AvLauncher::new(
            PatternVideo,
            Some(Arc::clone(&audio)),
            Arc::clone(&clock),
        )));
        let folder = folder_service(
            Arc::new(InMemoryPreferencesStore::default()),
            Some(scratch.0.join("Open Record")),
            None,
        );
        folder.choose_recording_container(container);
        let recorder = RecorderService::new(Arc::new(launcher), folder);
        wait_for_streams(&backend, 2);
        std::thread::sleep(Duration::from_millis(200));

        let path = recorder.start().expect("the recording starts");
        wait_for_a_picture(&path);
        std::thread::sleep(Duration::from_millis(1_500));
        if container == RecordingContainer::Mov {
            recorder.pause().expect("the recording pauses");
            std::thread::sleep(Duration::from_millis(500));
            recorder.resume().expect("the recording resumes");
            std::thread::sleep(Duration::from_millis(1_000));
        }
        let file = recorder.stop().expect("the recording stops");
        assert_eq!(file.path, path);
        assert_eq!(
            crate::stop_media_on_exit(&recorder, &audio, Duration::from_secs(10)),
            (false, true)
        );
        drop(feeder);

        assert!(file.complete, "{container}: {file:?}");
        assert_eq!(
            path.extension().and_then(|e| e.to_str()),
            Some(container.extension())
        );
        let data = std::fs::read(&path).unwrap();
        assert_eq!(top_level(&data), ["ftyp", "mdat", "moov"], "{container}");
        assert_eq!(&data[8..12], &brand, "{container}");
        assert_eq!(file.bytes, data.len() as u64, "{container}");
        let journal = read_journal(&std::fs::read(journal_path_for(&path)).unwrap()).unwrap();
        assert_eq!(
            journal.header.container,
            journal_container(container.journaled())
        );
        assert!(journal.finalized.is_some(), "{container}");

        // The recovery finds nothing to do.
        let recovery = FileRecovery::new(RecoveryConfig {
            recent_window: Duration::ZERO,
            ..RecoveryConfig::default()
        });
        let scan = recovery.scan(&scratch.0.join("Open Record"), &[]).unwrap();
        let session = scan
            .sessions
            .iter()
            .find(|session| session.media == path)
            .expect("the recording is scanned");
        assert_eq!(session.status, SessionStatus::Clean, "{container}");
        assert!(session.problems.is_empty(), "{:?}", session.problems);

        if !tools_present() {
            println!("SKIPPED the ffprobe checks: ffprobe or ffmpeg is not on PATH");
            continue;
        }
        read_back(&path, &file, container);
    }
}

/// Cut `data`, a fragmented MP4, in the middle of its last fragment: what
/// a crash leaves of it.
fn cut_in_last_fragment(data: &[u8]) -> usize {
    let mut at = 0;
    let mut last_moof = 0;
    while at + 8 <= data.len() {
        let size =
            usize::try_from(u32::from_be_bytes(data[at..at + 4].try_into().unwrap())).unwrap();
        if &data[at + 4..at + 8] == b"moof" {
            last_moof = at;
        }
        at += size;
    }
    assert!(last_moof > 0, "no fragment");
    last_moof + (data.len() - last_moof) / 2
}

#[test]
fn an_interrupted_mov_recording_is_repaired_and_its_copy_finishes_and_decodes() {
    if !mf_available() {
        return;
    }
    let scratch = Scratch::new("finished-interrupted");
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let backend = devices();
    let feeder = Feeder::start(backend.clone(), Arc::clone(&clock));
    let audio = Arc::new(
        AppAudio::start(
            engine_parts(&backend, &clock),
            Some(saved_routing(&scratch.0)),
            AudioEncoders::platform(),
        )
        .with_hold_blocks(30_000),
    );
    // The launcher alone: what is on disk until the finish, as a crash
    // leaves it.
    let recorder = recorder_in(
        AvLauncher::new(PatternVideo, Some(Arc::clone(&audio)), Arc::clone(&clock)),
        &scratch.0,
        RecordingContainer::Mov,
    );
    wait_for_streams(&backend, 2);
    std::thread::sleep(Duration::from_millis(200));
    let (file, _) = record(&recorder, Duration::from_secs(2));
    assert_eq!(
        crate::stop_media_on_exit(&recorder, &audio, Duration::from_secs(10)),
        (false, true)
    );
    drop(feeder);
    assert!(file.complete);

    // The crash: the file cut in its last fragment, the journal without
    // its final record.
    let data = std::fs::read(&file.path).unwrap();
    std::fs::write(&file.path, &data[..cut_in_last_fragment(&data)]).unwrap();
    let journal_path = journal_path_for(&file.path);
    let journal = std::fs::read(&journal_path).unwrap();
    let records: Vec<&[u8]> = journal.split_inclusive(|byte| *byte == b'\n').collect();
    std::fs::write(&journal_path, records[..records.len() - 1].concat()).unwrap();

    let recovery = FileRecovery::new(RecoveryConfig {
        recent_window: Duration::ZERO,
        ..RecoveryConfig::default()
    });
    let scan = recovery.scan(&scratch.0.join("Open Record"), &[]).unwrap();
    let session = scan
        .sessions
        .iter()
        .find(|session| session.media == file.path)
        .expect("the recording is scanned");
    assert_eq!(session.status, SessionStatus::Recoverable);
    let (_canceller, cancel) = openrecord_application::cancellation::cancellation_pair();
    let output = recovery
        .repair(session, RepairExtent::AllComplete, &cancel)
        .unwrap();
    let validation = recovery.validate(session, &output.output, &cancel).unwrap();
    assert!(validation.passed, "{:?}", validation.mismatches);
    assert_eq!(
        output.output.extension().and_then(|e| e.to_str()),
        Some("mov")
    );

    // The copy finishes as the MOV that was chosen.
    let done = crate::recording::finish::finish(
        &output.output,
        openrecord_muxing::ClassicFlavor::QuickTime,
    )
    .expect("the copy finishes");
    assert!(!done.already);
    let copy = std::fs::read(&output.output).unwrap();
    assert_eq!(top_level(&copy), ["ftyp", "mdat", "moov"]);
    assert_eq!(&copy[8..12], b"qt  ");
    if !tools_present() {
        println!("SKIPPED the ffprobe checks: ffprobe or ffmpeg is not on PATH");
        return;
    }
    let (streams, duration) = probed(&output.output);
    println!("repaired and finished: {streams:?}, {duration} s");
    let kept = output.content.samples;
    assert_eq!(
        streams.iter().map(|(_, packets)| packets).sum::<u64>(),
        kept,
        "every kept sample"
    );
    let decoded = Command::new("ffmpeg")
        .args(["-v", "error", "-xerror", "-i"])
        .arg(&output.output)
        .args(["-map", "0", "-f", "null", "-"])
        .output()
        .expect("ffmpeg runs");
    let errors = String::from_utf8_lossy(&decoded.stderr);
    assert!(
        decoded.status.success() && errors.trim().is_empty(),
        "{errors}"
    );
}

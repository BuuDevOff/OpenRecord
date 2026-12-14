//! Smart Recovery of recordings with sound (ADR-0025, ADR-0074): the
//! scanner, repair and validation on fragmented MP4 files that hold the
//! video and several AAC tracks, written by the multitrack writer and
//! journaled as the mux loop journals them. Every audio track must be
//! found, kept up to the last complete fragment and checked in the copy,
//! as the video is.

mod support;

use std::fs;
use std::path::Path;
use std::time::Duration;

use openrecord_application::cancellation::cancellation_pair;
use openrecord_application::ports::muxing::MuxSummary;
use openrecord_application::ports::recovery::{
    Content, RecoveryPort, RecoveryScan, RepairExtent, SessionScan, SessionStatus, StopReason,
    TrackKind, ValidationMismatch,
};
use openrecord_recovery::{FileRecovery, RecoveryConfig};
use support::{
    assert_same, fresh_dir, raw_header, record_multitrack, snapshot, End, MultitrackRecording,
    Recording, AAC_SAMPLES, AUDIO_RATE,
};

/// The default routing records six tracks.
const SIX: usize = 6;
/// Most audio tracks a recording holds (`MAX_RECORDED_AUDIO_TRACKS`).
const MOST: usize = 32;

/// 45 frames (1.5 s), a keyframe every 15, fragments of 100 ms.
fn clip(name: &str, audio_tracks: usize, end: End) -> MultitrackRecording {
    record_multitrack(name, 45, 15, audio_tracks, end)
}

fn recovery() -> FileRecovery {
    FileRecovery::new(RecoveryConfig {
        recent_window: Duration::ZERO,
        ..RecoveryConfig::default()
    })
}

/// Scan `dir`, checking the scan changed nothing.
fn scan(recovery: &FileRecovery, dir: &Path) -> RecoveryScan {
    let before = snapshot(dir);
    let found = recovery.scan(dir, &[]).unwrap();
    assert_same(&before, &snapshot(dir));
    found
}

fn session<'a>(scan: &'a RecoveryScan, name: &str) -> &'a SessionScan {
    scan.sessions
        .iter()
        .find(|session| session.media_name() == name)
        .unwrap_or_else(|| panic!("no session {name}"))
}

/// The journal a crash at `offset` leaves next to a copy of `recording`
/// named `name`: a header naming it, then the checkpoints the file
/// already holds, every record synced.
fn journal_named(name: &str, recording: &Recording, offset: usize) -> Vec<u8> {
    let kept = recording
        .checkpoints
        .iter()
        .filter(|checkpoint| checkpoint.bytes_written <= offset as u64)
        .count();
    [
        &raw_header(1, name)[..],
        &recording.journal[recording.record_ends[0]..recording.record_ends[kept]],
    ]
    .concat()
}

/// Media time of `samples` AAC packets.
fn audio_time(packets: u64) -> Duration {
    let samples = u64::try_from(AAC_SAMPLES).unwrap() * packets;
    Duration::from_nanos(samples * 1_000_000_000 / u64::try_from(AUDIO_RATE).unwrap())
}

/// `content` holds the video and `audio_tracks` AAC tracks, in file
/// order, and its totals are those of the journal's `checkpoint`.
fn assert_tracks(content: &Content, checkpoint: &MuxSummary, audio_tracks: usize) {
    assert_eq!(
        (
            content.bytes,
            content.fragments,
            content.samples,
            content.duration
        ),
        (
            checkpoint.bytes_written,
            checkpoint.fragments,
            checkpoint.samples,
            checkpoint.duration
        )
    );
    assert_eq!(content.tracks.len(), 1 + audio_tracks);
    let video = &content.tracks[0];
    assert_eq!(
        (video.track_id, video.kind, video.codec.as_str()),
        (1, TrackKind::Video, "av01")
    );
    for (index, track) in content.tracks[1..].iter().enumerate() {
        assert_eq!(
            (track.track_id, track.kind, track.codec.as_str()),
            (u32::try_from(index).unwrap() + 2, TrackKind::Audio, "mp4a"),
        );
        assert!(track.samples > 0, "audio track {} is empty", index + 1);
        // Each fragment holds the audio of its video, to within a few
        // packets: an audio packet reaches the writer once the video has
        // covered it, and goes into a fragment once its successor is
        // known. The last fragment takes everything.
        let gap = track.duration.abs_diff(video.duration);
        assert!(
            gap <= audio_time(3),
            "audio track {}: {:?} of audio for {:?} of video",
            index + 1,
            track.duration,
            video.duration
        );
        assert_eq!(track.duration, audio_time(track.samples));
    }
    assert_eq!(
        content
            .tracks
            .iter()
            .map(|track| track.samples)
            .sum::<u64>(),
        content.samples,
        "the totals are the tracks'"
    );
    assert_eq!(
        content.tracks.iter().map(|track| track.duration).max(),
        Some(content.duration)
    );
}

#[test]
fn recordings_with_sound_are_whole_with_every_track() {
    let dir = fresh_dir("multitrack_whole");
    let done = clip("done.mp4", SIX, End::Finalized);
    done.recording.write(&dir, "done.mp4");
    let cancelled = clip("cancelled.mp4", SIX, End::Cancelled);
    cancelled.recording.write(&dir, "cancelled.mp4");
    let most = clip("most.mp4", MOST, End::Finalized);
    most.recording.write(&dir, "most.mp4");

    let recovery = recovery();
    let found = scan(&recovery, &dir);
    for (name, recording, audio_tracks, status) in [
        ("done.mp4", &done, SIX, SessionStatus::Clean),
        ("cancelled.mp4", &cancelled, SIX, SessionStatus::Whole),
        ("most.mp4", &most, MOST, SessionStatus::Clean),
    ] {
        let session = session(&found, name);
        assert_eq!(session.status, status, "{name}");
        assert_eq!(session.stop, Some(StopReason::EndOfFile));
        assert_eq!((&session.problems, session.lost), (&vec![], None));
        let last = *recording.recording.checkpoints.last().unwrap();
        let content = session.recoverable.as_ref().unwrap();
        assert_tracks(content, &last, audio_tracks);
        assert_eq!(session.confirmed.as_ref(), Some(content));
        // Whole: every packet of every track.
        let samples: Vec<u64> = content.tracks.iter().map(|track| track.samples).collect();
        assert_eq!(samples, recording.packets, "{name}");
        println!(
            "{name}: {} tracks, {} fragments, {} samples, {:?}",
            content.tracks.len(),
            content.fragments,
            content.samples,
            content.duration
        );
    }
}

#[test]
fn a_recording_with_sound_cut_anywhere_keeps_every_track_of_each_complete_fragment() {
    let dir = fresh_dir("multitrack_cut_anywhere");
    let recording = clip("clip.mp4", SIX, End::Finalized).recording;
    let len = recording.media.len();
    let mut offsets: Vec<usize> = (0..=len).step_by(53).collect();
    offsets.extend(
        recording
            .checkpoints
            .iter()
            .map(|checkpoint| usize::try_from(checkpoint.bytes_written).unwrap()),
    );
    offsets.sort_unstable();
    offsets.dedup();
    for &offset in &offsets {
        let name = format!("cut-{offset:06}.mp4");
        fs::write(dir.join(&name), &recording.media[..offset]).unwrap();
        fs::write(
            dir.join(format!("{name}.orjournal")),
            journal_named(&name, &recording, offset),
        )
        .unwrap();
    }

    let recovery = recovery();
    let found = scan(&recovery, &dir);
    let first = recording.checkpoints[1].bytes_written;
    let (mut whole, mut cut) = (0, 0);
    for &offset in &offsets {
        let name = format!("cut-{offset:06}.mp4");
        let session = session(&found, &name);
        let at = offset as u64;
        if at < first {
            assert!(
                matches!(session.status, SessionStatus::Unrecoverable(_)),
                "{name}: {:?}",
                session.status
            );
            assert_eq!(session.recoverable, None);
            continue;
        }
        let prefix = recording.checkpoint_at(at).unwrap();
        let content = session.recoverable.as_ref().unwrap();
        assert_tracks(content, &prefix, SIX);
        assert_eq!(session.confirmed.as_ref(), Some(content), "{name}");
        if at == prefix.bytes_written {
            whole += 1;
            assert_eq!(session.status, SessionStatus::Whole, "{name}");
        } else {
            cut += 1;
            assert_eq!(session.status, SessionStatus::Recoverable, "{name}");
            assert_eq!(session.stop, Some(StopReason::Cut), "{name}");
        }
    }
    println!(
        "{} cuts of a {len}-byte recording with {SIX} audio tracks: {whole} at a fragment \
         boundary, {cut} inside a fragment",
        offsets.len()
    );
    assert!(cut > 50, "only {cut} cuts inside a fragment");
}

#[test]
fn a_cut_recording_with_sound_is_repaired_with_every_track_and_validates() {
    let dir = fresh_dir("multitrack_repair");
    let recording = clip("clip.mp4", SIX, End::Finalized).recording;
    // Inside the mdat of fragment 9: fragments 1 to 8 are kept.
    let (start, size) = recording.moof(9);
    let offset = start + size + 20;
    fs::write(dir.join("clip.mp4"), &recording.media[..offset]).unwrap();
    fs::write(
        dir.join("clip.mp4.orjournal"),
        recording.journal_at(offset as u64),
    )
    .unwrap();

    let recovery = recovery();
    let found = scan(&recovery, &dir);
    let clip = session(&found, "clip.mp4").clone();
    assert_eq!(clip.status, SessionStatus::Recoverable);
    let recovered = clip.recoverable.clone().unwrap();
    assert_eq!(recovered.fragments, 8);
    assert_tracks(&recovered, &recording.checkpoints[8], SIX);

    let (_canceller, cancel) = cancellation_pair();
    let output = recovery
        .repair(&clip, RepairExtent::AllComplete, &cancel)
        .unwrap();
    assert_eq!(output.content, recovered);
    let copy = fs::read(&output.output).unwrap();
    assert!(copy == recording.media[..usize::try_from(recovered.bytes).unwrap()]);

    // The next scan lists the copy with its recording.
    let again = scan(&recovery, &dir);
    assert_eq!(
        session(&again, "clip.mp4").outputs,
        vec![output.output.clone()]
    );

    // Validation walks the copy again: every track, whole.
    let validation = recovery.validate(&clip, &output.output, &cancel).unwrap();
    assert!(validation.passed && validation.complete, "{validation}");
    assert_eq!(validation.found.as_ref(), Some(&recovered));
    assert_eq!(validation.mismatches, vec![]);
    for track in &recovered.tracks {
        println!(
            "track {} ({:?}, {}): {} samples, {:?}",
            track.track_id, track.kind, track.codec, track.samples, track.duration
        );
    }

    // A copy that lost an audio track does not pass: it is not the
    // recording's prefix.
    let fewer = record_multitrack("clip.mp4", 45, 15, SIX - 1, End::Finalized).recording;
    let cut = usize::try_from(fewer.checkpoints[8].bytes_written).unwrap();
    fs::write(&output.output, &fewer.media[..cut]).unwrap();
    let validation = recovery.validate(&clip, &output.output, &cancel).unwrap();
    assert!(!validation.passed);
    println!(
        "a copy without its sixth audio track: {:?}",
        validation.mismatches
    );
    assert_eq!(
        validation.mismatches,
        vec![ValidationMismatch::NotABoundary { len: cut as u64 }]
    );
}

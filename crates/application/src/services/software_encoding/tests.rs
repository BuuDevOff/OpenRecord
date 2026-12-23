use openrecord_domain::canvas::{CanvasSettings, Size};

use super::*;

const RAV1E: SoftwareEncoding = SoftwareEncoding {
    encoder: SoftwareEncoder::Rav1e,
    most_pixels: Some(640 * 360),
    shares_encoder: false,
    faster_preset: false,
};

const MICROSOFT: SoftwareEncoding = SoftwareEncoding {
    encoder: SoftwareEncoder::MicrosoftH264,
    most_pixels: None,
    shares_encoder: true,
    faster_preset: true,
};

/// The standard set, its first canvas `width` × `height`, its second on
/// or off.
fn canvases(width: u32, height: u32, second: bool) -> CanvasSet {
    let mut set = CanvasSet::standard();
    let [first, other] = [set.canvases()[0].clone(), set.canvases()[1].clone()];
    let settings = CanvasSettings {
        size: Size::new(width, height),
        ..first.settings()
    };
    set.set_settings(first.id(), settings).unwrap();
    set.set_enabled(other.id(), second).unwrap();
    set
}

fn memory(used: u64, total: u64) -> ResourceSnapshot {
    ResourceSnapshot {
        system_memory_used_bytes: Some(used),
        system_memory_total_bytes: Some(total),
        ..ResourceSnapshot::default()
    }
}

const GB: u64 = 1_000_000_000;

#[test]
fn the_small_encoder_needs_no_more_for_a_larger_canvas_but_more_for_each() {
    let hd = RAV1E.memory_bytes(&canvases(1920, 1080, false));
    assert_eq!(hd, RAV1E.memory_bytes(&canvases(3840, 2160, false)));
    // 41 MB for each of the recording and the stream.
    assert_eq!(hd, 2 * (8_000_000 + 144 * 640 * 360));
    assert_eq!(RAV1E.memory_bytes(&canvases(1920, 1080, true)), 2 * hd);
}

#[test]
fn the_other_encoder_needs_as_much_as_its_canvases_are_large() {
    let hd = MICROSOFT.memory_bytes(&canvases(1920, 1080, false));
    let uhd = MICROSOFT.memory_bytes(&canvases(3840, 2160, false));
    assert!(uhd > 2 * hd, "{hd} and {uhd}");
    let twice = SoftwareEncoding {
        shares_encoder: false,
        ..MICROSOFT
    };
    assert_eq!(twice.memory_bytes(&canvases(3840, 2160, false)), 2 * uhd);
}

#[test]
fn memory_is_large_from_half_of_what_is_free() {
    let set = canvases(3840, 2160, true);
    let needed = MICROSOFT.memory_bytes(&set);
    let free = |free: u64| MICROSOFT.large_memory(&set, &memory(16 * GB - free, 16 * GB));
    assert_eq!(free(2 * needed), None);
    assert_eq!(
        free(2 * needed - 2),
        Some(LargeMemory {
            needed,
            free: 2 * needed - 2
        })
    );
    // A computer that does not say what is free is told nothing.
    assert_eq!(
        MICROSOFT.large_memory(&set, &ResourceSnapshot::default()),
        None
    );
}

#[test]
fn the_advice_is_what_can_still_be_changed() {
    assert_eq!(MICROSOFT.advice(), KeepUpAdvice::FasterPreset);
    let fastest = SoftwareEncoding {
        faster_preset: false,
        ..MICROSOFT
    };
    assert_eq!(fastest.advice(), KeepUpAdvice::SmallerPicture);
    // rav1e takes every canvas at 640×360's pixels at most: a smaller
    // canvas would change nothing.
    assert_eq!(RAV1E.advice(), KeepUpAdvice::LessWork);
}

/// Feed `seconds` readings of 30 frames, `lost` of them left out.
fn run(keep_up: &mut KeepUp, at: &mut DroppedFrames, seconds: usize, lost: u64) -> Vec<Behind> {
    (0..seconds)
        .filter_map(|_| {
            at.frames += 30;
            at.lost += lost;
            keep_up.read(Some(*at))
        })
        .collect()
}

fn none() -> DroppedFrames {
    DroppedFrames { lost: 0, frames: 0 }
}

#[test]
fn an_encoder_that_stays_behind_is_told_once_a_run() {
    let (mut keep_up, mut at) = (KeepUp::default(), none());
    assert_eq!(run(&mut keep_up, &mut at, WINDOW, 15), []);
    assert_eq!(
        run(&mut keep_up, &mut at, 60, 15),
        [Behind { percent: 50 }],
        "once, however long it lasts"
    );
    // The outputs stopped: the next run is judged on its own.
    assert_eq!(keep_up.read(None), None);
    let mut at = none();
    assert_eq!(run(&mut keep_up, &mut at, 60, 30).len(), 1);
}

#[test]
fn a_slow_moment_is_not_told() {
    let (mut keep_up, mut at) = (KeepUp::default(), none());
    // Two seconds of a start where nothing gets through.
    assert_eq!(run(&mut keep_up, &mut at, 2, 30), []);
    assert_eq!(run(&mut keep_up, &mut at, 60, 0), []);
    // One picture in thirty is left out for as long as it runs.
    assert_eq!(run(&mut keep_up, &mut at, 60, 1), []);
}

#[test]
fn an_output_that_stops_beside_another_is_not_a_loss() {
    let (mut keep_up, mut at) = (KeepUp::default(), none());
    at.lost = 500;
    at.frames = 1_000;
    assert_eq!(run(&mut keep_up, &mut at, WINDOW, 0), []);
    // The recording ends, the stream beside it goes on: its own counters.
    let mut stream = DroppedFrames {
        lost: 3,
        frames: 400,
    };
    assert_eq!(run(&mut keep_up, &mut stream, 60, 0), []);
    // Counters that do not move are no loss either.
    for _ in 0..2 * WINDOW {
        assert_eq!(keep_up.read(Some(stream)), None);
    }
}

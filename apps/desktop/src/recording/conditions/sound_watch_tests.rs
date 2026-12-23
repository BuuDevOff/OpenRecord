//! What the watch says of missing sound, read by read.

use std::sync::{Arc, Mutex};

use openrecord_application::ports::audio::AudioStreamMetrics;
use openrecord_application::ports::audio_engine::SourceSyncMetrics;
use openrecord_domain::audio_routing::default_document;
use openrecord_domain::audio_routing::InputKind;

use super::*;

fn source(key: SourceKey, status: SourceStatus) -> SourceMetrics {
    SourceMetrics {
        key,
        status,
        endpoint: None,
        matched_by_name: false,
        format: None,
        device: AudioStreamMetrics::default(),
        packets: 0,
        frames: 0,
        overrun_frames: 0,
        underrun_blocks: 0,
        idle_blocks: 0,
        idle_resumes: 0,
        gap_frames: 0,
        discontinuities: 0,
        timestamp_errors: 0,
        resyncs: 0,
        reopens: 0,
        open_failures: 0,
        sync: SourceSyncMetrics::default(),
    }
}

/// The default routing, whose one input is Desktop Audio, with an input
/// of `kind`; and the key of that input.
fn with_input(name: &str, kind: InputKind) -> (RoutingDocument, SourceKey) {
    let mut document = default_document();
    document
        .add_input_command(name, kind)
        .apply(&mut document)
        .unwrap();
    let key = SourceKey(document.inputs.last().unwrap().id.get());
    (document, key)
}

/// `count` reads of `status` for the input `key`: everything said.
fn reads(
    missing: &mut BTreeMap<SourceKey, Missing>,
    document: &RoutingDocument,
    key: SourceKey,
    status: SourceStatus,
    count: u32,
) -> Vec<SoundNews> {
    (0..count)
        .flat_map(|_| follow(missing, document, &[source(key, status)]))
        .collect()
}

#[test]
fn an_input_that_stays_missing_is_said_once_and_so_is_its_return() {
    let (document, mic) = with_input("Mic", InputKind::DefaultCapture);
    let mut missing = BTreeMap::new();
    let lost = SourceStatus::Reconnecting;
    let back = SourceStatus::Running;
    let said = reads(&mut missing, &document, mic, lost, MISSING_READS - 1);
    assert_eq!(said, [], "a device that closes and opens again");
    assert_eq!(reads(&mut missing, &document, mic, back, 1), []);
    let said = reads(&mut missing, &document, mic, lost, MISSING_READS * 3);
    assert_eq!(said, [SoundNews::Missing("Mic".into())]);
    let said = reads(&mut missing, &document, mic, back, 3);
    assert_eq!(said, [SoundNews::Back("Mic".into())]);
    let said = reads(&mut missing, &document, mic, lost, MISSING_READS);
    assert_eq!(said, [SoundNews::Missing("Mic".into())], "a second loss");
    // Muted, then not: it is missed again.
    let mut muted = document.clone();
    muted.inputs.last_mut().unwrap().strip.muted = true;
    assert_eq!(reads(&mut missing, &muted, mic, lost, MISSING_READS), []);
    let said = reads(&mut missing, &document, mic, lost, MISSING_READS);
    assert_eq!(said, [SoundNews::Missing("Mic".into())]);
}

#[test]
fn an_input_opened_for_the_first_time_is_not_missing() {
    let (document, mic) = with_input("Mic", InputKind::DefaultCapture);
    let mut missing = BTreeMap::new();
    let starting = SourceStatus::Starting;
    assert_eq!(reads(&mut missing, &document, mic, starting, 20), []);
}

#[test]
fn a_closed_application_and_an_input_only_heard_are_not_missing() {
    let game = InputKind::Application {
        executable: "game.exe".into(),
    };
    let (document, key) = with_input("Game", game);
    let mut missing = BTreeMap::new();
    let lost = SourceStatus::Reconnecting;
    assert_eq!(reads(&mut missing, &document, key, lost, 20), []);
    let (mut document, key) = with_input("Mic", InputKind::DefaultCapture);
    document.inputs.last_mut().unwrap().monitor = MonitorMode::MonitorOnly;
    assert_eq!(reads(&mut missing, &document, key, lost, 20), []);
}

#[test]
fn silence_is_said_once_for_what_runs_and_again_for_the_next() {
    let said = Arc::new(Mutex::new(Vec::new()));
    let heard = Arc::clone(&said);
    let mut watch = SoundWatch::new(
        Box::new(default_document),
        // A stream without sound; a recording alone has some.
        Box::new(|live| live),
        Box::new(move |news| heard.lock().unwrap().push(news)),
    );
    let steps = STEPS_PER_READ * 4;
    for _ in 0..steps {
        watch.step(None, true, false);
    }
    assert_eq!(*said.lock().unwrap(), []);
    for _ in 0..steps {
        watch.step(None, true, true);
    }
    assert_eq!(*said.lock().unwrap(), [SoundNews::Silent]);
    watch.step(None, false, false);
    watch.step(None, true, true);
    assert_eq!(said.lock().unwrap().len(), 2);
}

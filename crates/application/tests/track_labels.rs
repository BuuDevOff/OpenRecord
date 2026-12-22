//! Labels and colours of the routing's nodes through the routing service
//! (ADR-0182): a track label edited as the mixer strip and the matrix
//! header edit it is the name the next recording gives that track, and a
//! colour on an input or a processor is one undo step that is kept, but
//! changes nothing the engine plays.
//!
//! The container writers already write a track's name: the handler name
//! and `name` in MP4, MOV and fragmented MP4, the `Name` element in
//! Matroska and WebM; `crates/muxing/tests/multitrack_layouts.rs` reads
//! them back. This test closes the gap between the routing and the
//! writer's track description.

use std::sync::Arc;

use openrecord_application::in_memory::{InMemoryAudioRoutingRepository, UnavailablePresetCodec};
use openrecord_application::ports::encoding::BackendId;
use openrecord_application::services::audio_routing::{AudioRoutingService, EditOutcome};
use openrecord_application::services::recording_audio::AudioRecordingPlan;
use openrecord_domain::audio_routing::node_editor::edit::{
    clear_node_color_command, node_color_command, rename_node_command,
};
use openrecord_domain::audio_routing::{validate, ChannelLayout, NodeRef, ProcessorKind, Rgb};

fn open(repository: &Arc<InMemoryAudioRoutingRepository>) -> AudioRoutingService {
    AudioRoutingService::open(repository.clone(), Arc::new(UnavailablePresetCodec))
        .expect("the routing opens")
}

/// The names the next recording gives its audio tracks, in file order.
fn recorded_names(service: &AudioRoutingService) -> Vec<String> {
    let routing = validate(&service.document()).expect("the routing is valid");
    let plan = AudioRecordingPlan::from_routing(&routing, BackendId("test.aac".into()))
        .expect("a recording plan");
    (0..plan.tracks.len())
        .map(|index| plan.container_track(index, None, 0).name)
        .collect()
}

#[test]
fn a_renamed_track_is_the_name_its_recorded_track_takes() {
    let repository = Arc::new(InMemoryAudioRoutingRepository::default());
    let service = open(&repository);
    let names = recorded_names(&service);
    assert_eq!(names[0], "Track 1");
    let track = NodeRef::Track(service.document().routes.recording[1].track);

    // The label, trimmed, as one undo step.
    let outcome = service
        .edit_with(|draft| rename_node_command(draft, track, "  Commentary (FR) ").ok())
        .unwrap();
    assert_eq!(outcome, EditOutcome::Applied);
    let renamed = recorded_names(&service);
    assert_eq!(renamed[1], "Commentary (FR)");
    assert_eq!(renamed[0], names[0], "the other tracks keep theirs");
    service.undo().unwrap();
    assert_eq!(recorded_names(&service), names);
    service.redo().unwrap();
    assert_eq!(recorded_names(&service)[1], "Commentary (FR)");

    // Kept after a restart.
    drop(service);
    let service = open(&repository);
    assert_eq!(recorded_names(&service)[1], "Commentary (FR)");

    // A blank label is refused before anything changes.
    assert!(rename_node_command(&service.document(), track, "   ").is_err());
}

#[test]
fn colouring_an_input_or_a_processor_is_kept_and_plays_the_same() {
    let repository = Arc::new(InMemoryAudioRoutingRepository::default());
    let service = open(&repository);
    let plan = service.plan();
    let input = NodeRef::Input(service.document().inputs[0].id);
    let red = Rgb::new(0xe0, 0x4f, 0x5f);

    let outcome = service
        .edit_with(|draft| node_color_command(draft, input, red).ok())
        .unwrap();
    assert_eq!(outcome, EditOutcome::Applied);
    assert_eq!(service.document().color(input), Some(red));
    assert_eq!(service.plan(), plan, "a colour changes nothing heard");
    service.undo().unwrap();
    assert_eq!(service.document().color(input), None);
    service.redo().unwrap();

    drop(service);
    let service = open(&repository);
    assert_eq!(service.document().color(input), Some(red));
    let outcome = service
        .edit_with(|draft| clear_node_color_command(draft, input).ok())
        .unwrap();
    assert_eq!(outcome, EditOutcome::Applied);
    assert_eq!(service.document().color(input), None);

    // A processor, the same way.
    service
        .edit_with(|draft| {
            Some(draft.add_processor_command(
                "Gain",
                ChannelLayout::Stereo,
                ProcessorKind::Gain { gain: 0.5 },
            ))
        })
        .unwrap();
    let processor = NodeRef::Processor(service.document().processors[0].id);
    let plan = service.plan();
    let green = Rgb::new(0, 0x7f, 1);
    service
        .edit_with(|draft| node_color_command(draft, processor, green).ok())
        .unwrap();
    assert_eq!(service.plan(), plan);
    drop(service);
    let service = open(&repository);
    assert_eq!(service.document().color(processor), Some(green));
}

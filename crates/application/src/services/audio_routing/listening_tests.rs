use openrecord_domain::audio_routing::{BusKind, ChannelLayout, InputKind, TapPoint};

use super::super::tests::{rig, Rig};
use super::*;

/// The rig with a microphone: into Master, like any added source.
fn with_microphone() -> (Rig, InputId) {
    let rig = rig();
    let service = &rig.service;
    service
        .add_input("Microphone", InputKind::DefaultCapture)
        .unwrap();
    let mic = service.document().inputs.last().unwrap().id;
    (rig, mic)
}

/// Draw Master into the monitoring bus, which is added.
fn master_into_monitor(service: &AudioRoutingService) {
    let add = service
        .draft()
        .add_bus_command("Monitor", BusKind::Monitor, ChannelLayout::Stereo);
    service.edit(&add).unwrap();
    let draft = service.draft();
    let bus = draft.buses.last().unwrap().id;
    let mut routes = draft.routes.clone();
    routes.monitoring.bus = Some(bus);
    service
        .edit(&RoutingCommand::SetRoutes(Box::new(routes)))
        .unwrap();
    let monitor = NodeRef::Bus(bus);
    let master = NodeRef::Bus(draft.master().unwrap().id);
    let link = service
        .draft()
        .connect_command(master, monitor, TapPoint::PostFader);
    service.edit(&link).unwrap();
}

fn listened(service: &AudioRoutingService, input: InputId) -> bool {
    let heard = service.heard_on_monitor().contains(&NodeRef::Input(input));
    let document = service.document();
    is_listened(&document, document.input(input).unwrap(), heard)
}

/// Whether Master gets the sound of `input` in what the engine runs.
fn reaches_master(rig: &Rig, input: InputId) -> bool {
    use crate::services::audio_plan::node_key;
    let master = NodeRef::Bus(rig.service.document().master().unwrap().id);
    let graph = rig.engine.last().graph.unwrap();
    let muted = rig.service.document().input(input).unwrap().strip.muted;
    graph.connections.iter().any(|c| {
        c.from == node_key(NodeRef::Input(input)) && c.to == node_key(master) && !c.muted && !muted
    })
}

#[test]
fn listening_is_one_step_on_and_one_step_off_and_keeps_the_source_in_the_mix() {
    let (rig, mic) = with_microphone();
    let service = &rig.service;
    assert!(!listened(service, mic));
    assert_eq!(
        service.set_listening(mic, true).unwrap(),
        EditOutcome::Applied
    );
    assert_eq!(service.heard_on_monitor(), [NodeRef::Input(mic)]);
    assert!(listened(service, mic));
    assert!(
        reaches_master(&rig, mic),
        "listening takes it out of nothing"
    );
    assert_eq!(
        service.set_listening(mic, false).unwrap(),
        EditOutcome::Applied
    );
    assert_eq!(service.heard_on_monitor(), []);
    assert!(!listened(service, mic));
    assert!(reaches_master(&rig, mic));
    // Off again: nothing to undo.
    assert_eq!(
        service.set_listening(mic, false).unwrap(),
        EditOutcome::Unchanged
    );
    service.undo().unwrap();
    assert!(listened(service, mic));
}

#[test]
fn a_source_only_the_user_hears_never_reaches_the_mix_by_being_stopped() {
    let (rig, mic) = with_microphone();
    let service = &rig.service;
    service
        .set_input_monitoring(mic, MonitorMode::MonitorOnly)
        .unwrap();
    assert!(!reaches_master(&rig, mic));
    for stop_everything in [false, true] {
        if stop_everything {
            service.stop_listening().unwrap();
        } else {
            service.set_listening(mic, false).unwrap();
        }
        assert_eq!(service.heard_on_monitor(), []);
        assert!(!listened(service, mic));
        assert!(!reaches_master(&rig, mic), "it must stay out of the stream");
        // Listened to again, it is as the user had it.
        service.set_listening(mic, true).unwrap();
        let input = service.document().input(mic).unwrap().clone();
        assert_eq!(input.monitor, MonitorMode::MonitorOnly);
        assert!(!input.strip.muted);
        assert!(listened(service, mic));
        assert!(!reaches_master(&rig, mic));
    }
}

#[test]
fn a_source_heard_through_a_drawn_link_is_stopped_too() {
    let (rig, mic) = with_microphone();
    let service = &rig.service;
    master_into_monitor(service);
    assert!(listened(service, mic), "heard through Master");
    let links = service.document().connections.len();
    service.set_listening(mic, false).unwrap();
    assert!(!service.heard_on_monitor().contains(&NodeRef::Input(mic)));
    let document = service.document();
    assert_eq!(document.connections.len(), links, "muted, not removed");
    assert!(reaches_master(&rig, mic));
    service.undo().unwrap();
    assert!(listened(service, mic), "one undo step");
}

#[test]
fn stopping_everything_leaves_nothing_heard_whatever_made_it_heard() {
    let (rig, mic) = with_microphone();
    let service = &rig.service;
    master_into_monitor(service);
    service.set_listening(mic, true).unwrap();
    for solo in [false, true] {
        if solo {
            let mut strip = service.document().input(mic).unwrap().strip;
            strip.solo = true;
            service.set_strip(NodeRef::Input(mic), strip, None).unwrap();
        }
        assert_ne!(service.heard_on_monitor(), []);
        assert_eq!(service.stop_listening().unwrap(), EditOutcome::Applied);
        assert_eq!(service.heard_on_monitor(), []);
        assert!(reaches_master(&rig, mic), "the recording is untouched");
        assert_eq!(service.stop_listening().unwrap(), EditOutcome::Unchanged);
        service.undo().unwrap();
        assert_ne!(service.heard_on_monitor(), [], "one undo step");
    }
}

#[test]
fn a_soloed_source_is_stopped_by_its_own_switch() {
    let (rig, mic) = with_microphone();
    let service = &rig.service;
    master_into_monitor(service);
    let master = NodeRef::Bus(service.document().master().unwrap().id);
    let mut strip = service.document().strip(master).unwrap();
    strip.solo = true;
    service.set_strip(master, strip, None).unwrap();
    assert!(listened(service, mic), "a soloed Master carries it");
    service.set_listening(mic, false).unwrap();
    assert!(!listened(service, mic));
    assert!(!service.document().strip(master).unwrap().solo);
}

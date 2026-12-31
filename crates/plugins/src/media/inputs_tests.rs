//! Every event here is made up: no test reads a keyboard.

use std::sync::mpsc::{sync_channel, Receiver};

use super::super::{Outbound, Roles};
use super::*;

const ALL: InputKinds = InputKinds {
    keyboard: true,
    mouse: true,
    gamepads: true,
};

fn open(room: usize) -> (PluginMedia, Receiver<Outbound>, Instant) {
    let media = PluginMedia::default();
    let (sender, sent) = sync_channel(room);
    let roles = Roles {
        draws: true,
        ..Roles::default()
    };
    media.open(sender, roles);
    (media, sent, Instant::now())
}

fn key(down: bool) -> Round {
    Round {
        open: true,
        events: vec![InputEvent::Key { code: "KeyA", down }],
    }
}

fn next(sent: &Receiver<Outbound>) -> Option<HostMessage> {
    sent.try_recv().ok().map(|outbound| outbound.message)
}

fn pauses(sent: &Receiver<Outbound>) -> Option<bool> {
    match next(sent) {
        Some(HostMessage::InputsPaused { paused }) => Some(paused),
        _ => None,
    }
}

/// Show the plugin, and leave out that it is asked for a picture.
fn show(media: &PluginMedia, sent: &Receiver<Outbound>) {
    let _ = media.want_picture(Duration::from_secs(9));
    while let Ok(outbound) = sent.try_recv() {
        assert!(matches!(outbound.message, HostMessage::DrawFrame { .. }));
    }
}

#[test]
fn a_plugin_that_did_not_ask_is_told_nothing() {
    let (media, sent, now) = open(8);
    show(&media, &sent);
    assert_eq!(media.inputs_asked(now), None);
    media.tell_inputs(&key(true), Instant::now());
    media.watch_inputs(InputKinds::default());
    assert_eq!(media.inputs_asked(now), None);
    media.tell_inputs(&key(true), Instant::now());
    assert_eq!(pauses(&sent), Some(true));
    assert!(next(&sent).is_none());
}

#[test]
fn it_is_told_only_while_a_source_of_it_is_shown() {
    let (media, sent, now) = open(8);
    media.watch_inputs(ALL);
    assert_eq!(media.inputs_asked(now), Some((ALL, false)));
    media.tell_inputs(&key(true), now);
    assert_eq!(pauses(&sent), Some(true));
    media.tell_inputs(&key(true), now);
    assert!(next(&sent).is_none(), "said once");

    show(&media, &sent);
    let now = Instant::now();
    assert_eq!(media.inputs_asked(now), Some((ALL, true)));
    media.tell_inputs(&key(true), now);
    assert_eq!(pauses(&sent), Some(false));
    let Some(HostMessage::Inputs { time_us, events }) = next(&sent) else {
        panic!("not told");
    };
    // On the clock of the pictures.
    assert!((9_000_000..9_500_000).contains(&time_us));
    assert_eq!(events.len(), 1);

    let later = now + SHOWN_FOR + Duration::from_secs(1);
    assert_eq!(media.inputs_asked(later), Some((ALL, false)));
    media.tell_inputs(&key(false), later);
    assert_eq!(pauses(&sent), Some(true));
    assert!(next(&sent).is_none());
}

#[test]
fn it_is_told_of_the_kinds_it_asked_for() {
    let (media, sent, _) = open(8);
    show(&media, &sent);
    media.watch_inputs(InputKinds {
        mouse: true,
        ..InputKinds::default()
    });
    let mut round = key(true);
    media.tell_inputs(&round, Instant::now());
    assert!(next(&sent).is_none(), "a key");
    round.events.push(InputEvent::Button {
        button: 1,
        down: true,
    });
    media.tell_inputs(&round, Instant::now());
    let Some(HostMessage::Inputs { events, .. }) = next(&sent) else {
        panic!("not told");
    };
    assert!(matches!(events[..], [Input::Button { button: 1, .. }]));
}

#[test]
fn a_pause_is_told_once_and_ends() {
    let (media, sent, _) = open(8);
    show(&media, &sent);
    media.watch_inputs(ALL);
    let now = Instant::now();
    media.tell_inputs(&Round::default(), now);
    media.tell_inputs(&Round::default(), now);
    assert_eq!(pauses(&sent), Some(true));
    assert!(next(&sent).is_none());
    media.tell_inputs(&key(true), now);
    assert_eq!(pauses(&sent), Some(false));
    assert!(matches!(next(&sent), Some(HostMessage::Inputs { .. })));
}

#[test]
fn a_plugin_that_missed_something_lets_go_of_all_it_holds() {
    let (media, sent, _) = open(1);
    show(&media, &sent);
    media.watch_inputs(ALL);
    let now = Instant::now();
    media.tell_inputs(&key(true), now);
    // No room: that the key is let go is lost.
    media.tell_inputs(&key(false), now);
    assert!(matches!(next(&sent), Some(HostMessage::Inputs { .. })));
    let nothing = Round {
        open: true,
        events: Vec::new(),
    };
    media.tell_inputs(&nothing, now);
    assert_eq!(pauses(&sent), Some(true));
    media.tell_inputs(&nothing, now);
    assert_eq!(pauses(&sent), Some(false));
}

#[test]
fn a_new_process_has_to_ask_again() {
    let (media, sent, now) = open(8);
    media.watch_inputs(ALL);
    let (sender, _sent) = sync_channel(8);
    let run = media.open(sender, Roles::default());
    assert_eq!(media.inputs_asked(now), None);
    media.watch_inputs(ALL);
    media.close(run);
    assert_eq!(media.inputs_asked(now), None);
    drop(sent);
}

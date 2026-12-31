use std::sync::mpsc::{sync_channel, Receiver};

use openrecord_application::services::plugin_actions::{ActionId, NewAction, PluginActions};
use openrecord_domain::plugin::settings::LocalText;
use openrecord_domain::plugin::PluginId;

use super::super::Roles;
use super::*;

const ALL: Roles = Roles {
    draws: true,
    sets: true,
    sets_again: true,
    counts: false,
    processes: false,
    filters: false,
    places: true,
    receives: false,
    sounds: false,
    sets_again: false,
    plays: true,
    acts: true,
    reads_scenes: true,
};

fn open(media: &PluginMedia, queue: usize, roles: Roles) -> (Receiver<Outbound>, u64) {
    let (sender, receiver) = sync_channel(queue);
    let run = media.open(sender, roles);
    (receiver, run)
}

fn song(title: &str, art: Option<&[u8]>) -> NowPlaying {
    NowPlaying {
        player: "Player".into(),
        title: title.into(),
        artist: "Artist".into(),
        album: "Album".into(),
        playing: true,
        position: Duration::from_secs(10),
        length: Duration::from_secs(100),
        at: Instant::now(),
        art: art.map(Into::into),
    }
}

/// The title told, its picture and the message's own count of it.
fn told(sent: &Receiver<Outbound>) -> Option<(Option<Playing>, Vec<u8>)> {
    let outbound = sent.try_recv().ok()?;
    let HostMessage::NowPlaying { playing, art_bytes } = &outbound.message else {
        panic!("{:?}", outbound.message);
    };
    assert_eq!(*art_bytes as usize, outbound.payload().len());
    Some((playing.clone(), outbound.payload().to_vec()))
}

#[test]
fn a_picture_is_sent_once_for_a_piece_and_again_with_another() {
    let media = PluginMedia::default();
    let (sent, _) = open(&media, 8, ALL);
    assert!(told(&sent).is_none(), "nothing is known yet");
    media.tell_playing(None);
    assert_eq!(told(&sent), Some((None, Vec::new())));
    let first = song("One", None);
    media.tell_playing(Some(&first));
    assert_eq!(told(&sent).unwrap().1, b"");
    // The picture comes later.
    let first = NowPlaying {
        art: Some(b"art".as_slice().into()),
        ..first
    };
    media.tell_playing(Some(&first));
    assert_eq!(told(&sent).unwrap().1, b"art");
    media.tell_playing(Some(&first));
    assert!(told(&sent).is_none(), "nothing changed");
    let paused = NowPlaying {
        playing: false,
        ..first.clone()
    };
    media.tell_playing(Some(&paused));
    let (playing, art) = told(&sent).unwrap();
    assert!(!playing.unwrap().playing && art.is_empty());
    // The next one of the same album comes with its picture, so that none
    // means none.
    media.tell_playing(Some(&song("Two", Some(b"art"))));
    assert_eq!(told(&sent).unwrap().1, b"art");
    media.tell_playing(Some(&song("Three", None)));
    let (playing, art) = told(&sent).unwrap();
    assert_eq!((playing.unwrap().title.as_str(), art.len()), ("Three", 0));
}

#[test]
fn what_did_not_fit_is_told_later_and_only_the_last_of_it() {
    let media = PluginMedia::default();
    let (sent, run) = open(&media, 1, ALL);
    media.tell_playing(Some(&song("One", None)));
    media.tell_playing(Some(&song("Two", None)));
    media.tell_playing(Some(&song("Three", None)));
    let title = |sent: &Receiver<Outbound>| told(sent).map(|(playing, _)| playing.unwrap().title);
    assert_eq!(title(&sent).as_deref(), Some("One"));
    media.tidy(Instant::now());
    assert_eq!(title(&sent).as_deref(), Some("Three"));
    media.tidy(Instant::now());
    assert_eq!(title(&sent), None);
    // A new process is told where things stand, until it is let go.
    media.close(run);
    let (sent, run) = open(&media, 1, ALL);
    assert_eq!(title(&sent).as_deref(), Some("Three"));
    media.close(run);
    media.forget_playing();
    let (sent, _) = open(&media, 1, ALL);
    assert_eq!(title(&sent), None);
}

#[test]
fn the_position_is_on_the_clock_of_the_pictures() {
    let media = PluginMedia::default();
    let (sent, _) = open(&media, 8, ALL);
    media.tell_playing(Some(&song("One", None)));
    let (playing, _) = told(&sent).unwrap();
    assert_eq!(playing.unwrap().at_us, 0, "no picture was asked for yet");
    // The first picture gives the clock: told again, before it.
    media.want_picture(Duration::from_secs(50)).unwrap();
    let (playing, _) = told(&sent).unwrap();
    let playing = playing.unwrap();
    let near = |value: u64, wanted: u64| (wanted..wanted + 5_000).contains(&value);
    assert!(near(playing.at_us / 1_000, 50_000), "{}", playing.at_us);
    assert!(near(playing.position_ms, 10_000), "{}", playing.position_ms);
    assert!(matches!(
        sent.try_recv().unwrap().message,
        HostMessage::DrawFrame { .. }
    ));
    // A view on another clock changes nothing while this one asks.
    media.want_picture_in(0, Duration::from_secs(500)).unwrap();
    assert!(told(&sent).is_none());
    let mut clocks = Told::default();
    let start = Instant::now();
    let at = |seconds| start + Duration::from_secs(seconds);
    clocks.asked_at(Duration::from_secs(5), start);
    clocks.asked_at(Duration::from_secs(90), at(1));
    let time = |clocks: &Told, now| clocks.clock.unwrap().time_of(now);
    assert_eq!(time(&clocks, at(1)), Duration::from_secs(6));
    clocks.asked_at(Duration::from_secs(93), at(4));
    assert_eq!(time(&clocks, at(4)), Duration::from_secs(93));
}

#[test]
fn the_scenes_are_told_at_the_start_and_when_they_change() {
    let media = PluginMedia::default();
    let scenes = |active: &str| {
        Arc::new(ScenesNow {
            active: Some(active.into()),
            names: vec!["Game".into(), "Pause".into()],
        })
    };
    media.tell_scenes(&scenes("Game"));
    let (sent, _) = open(&media, 8, ALL);
    let active = |sent: &Receiver<Outbound>| match sent.try_recv().ok()?.message {
        HostMessage::Scenes { active, names } => {
            assert_eq!(names, ["Game", "Pause"]);
            active
        }
        other => panic!("{other:?}"),
    };
    assert_eq!(active(&sent).as_deref(), Some("Game"));
    media.tell_scenes(&scenes("Game"));
    assert_eq!(active(&sent), None);
    media.tell_scenes(&scenes("Pause"));
    assert_eq!(active(&sent).as_deref(), Some("Pause"));
}

#[test]
fn the_names_told_always_fit_a_frame() {
    // The worst names: 100 characters, each written as six bytes.
    let names: Vec<String> = (0..1_000).map(|_| "\"\\".repeat(50)).collect();
    let fit = those_that_fit(&names);
    assert!(fit.len() > 100 && fit.len() < 1_000);
    let message = HostMessage::Scenes {
        active: Some(names[0].clone()),
        names: fit,
    };
    let mut bytes = Vec::new();
    crate::protocol::write_frame(&mut bytes, &message).unwrap();
    assert_eq!(those_that_fit(&names[..3]).len(), 3);
}

#[test]
fn a_plugin_without_the_permission_is_told_nothing() {
    let media = PluginMedia::default();
    let none = Roles {
        plays: false,
        acts: false,
        reads_scenes: false,
        ..ALL
    };
    let (sent, _) = open(&media, 8, none);
    media.tell_playing(Some(&song("One", None)));
    media.tell_scenes(&Arc::default());
    assert!(!media.press("start"));
    assert!(!media.hears_playing() && !media.reads_scenes());
    media.tidy(Instant::now());
    assert!(sent.try_recv().is_err());
}

#[test]
fn an_action_reaches_the_process_that_offered_it_and_goes_with_it() {
    let media = Arc::new(PluginMedia::default());
    let (sent, run) = open(&media, 8, ALL);
    let actions = Arc::new(PluginActions::default());
    let plugin = PluginId::parse("org.example.timer").unwrap();
    let offer = || {
        let start = NewAction {
            action: "start".into(),
            label: LocalText::new([("en".into(), "Start".into())].into()).unwrap(),
        };
        let target = Arc::clone(&media) as Arc<dyn ActionTarget>;
        actions
            .offer(&plugin, "Timer", vec![start], target)
            .unwrap()
    };
    media.keep_offering(offer());
    let id = ActionId::new(plugin.clone(), "start").unwrap();
    assert!(actions.press(&id));
    let asked = HostMessage::Action {
        action: "start".into(),
    };
    assert_eq!(sent.try_recv().unwrap().message, asked);
    media.close(run);
    assert!(!actions.press(&id));
    assert_eq!(actions.all(), []);
    // Offered by a process that ended meanwhile.
    media.keep_offering(offer());
    assert_eq!(actions.all(), []);
}

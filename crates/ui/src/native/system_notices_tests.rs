//! When background events reach the system notifier (ADR-0247), over the
//! in-memory notifier: never while the window is in front, never when the
//! user turned them off, always in the event's own words. Nothing is
//! shown on screen.

use std::sync::Arc;
use std::time::Duration;

use gpui::{AppContext as _, Entity, TestAppContext};
use openrecord_application::ports::notifications::{NoticeTopic, SystemNotifier};
use openrecord_application::stand_ins::InMemoryNotifier;

use super::*;
use crate::native::notifications::{post, NotificationInbox, Notifications, INBOX_PERIOD};

fn notifier() -> (Arc<InMemoryNotifier>, Arc<dyn SystemNotifier>) {
    let fake = Arc::new(InMemoryNotifier::default());
    let port: Arc<dyn SystemNotifier> = fake.clone();
    (fake, port)
}

#[test]
fn only_a_window_away_from_the_front_with_the_switch_on_tells_the_system() {
    assert_eq!(tells_system(true, true), Told::InFront);
    assert_eq!(tells_system(true, false), Told::InFront);
    assert_eq!(tells_system(false, false), Told::TurnedOff);
    assert_eq!(tells_system(false, true), Told::Posted);
}

#[test]
fn an_event_reaches_the_notifier_only_while_the_window_is_away() {
    let (fake, port) = notifier();
    let mut outside = Outside::new(Some(port), true);
    assert_eq!(
        outside.tell(BackgroundEvent::ReplaySaved, Language::English),
        Told::InFront,
        "the window starts in front"
    );
    assert_eq!(fake.posted().len(), 0);

    outside.set_in_front(false);
    assert_eq!(
        outside.tell(BackgroundEvent::ReplaySaved, Language::English),
        Told::Posted
    );
    assert_eq!(
        fake.posted(),
        [BackgroundEvent::ReplaySaved.notice(Language::English)]
    );
    assert_eq!(fake.posted()[0].topic, NoticeTopic::Replay);
}

#[test]
fn coming_back_to_the_front_withdraws_what_was_told_while_away() {
    let (fake, port) = notifier();
    let mut outside = Outside::new(Some(port), true);
    outside.set_in_front(false);
    outside.tell(BackgroundEvent::ChannelDropped, Language::English);
    outside.tell(BackgroundEvent::ChannelDropped, Language::English);
    outside.tell(BackgroundEvent::LowSpaceStop, Language::English);
    outside.set_in_front(true);
    assert_eq!(
        fake.withdrawn(),
        [NoticeTopic::Stream, NoticeTopic::Storage]
    );
    // Each once: going away and back again withdraws nothing more.
    outside.set_in_front(false);
    outside.set_in_front(true);
    assert_eq!(fake.withdrawn().len(), 2);
}

#[test]
fn the_switch_off_tells_nothing_and_withdraws_what_is_shown() {
    let (fake, port) = notifier();
    let mut outside = Outside::new(Some(port), true);
    outside.set_in_front(false);
    outside.tell(BackgroundEvent::RemuxFinished, Language::English);
    outside.set_enabled(false);
    assert_eq!(fake.withdrawn(), [NoticeTopic::Recording]);
    assert_eq!(
        outside.tell(BackgroundEvent::RemuxFinished, Language::English),
        Told::TurnedOff
    );
    assert_eq!(fake.posted().len(), 1);
    assert!(!outside.enabled());
    assert!(outside.available());
}

#[test]
fn without_a_notifier_or_with_one_that_refuses_only_the_window_says_it() {
    let mut none = Outside::new(None, true);
    none.set_in_front(false);
    assert!(!none.available());
    assert_eq!(
        none.tell(BackgroundEvent::LowSpaceStop, Language::English),
        Told::Unavailable
    );

    let (fake, port) = notifier();
    fake.set_unavailable(true);
    let mut refusing = Outside::new(Some(port), true);
    refusing.set_in_front(false);
    assert_eq!(
        refusing.tell(BackgroundEvent::LowSpaceStop, Language::English),
        Told::Unavailable
    );
    refusing.set_in_front(true);
    assert_eq!(fake.withdrawn().len(), 0, "nothing was shown");
}

#[test]
fn what_the_system_shows_is_short_fixed_text_in_each_language() {
    for language in Language::ALL {
        for event in BackgroundEvent::ALL {
            let notice = event.notice(language);
            assert_eq!(notice.topic, event.topic());
            for line in [&notice.title, &notice.body] {
                assert!(!line.is_empty(), "{event:?} in {language:?}");
                assert!(line.chars().count() <= 120, "{line}");
                // No placeholder left, no path.
                assert!(!line.contains(['{', '}', '\\', '/']), "{line}");
            }
            let shown = event.notification(language);
            assert_eq!(shown.title.as_ref(), notice.title);
            assert_eq!(shown.outside, Some(event));
        }
    }
    let topics: Vec<_> = BackgroundEvent::ALL.map(BackgroundEvent::topic).to_vec();
    assert_eq!(
        topics,
        [
            // A replay saved, then one that was not.
            NoticeTopic::Replay,
            NoticeTopic::Replay,
            // A conversion that ended, then one that failed: the later news
            // of the recordings stands.
            NoticeTopic::Recording,
            NoticeTopic::Recording,
            // A title not set, for each of its four reasons, then a channel
            // that dropped.
            NoticeTopic::Stream,
            NoticeTopic::Stream,
            NoticeTopic::Stream,
            NoticeTopic::Stream,
            NoticeTopic::Stream,
            NoticeTopic::Stream,
            NoticeTopic::Storage,
            // A recording that ended on its own, for each of its reasons.
            NoticeTopic::Recording,
            NoticeTopic::Recording,
            NoticeTopic::Recording,
            // An input missing, then back, no sound at all, and nothing
            // heard.
            NoticeTopic::Sound,
            NoticeTopic::Sound,
            NoticeTopic::Sound,
            NoticeTopic::Sound,
            // What a delayed stream left unseen is saved as a replay is.
            NoticeTopic::Replay,
            NoticeTopic::Replay,
            // The clips near their limit, the oldest gone, and none that
            // could go.
            NoticeTopic::Storage,
            NoticeTopic::Storage,
            NoticeTopic::Storage,
            // The settings, the channels and the audio, moved aside.
            NoticeTopic::Storage,
            NoticeTopic::Storage,
            NoticeTopic::Storage,
            // What became of the settings at a start, nine ways.
            NoticeTopic::Storage,
            NoticeTopic::Storage,
            NoticeTopic::Storage,
            NoticeTopic::Storage,
            NoticeTopic::Storage,
            NoticeTopic::Storage,
            NoticeTopic::Storage,
            NoticeTopic::Storage,
            NoticeTopic::Storage,
            // A rule that ran without end.
            NoticeTopic::Automation,
        ]
    );
}

/// The window's notifications over `port`, away from the front.
fn away(
    app: &mut TestAppContext,
    inbox: Option<Arc<NotificationInbox>>,
    port: Arc<dyn SystemNotifier>,
) -> Entity<Notifications> {
    let notifications = app.update(|cx| cx.new(|cx| Notifications::new(inbox, cx)));
    app.update(|cx| {
        notifications.update(cx, |notifications, _| {
            notifications.set_outside(Outside::new(Some(port), true));
            notifications.set_in_front(false);
        });
    });
    notifications
}

#[test]
fn a_saved_replay_shows_in_the_window_and_the_system_without_its_file_name() {
    let mut app = TestAppContext::single();
    let (fake, port) = notifier();
    let notifications = away(&mut app, None, port);
    app.update(|cx| {
        post(
            Notification::new(NotificationTone::Done, "Replay saved as Ranked 3.mkv.")
                .told_outside(BackgroundEvent::ReplaySaved),
            cx,
        );
        // A notification of no background event stays in the window.
        post(
            Notification::new(NotificationTone::Info, "Scene renamed."),
            cx,
        );
    });
    let kept = notifications.read_with(&app, |n, _| n.centre().all().count());
    assert_eq!(kept, 2, "both are in the window");
    let posted = fake.posted();
    assert_eq!(posted.len(), 1);
    assert_eq!(posted[0].topic, NoticeTopic::Replay);
    assert!(!posted[0].title.contains("Ranked"), "{}", posted[0].title);
    assert!(!posted[0].body.contains("Ranked"), "{}", posted[0].body);

    // Back in front: withdrawn from the system, still in the window.
    app.update(|cx| {
        notifications.update(cx, |n, _| n.set_in_front(true));
        post(
            Notification::new(NotificationTone::Done, "Replay saved as Ranked 4.mkv.")
                .told_outside(BackgroundEvent::ReplaySaved),
            cx,
        );
    });
    assert_eq!(fake.withdrawn(), [NoticeTopic::Replay]);
    assert_eq!(fake.posted().len(), 1, "not told while in front");
    let kept = notifications.read_with(&app, |n, _| n.centre().all().count());
    assert_eq!(kept, 3);
}

#[test]
fn an_event_posted_from_another_thread_is_said_in_the_window_and_told_outside() {
    let mut app = TestAppContext::single();
    let inbox = Arc::new(NotificationInbox::default());
    let (fake, port) = notifier();
    let notifications = away(&mut app, Some(Arc::clone(&inbox)), port);
    let poster = Arc::clone(&inbox);
    std::thread::spawn(move || poster.post_event(BackgroundEvent::LowSpaceStop))
        .join()
        .unwrap();
    app.executor()
        .advance_clock(INBOX_PERIOD + Duration::from_millis(50));
    app.run_until_parked();
    let titles: Vec<String> = notifications.read_with(&app, |n, _| {
        n.centre()
            .all()
            .map(|posted| posted.notification.title.to_string())
            .collect()
    });
    let expected = BackgroundEvent::LowSpaceStop.notice(Language::English);
    assert_eq!(titles, std::slice::from_ref(&expected.title));
    assert_eq!(fake.posted(), [expected]);
}

#[test]
fn the_switch_reaches_the_window_s_notifications() {
    let mut app = TestAppContext::single();
    let (fake, port) = notifier();
    let notifications = away(&mut app, None, port);
    assert_eq!(
        app.update(|cx| crate::native::notifications::system_notices(cx)),
        Some((true, true))
    );
    app.update(|cx| crate::native::notifications::set_system_notices(false, cx));
    assert_eq!(
        notifications.read_with(&app, |n, _| n.system_notices()),
        (true, false)
    );
    app.update(|cx| {
        post(
            BackgroundEvent::ChannelDropped.notification(Language::English),
            cx,
        );
    });
    assert_eq!(fake.posted().len(), 0, "turned off");
}

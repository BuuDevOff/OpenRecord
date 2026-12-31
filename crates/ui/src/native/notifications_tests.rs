//! The notification centre's rules (ADR-0206), and its toasts, panel and
//! Copy details in GPUI's test window. Nothing on screen.

use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    div, px, size, Context, Entity, IntoElement, Render, TestAppContext, VisualTestContext, Window,
};

use super::*;

fn note(title: &str) -> Notification {
    Notification::new(NotificationTone::Done, title.to_owned())
}

#[test]
fn the_centre_keeps_the_newest_first_and_counts_what_was_not_seen() {
    let mut centre = Centre::default();
    let t0 = Instant::now();
    let first = centre.post(note("Replay saved"), t0);
    let second = centre.post(note("Remux finished"), t0);
    assert_ne!(first, second);
    let titles: Vec<_> = centre.all().map(|p| p.notification.title.clone()).collect();
    assert_eq!(titles, ["Remux finished", "Replay saved"]);
    assert_eq!(centre.unseen(), 2);
    centre.see_all();
    assert_eq!(centre.unseen(), 0);
    centre.post(note("Channel dropped"), t0);
    assert_eq!(centre.unseen(), 1);
    centre.dismiss(first);
    assert_eq!(centre.all().count(), 2);
    centre.clear();
    assert_eq!(centre.all().count(), 0);
    assert_eq!(centre.unseen(), 0);
}

#[test]
fn the_centre_keeps_at_most_its_capacity() {
    let mut centre = Centre::default();
    let t0 = Instant::now();
    for n in 0..CAPACITY + 7 {
        centre.post(note(&format!("Saved {n}")), t0);
    }
    assert_eq!(centre.all().count(), CAPACITY);
    assert_eq!(centre.unseen(), CAPACITY);
    let newest = centre.all().next().unwrap();
    assert_eq!(newest.notification.title, format!("Saved {}", CAPACITY + 6));
}

#[test]
fn toasts_show_the_newest_three_for_a_while_and_failures_longer() {
    let mut centre = Centre::default();
    let t0 = Instant::now();
    let failure = centre.post(
        Notification::new(NotificationTone::Failure, "Could not save the replay."),
        t0,
    );
    for n in 0..3 {
        centre.post(note(&format!("Saved {n}")), t0);
    }
    let shown: Vec<_> = centre
        .toasts(t0)
        .iter()
        .map(|p| p.notification.title.to_string())
        .collect();
    assert_eq!(shown, ["Saved 0", "Saved 1", "Saved 2"], "oldest first");
    assert_eq!(centre.next_expiry(t0), Some(t0 + TOAST_FOR));

    // After the ordinary ones went, the failure is still shown.
    let later = t0 + TOAST_FOR + Duration::from_millis(1);
    let shown: Vec<_> = centre.toasts(later).iter().map(|p| p.id).collect();
    assert_eq!(shown, [failure]);
    assert_eq!(centre.next_expiry(later), Some(t0 + FAILURE_TOAST_FOR));
    assert_eq!(centre.toasts(t0 + FAILURE_TOAST_FOR).len(), 0);
    assert_eq!(centre.next_expiry(t0 + FAILURE_TOAST_FOR), None);

    // A closed toast leaves the corner but stays in the centre.
    centre.close_toast(failure);
    assert_eq!(centre.toasts(later).len(), 0);
    assert!(centre.all().any(|p| p.id == failure));
}

#[test]
fn details_are_copied_once_marked_and_cut_to_their_limit() {
    let mut centre = Centre::default();
    let t0 = Instant::now();
    let plain = centre.post(note("Replay saved"), t0);
    let failed = centre.post(
        Notification::new(NotificationTone::Failure, "The remux did not finish.")
            .with_details("muxer: the disk is full"),
        t0,
    );
    assert_eq!(centre.take_details(plain), None);
    assert_eq!(
        centre.take_details(failed).as_deref(),
        Some("muxer: the disk is full")
    );
    assert!(centre.all().find(|p| p.id == failed).unwrap().copied);

    // Cut on a character boundary.
    let long = "é".repeat(MAX_DETAILS);
    let cut = Notification::new(NotificationTone::Failure, "x").with_details(long);
    let details = cut.details.unwrap();
    assert!(details.len() <= MAX_DETAILS);
    assert!(details.chars().all(|c| c == 'é'));
}

#[test]
fn the_inbox_hands_over_what_other_threads_posted_and_stays_bounded() {
    let inbox = Arc::new(NotificationInbox::default());
    let poster = Arc::clone(&inbox);
    std::thread::spawn(move || poster.post(note("Remux finished")))
        .join()
        .unwrap();
    assert_eq!(
        inbox.take(),
        [Waiting::Notification(note("Remux finished"))]
    );
    assert_eq!(inbox.take(), []);
    for n in 0..CAPACITY + 3 {
        inbox.post(note(&format!("n{n}")));
    }
    let taken = inbox.take();
    assert_eq!(taken.len(), CAPACITY);
    assert!(
        matches!(&taken[0], Waiting::Notification(first) if first.title == "n3"),
        "the oldest went first"
    );
}

/// A window holding the notifications layer alone, as the shell does.
struct Host {
    notifications: Entity<Notifications>,
    /// A stop of the window outside the notifications, as a view's.
    focus: gpui::FocusHandle,
}

impl Render for Host {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let palette = crate::theme::ThemeSettings::default().palette();
        let notifications = self.notifications.clone();
        div()
            .relative()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(move |event, window, cx| {
                if on_shortcut(&notifications, event, window, cx) {
                    cx.stop_propagation();
                }
            })
            .child(centre_button(&self.notifications, &palette, window, cx))
            .child(self.notifications.clone())
    }
}

fn open(inbox: Option<Arc<NotificationInbox>>) -> (VisualTestContext, Entity<Notifications>) {
    let (cx, notifications, _) = open_host(inbox);
    (cx, notifications)
}

/// [`open`], with the window's own stop.
fn open_host(
    inbox: Option<Arc<NotificationInbox>>,
) -> (VisualTestContext, Entity<Notifications>, gpui::FocusHandle) {
    let mut app = TestAppContext::single();
    let window = app.open_window(size(px(1280.0), px(800.0)), move |_, cx| {
        let notifications = cx.new(|cx| Notifications::new(inbox, cx));
        Host {
            notifications,
            focus: cx.focus_handle(),
        }
    });
    let host = window.root(&mut app).unwrap();
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    let (notifications, focus) = host.read_with(&cx, |host, _| {
        (host.notifications.clone(), host.focus.clone())
    });
    frame(&mut cx);
    (cx, notifications, focus)
}

/// Whether any stop of the notifications has the focus.
fn on_a_stop(cx: &mut VisualTestContext, notifications: &Entity<Notifications>) -> bool {
    let stops: Vec<_> = notifications.read_with(cx, |n, _| n.focus_stops().collect());
    cx.update(|window, _| stops.iter().any(|stop| stop.is_focused(window)))
}

fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
}

#[test]
fn a_post_shows_a_toast_and_the_centre_lists_it_with_copy_details() {
    let (mut cx, notifications) = open(None);
    cx.update(|_, cx| {
        post(
            Notification::new(NotificationTone::Failure, "Could not save the replay.")
                .with_body("Free some space on the disk, then save again.")
                .with_details("the disk is full (os error 112)"),
            cx,
        );
    });
    frame(&mut cx);
    let now = cx.executor().now();
    let (toasts, unseen) = notifications.read_with(&cx, |n, _| {
        (n.centre().toasts(now).len(), n.centre().unseen())
    });
    assert_eq!((toasts, unseen), (1, 1));
    assert!(cx.debug_bounds("toasts").is_some(), "the toast is drawn");

    // The bell opens the centre: the toast gives way to the list.
    let bell = cx.debug_bounds("notifications").expect("the bell");
    cx.simulate_click(bell.center(), gpui::Modifiers::none());
    frame(&mut cx);
    assert!(notifications.read_with(&cx, |n, _| n.is_open()));
    assert_eq!(notifications.read_with(&cx, |n, _| n.centre().unseen()), 0);
    assert!(cx.debug_bounds("notification-centre").is_some());
    assert!(cx.debug_bounds("toasts").is_none());

    let copy = cx.debug_bounds("note-copy").expect("Copy details");
    cx.simulate_click(copy.center(), gpui::Modifiers::none());
    frame(&mut cx);
    let held = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(held.as_deref(), Some("the disk is full (os error 112)"));

    let dismiss = cx.debug_bounds("note-dismiss").expect("Dismiss");
    cx.simulate_click(dismiss.center(), gpui::Modifiers::none());
    frame(&mut cx);
    assert_eq!(
        notifications.read_with(&cx, |n, _| n.centre().all().count()),
        0
    );
}

#[test]
fn the_bell_says_its_name_and_shortcut_under_the_pointer() {
    let (mut cx, _) = open(None);
    cx.simulate_accessibility_activation();
    let bell = cx.debug_bounds("notifications").expect("the bell");
    cx.simulate_mouse_move(bell.center(), None, gpui::Modifiers::none());
    frame(&mut cx);
    assert!(cx.debug_bounds("tooltip").is_none(), "not at once");
    cx.executor()
        .advance_clock(crate::tokens::motion::TOOLTIP_DELAY);
    frame(&mut cx);
    assert!(cx.debug_bounds("tooltip").is_some());
    let tree = cx
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("a screen reader is attached");
    let hint = format!(
        "Notifications ({})",
        shortcut_label_in(SHORTCUT, locale::Language::English)
    );
    assert!(tree.contains(&hint), "{hint}: {tree}");
    // A click opens the centre as before.
    cx.simulate_click(bell.center(), gpui::Modifiers::none());
    frame(&mut cx);
    assert!(cx.debug_bounds("notification-centre").is_some());
}

/// The pointer that opened the centre still rests on the bell, right
/// above the panel's own buttons.
#[test]
fn the_tooltip_of_the_bell_does_not_cover_the_open_centre() {
    let (mut cx, _) = open(None);
    let bell = cx.debug_bounds("notifications").expect("the bell").center();
    let away = gpui::point(px(640.0), px(600.0));
    cx.simulate_mouse_move(bell, None, gpui::Modifiers::none());
    cx.executor()
        .advance_clock(crate::tokens::motion::TOOLTIP_DELAY);
    frame(&mut cx);
    assert!(cx.debug_bounds("tooltip").is_some());
    for round in 0..2 {
        cx.simulate_click(bell, gpui::Modifiers::none());
        frame(&mut cx);
        assert!(cx.debug_bounds("notification-centre").is_some());
        // The second time the pointer had not rested on it before.
        cx.executor()
            .advance_clock(crate::tokens::motion::TOOLTIP_DELAY);
        frame(&mut cx);
        assert!(cx.debug_bounds("tooltip").is_none(), "round {round}");
        cx.simulate_click(bell, gpui::Modifiers::none());
        frame(&mut cx);
        assert!(cx.debug_bounds("notification-centre").is_none());
        // It comes back with the next visit of the pointer.
        cx.simulate_mouse_move(away, None, gpui::Modifiers::none());
        frame(&mut cx);
        cx.simulate_mouse_move(bell, None, gpui::Modifiers::none());
        frame(&mut cx);
    }
    cx.executor()
        .advance_clock(crate::tokens::motion::TOOLTIP_DELAY);
    frame(&mut cx);
    assert!(cx.debug_bounds("tooltip").is_some(), "the centre is closed");
}

#[test]
fn a_toast_leaves_on_its_own_after_its_time() {
    let (mut cx, notifications) = open(None);
    cx.update(|_, cx| post(note("Replay saved"), cx));
    frame(&mut cx);
    assert!(cx.debug_bounds("toasts").is_some());
    cx.executor()
        .advance_clock(TOAST_FOR.saturating_sub(Duration::from_millis(500)));
    frame(&mut cx);
    assert!(cx.debug_bounds("toasts").is_some(), "still there");
    cx.executor().advance_clock(Duration::from_secs(1));
    frame(&mut cx);
    assert!(cx.debug_bounds("toasts").is_none(), "gone on its own");
    assert_eq!(
        notifications.read_with(&cx, |n, _| n.centre().all().count()),
        1,
        "kept in the centre"
    );
}

#[test]
fn what_another_thread_posts_reaches_the_window() {
    let inbox = Arc::new(NotificationInbox::default());
    let (mut cx, notifications) = open(Some(Arc::clone(&inbox)));
    let poster = Arc::clone(&inbox);
    std::thread::spawn(move || {
        poster.post(Notification::new(
            NotificationTone::Done,
            "The recording was converted to MP4.",
        ));
    })
    .join()
    .unwrap();
    assert_eq!(
        notifications.read_with(&cx, |n, _| n.centre().all().count()),
        0
    );
    cx.executor()
        .advance_clock(INBOX_PERIOD + Duration::from_millis(50));
    frame(&mut cx);
    let titles: Vec<_> = notifications.read_with(&cx, |n, _| {
        n.centre()
            .all()
            .map(|p| p.notification.title.to_string())
            .collect()
    });
    assert_eq!(titles, ["The recording was converted to MP4."]);
}

#[test]
fn an_inbox_nobody_posts_to_wakes_nothing() {
    let inbox = Arc::new(NotificationInbox::default());
    let (mut cx, notifications) = open(Some(Arc::clone(&inbox)));
    cx.executor().run_until_parked();
    let before = inbox.looks();
    // A minute in which nothing happens.
    cx.executor().advance_clock(Duration::from_secs(60));
    cx.executor().run_until_parked();
    let looks = inbox.looks() - before;
    println!("looks in the inbox in a minute with nothing posted: {looks}");
    assert_eq!(looks, 0);
    // What is posted is taken at once, in one look.
    inbox.post(Notification::new(NotificationTone::Done, "Saved."));
    inbox.post(Notification::new(NotificationTone::Done, "Saved again."));
    cx.executor().run_until_parked();
    frame(&mut cx);
    assert_eq!(inbox.looks() - before, 1);
    assert_eq!(
        notifications.read_with(&cx, |n, _| n.centre().all().count()),
        2
    );
}

#[test]
fn without_the_window_s_notifications_a_post_does_nothing() {
    let app = TestAppContext::single();
    app.update(|cx| post(note("Replay saved"), cx));
}

/// Press and release `key`, as a person does: GPUI clicks a focused
/// button on the key up.
fn press(cx: &mut VisualTestContext, key: &'static str) {
    let keystroke = gpui::Keystroke::parse(key).expect("a key name");
    cx.simulate_event(gpui::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
    frame(cx);
}

#[test]
fn the_shortcut_opens_the_centre_and_escape_closes_it() {
    let (mut cx, notifications, host) = open_host(None);
    cx.update(|_, cx| {
        post(
            Notification::new(NotificationTone::Failure, "Could not save the replay.")
                .with_details("the disk is full"),
            cx,
        );
    });
    frame(&mut cx);
    let focused = |cx: &mut VisualTestContext, handle: &gpui::FocusHandle| {
        cx.update(|window, _| handle.is_focused(window))
    };
    // On a view of the window.
    cx.update(|window, cx| host.focus(window, cx));
    frame(&mut cx);
    press(&mut cx, SHORTCUT);
    assert!(notifications.read_with(&cx, |n, _| n.is_open()));
    let close = notifications.read_with(&cx, |n, _| n.close_stop.clone());
    assert!(focused(&mut cx, &close), "on Close");
    assert!(cx.debug_bounds("focus-ring").is_some(), "the ring shows it");

    // Tab walks on to the notification's Copy details; Enter copies.
    let copy = notifications.read_with(&cx, |n, _| n.card_stops[0].copy.clone());
    for _ in 0..4 {
        if focused(&mut cx, &copy) {
            break;
        }
        press(&mut cx, "tab");
    }
    assert!(focused(&mut cx, &copy), "on Copy details");
    press(&mut cx, "enter");
    let held = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(held.as_deref(), Some("the disk is full"));

    // Escape closes the panel and gives the focus back to the view.
    press(&mut cx, "escape");
    assert!(!notifications.read_with(&cx, |n, _| n.is_open()));
    assert!(focused(&mut cx, &host), "back on the view");
    // The shortcut again opens it; once more closes it.
    press(&mut cx, SHORTCUT);
    assert!(notifications.read_with(&cx, |n, _| n.is_open()));
    press(&mut cx, SHORTCUT);
    assert!(!notifications.read_with(&cx, |n, _| n.is_open()));
}

#[test]
fn every_stop_of_the_notifications_is_offered_to_the_views() {
    let (cx, notifications) = open(None);
    let stops = notifications.read_with(&cx, |n, _| n.focus_stops().count());
    assert_eq!(stops, 2 + 2 * (MAX_TOASTS + CAPACITY));
}

#[test]
fn hiding_the_focused_toast_lets_the_focus_go() {
    let (mut cx, notifications) = open(None);
    cx.update(|_, cx| post(note("Replay saved"), cx));
    frame(&mut cx);
    // Tab to the toast's Hide, then Enter.
    let hide = notifications.read_with(&cx, |n, _| n.toast_stops[0].close.clone());
    cx.update(|window, cx| hide.focus(window, cx));
    frame(&mut cx);
    press(&mut cx, "enter");
    frame(&mut cx);
    assert_eq!(
        notifications.read_with(&cx, |n, cx| n
            .centre
            .toasts(cx.background_executor().now())
            .len()),
        0
    );
    assert!(
        !on_a_stop(&mut cx, &notifications),
        "no hidden stop keeps it"
    );
}

#[test]
fn a_toast_that_goes_while_focused_lets_the_focus_go() {
    let (mut cx, notifications) = open(None);
    cx.update(|_, cx| post(note("Replay saved"), cx));
    frame(&mut cx);
    let copy = notifications.read_with(&cx, |n, _| n.toast_stops[0].close.clone());
    cx.update(|window, cx| copy.focus(window, cx));
    frame(&mut cx);
    cx.executor()
        .advance_clock(TOAST_FOR + Duration::from_millis(100));
    frame(&mut cx);
    frame(&mut cx);
    assert!(
        !on_a_stop(&mut cx, &notifications),
        "no hidden stop keeps it"
    );
}

#[test]
fn a_click_on_the_button_opens_and_closes_without_keeping_the_focus() {
    let (mut cx, notifications) = open(None);
    cx.update(|window, cx| {
        notifications.update(cx, |n, cx| n.toggle(window, cx));
    });
    frame(&mut cx);
    assert!(on_a_stop(&mut cx, &notifications), "on Close");
    cx.update(|window, cx| {
        notifications.update(cx, |n, cx| n.toggle(window, cx));
    });
    frame(&mut cx);
    assert!(!on_a_stop(&mut cx, &notifications));
    let bell = notifications.read_with(&cx, |n, _| n.bell.clone());
    assert!(!cx.update(|window, _| bell.is_focused(window)));
}

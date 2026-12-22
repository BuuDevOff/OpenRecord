//! A second start of Open Record reaches the window of the first
//! (ADR-0314): it comes forward, then the second start is answered. In
//! GPUI's test window (nothing on screen).

use std::sync::{Arc, Mutex};

use gpui::{px, size, Entity, TestAppContext, VisualTestContext};
use openrecord_application::ports::second_start::{SecondStart, SecondStartSender, SecondStarts};

use super::Shell;
use crate::locale::{text, Key, Language};
use crate::services::UiServices;
use crate::theme::ThemeSettings;

fn open() -> (VisualTestContext, Entity<Shell>, SecondStartSender) {
    let (sender, starts) = SecondStarts::channel();
    let mut services = UiServices::in_memory();
    services.startup.second_starts = Some(Arc::new(starts));
    let mut app = TestAppContext::single();
    app.set_global(services);
    let window = app.open_window(size(px(1440.0), px(900.0)), |window, cx| {
        Shell::new(ThemeSettings::default(), window, cx)
    });
    let shell = window.root(&mut app).expect("the shell");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    // Another window has the focus.
    cx.deactivate_window();
    cx.run_until_parked();
    (cx, shell, sender)
}

fn active(cx: &mut VisualTestContext) -> bool {
    cx.update(|window, _| window.is_window_active())
}

#[test]
fn the_window_comes_forward_before_the_second_start_is_answered() {
    let (mut cx, _shell, sender) = open();
    assert!(sender.is_taken(), "the window takes the starts as it opens");
    assert!(!active(&mut cx));
    let answered = Arc::new(Mutex::new(0));
    // Twice: the watch goes on after the first.
    for count in 1..=2 {
        let answers = Arc::clone(&answered);
        sender.post(SecondStart::new(false, move || {
            *answers.lock().unwrap() += 1;
        }));
        cx.run_until_parked();
        assert_eq!(*answered.lock().unwrap(), count);
        assert!(active(&mut cx), "in front");
        cx.deactivate_window();
        cx.run_until_parked();
    }
}

#[test]
fn a_second_start_in_safe_mode_is_told_to_close_the_first() {
    let (cx, shell, sender) = open();
    let titles = |cx: &VisualTestContext| {
        shell.read_with(cx, |shell, cx| shell.notifications.read(cx).titles())
    };
    sender.post(SecondStart::new(false, || {}));
    cx.run_until_parked();
    assert_eq!(titles(&cx), Vec::<String>::new(), "nothing to say");
    sender.post(SecondStart::new(true, || {}));
    cx.run_until_parked();
    assert_eq!(
        titles(&cx),
        [text(Key::SafeModeAlreadyOpen, Language::English)]
    );
}

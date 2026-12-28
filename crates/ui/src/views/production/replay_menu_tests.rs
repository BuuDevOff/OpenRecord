//! The menu a right click on Replay or on Clips opens, in a headless
//! window: what is kept, the keyboard, and what closes it.

use gpui::{Modifiers, MouseButton, VisualTestContext};
use openrecord_application::ports::clips::{ClipState, ClipStatus};
use openrecord_application::ports::preferences::ReplayPreferences;

use super::media_fakes::{file, frames, open, press, FakeReplay, Opened};
use crate::media::MediaServices;
use crate::services::UiServices;

fn opened() -> Opened {
    open(
        MediaServices {
            replay: Some(FakeReplay::answering(Ok(file("Replay.mp4"))) as _),
            ..MediaServices::none()
        },
        None,
    )
}

fn click(cx: &mut VisualTestContext, selector: &'static str, button: MouseButton) {
    let at = cx.debug_bounds(selector).expect(selector).center();
    cx.simulate_mouse_down(at, button, Modifiers::none());
    cx.simulate_mouse_up(at, button, Modifiers::none());
    frames(cx, 3);
}

fn is_open(cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds("replay-menu").is_some()
}

fn kept(cx: &mut VisualTestContext) -> Option<ReplayPreferences> {
    cx.update(|_, cx| cx.global::<UiServices>().preferences.replay_preferences())
        .expect("the preference is read")
}

#[test]
fn a_right_click_on_replay_sets_the_length_and_the_memory_it_needs() {
    let Opened { mut cx, view } = opened();
    click(&mut cx, "replay", MouseButton::Right);
    assert!(is_open(&mut cx));
    // 15 s, 30 s, then one minute.
    click(&mut cx, "replay-menu-item-2", MouseButton::Left);
    assert!(!is_open(&mut cx), "a choice closes the menu");
    let minute = ReplayPreferences {
        seconds: 60,
        max_mib: 256,
    };
    assert_eq!(kept(&mut cx), Some(minute));
    let said = cx.update(|_, cx| {
        let controls = view.read(cx).capture.controls([true, false]);
        controls.note.map(|note| note.to_string())
    });
    assert_eq!(said.as_deref(), Some("Clips now last up to 1 min."));

    // Back to the usual length: the larger cap stays.
    click(&mut cx, "replay", MouseButton::Right);
    click(&mut cx, "replay-menu-item-0", MouseButton::Left);
    assert_eq!(
        kept(&mut cx).map(|kept| (kept.seconds, kept.max_mib)),
        Some((15, 256))
    );
}

#[test]
fn the_keyboard_opens_walks_chooses_and_gives_the_focus_back() {
    let Opened { mut cx, view } = opened();
    let replay = cx.update(|window, cx| {
        let replay = view.read(cx).transport.replay.clone();
        replay.focus(window, cx);
        replay
    });
    frames(&mut cx, 2);
    press(&mut cx, "shift-f10");
    frames(&mut cx, 3);
    assert!(is_open(&mut cx));
    press(&mut cx, "escape");
    frames(&mut cx, 3);
    assert!(!is_open(&mut cx));
    assert!(cx.update(|window, _| replay.is_focused(window)));
    assert_eq!(kept(&mut cx), None, "Escape changes nothing");

    press(&mut cx, "shift-f10");
    frames(&mut cx, 3);
    press(&mut cx, "down");
    press(&mut cx, "enter");
    frames(&mut cx, 3);
    assert!(!is_open(&mut cx));
    assert_eq!(kept(&mut cx).map(|kept| kept.seconds), Some(30));
    assert!(cx.update(|window, _| replay.is_focused(window)));
}

#[test]
fn a_press_elsewhere_closes_it_and_no_replay_means_no_menu() {
    let Opened { mut cx, .. } = opened();
    click(&mut cx, "replay", MouseButton::Right);
    assert!(is_open(&mut cx));
    click(&mut cx, "screenshot", MouseButton::Left);
    assert!(!is_open(&mut cx));

    let Opened { mut cx, .. } = open(MediaServices::none(), None);
    click(&mut cx, "replay", MouseButton::Right);
    assert!(!is_open(&mut cx));
}

/// Clips that are off, whatever the switch says.
struct ClipsOff;

impl ClipStatus for ClipsOff {
    fn state(&self) -> ClipState {
        ClipState::Off
    }
}

#[test]
fn the_menu_keeps_clips_ready_where_the_bar_has_no_room_for_the_switch() {
    let Opened { mut cx, .. } = open(
        MediaServices {
            replay: Some(FakeReplay::answering(Ok(file("Replay.mp4"))) as _),
            clips: Some(std::sync::Arc::new(ClipsOff)),
            ..MediaServices::none()
        },
        None,
    );
    let kept = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| cx.global::<UiServices>().preferences.clipping())
            .expect("the switch is read")
    };
    assert!(!kept(&mut cx));
    // After the seven usual lengths, on and then off again.
    for on in [true, false] {
        click(&mut cx, "replay", MouseButton::Right);
        click(&mut cx, "replay-menu-item-7", MouseButton::Left);
        assert!(!is_open(&mut cx));
        assert_eq!(kept(&mut cx), on);
    }
}

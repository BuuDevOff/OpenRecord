//! The shell from the keyboard alone, with no pointer at all: Tab walks
//! every stop of a tab, the tab bar included, and comes back to where it
//! started; Shift+Tab walks the same stops the other way; the tab bar
//! switches tabs. The shell is at 1440 x 900 over in-memory services in
//! GPUI's test window (nothing on screen).

use gpui::{
    px, size, Entity, FocusHandle, KeyDownEvent, KeyUpEvent, Keystroke, TestAppContext,
    VisualTestContext, Window,
};

use super::{Shell, Tab};
use crate::services::UiServices;
use crate::theme::ThemeSettings;

/// More presses than any tab has stops.
const MOST_STOPS: usize = 300;

fn open() -> (VisualTestContext, Entity<Shell>) {
    open_with(UiServices::in_memory())
}

fn open_with(services: UiServices) -> (VisualTestContext, Entity<Shell>) {
    let mut app = TestAppContext::single();
    app.set_global(services);
    let window = app.open_window(size(px(1440.0), px(900.0)), |window, cx| {
        Shell::new(ThemeSettings::default(), window, cx)
    });
    let shell = window
        .root(&mut app)
        .expect("the window's root is the shell");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    for _ in 0..10 {
        frame(&mut cx);
    }
    (cx, shell)
}

fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
}

/// Press and release `key`, then draw a frame.
fn press(cx: &mut VisualTestContext, key: &'static str) {
    let keystroke = Keystroke::parse(key).expect("a key name");
    cx.simulate_event(KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(KeyUpEvent { keystroke });
    frame(cx);
}

fn focused(cx: &mut VisualTestContext) -> Option<FocusHandle> {
    cx.update(|window, cx| window.focused(cx))
}

fn tab_bar(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> FocusHandle {
    shell.read_with(cx, |shell, _| shell.tabs_focus.clone())
}

/// The stops Tab visits from the focus it starts at, in order, the start
/// first. Fails if Tab ever leaves the window, stays put, or comes back to
/// a stop other than the start.
fn tab_cycle(cx: &mut VisualTestContext) -> Vec<FocusHandle> {
    let start = focused(cx).expect("a stop has the focus");
    let mut stops = vec![start.clone()];
    for _ in 0..MOST_STOPS {
        press(cx, "tab");
        let now = focused(cx).expect("Tab keeps the focus in the window");
        if now == start {
            return stops;
        }
        let seen = stops.iter().position(|stop| *stop == now);
        assert_eq!(
            seen,
            None,
            "Tab came back to stop {seen:?} of {}",
            stops.len()
        );
        stops.push(now);
    }
    panic!("Tab did not come back to its start in {MOST_STOPS} presses");
}

/// Shift+Tab from the start of `stops` visits them in reverse order and
/// ends at the start.
fn assert_shift_tab_walks_back(cx: &mut VisualTestContext, stops: &[FocusHandle]) {
    let expected = stops[1..].iter().rev().chain(std::iter::once(&stops[0]));
    for (step, stop) in expected.enumerate() {
        press(cx, "shift-tab");
        let now = focused(cx);
        let at = now
            .as_ref()
            .and_then(|now| stops.iter().position(|s| s == now));
        let want = stops.iter().position(|s| s == stop);
        assert!(
            now.as_ref() == Some(stop),
            "Shift+Tab press {} of {}: at stop {at:?}, expected stop {want:?}",
            step + 1,
            stops.len()
        );
    }
}

#[test]
fn tab_reaches_the_tab_bar_from_production_and_shift_tab_walks_back() {
    let (mut cx, shell) = open();
    // From the focus the Production view takes when it is first shown.
    cx.update(Window::focus_next);
    frame(&mut cx);
    let stops = tab_cycle(&mut cx);
    let bar = tab_bar(&shell, &mut cx);
    assert!(stops.contains(&bar), "Tab never reaches the tab bar");
    // The tab bar, the scenes rail, the three splitters, the seven
    // controls of the transport bar and the four layout buttons.
    assert!(stops.len() >= 16, "only {} stops", stops.len());
    assert_shift_tab_walks_back(&mut cx, &stops);
}

#[test]
fn the_tab_bar_opens_settings_whose_stops_tab_walks_both_ways() {
    let (mut cx, shell) = open();
    let bar = tab_bar(&shell, &mut cx);
    cx.update(|window, cx| window.focus(&bar, cx));
    frame(&mut cx);
    // Right then Enter selects the next tab, Settings; the focus stays
    // on the tab bar.
    press(&mut cx, "right");
    press(&mut cx, "enter");
    assert_eq!(shell.read_with(&cx, |shell, _| shell.tab), Tab::Settings);
    assert_eq!(focused(&mut cx).as_ref(), Some(&bar));
    // General, the first category, offers the language choice and the
    // system notifications switch in a test build, which never looks for
    // updates: the tab bar, the search field, the category rail, the
    // language choice and the switch are its stops.
    assert_eq!(tab_cycle(&mut cx).len(), 5);
    // Tab past the search field to the rail, Down to Appearance.
    press(&mut cx, "tab");
    press(&mut cx, "tab");
    press(&mut cx, "down");
    let stops = tab_cycle(&mut cx);
    println!("Settings > Appearance: {} stops", stops.len());
    // The rail, the tab bar, the theme cards, the sliders, the material,
    // the switches, Motion and the three layouts.
    assert!(stops.len() >= 12, "only {} stops", stops.len());
    assert_shift_tab_walks_back(&mut cx, &stops);
    // Left then Enter goes back to Production.
    cx.update(|window, cx| window.focus(&bar, cx));
    frame(&mut cx);
    press(&mut cx, "left");
    press(&mut cx, "enter");
    assert_eq!(shell.read_with(&cx, |shell, _| shell.tab), Tab::Production);
}

#[test]
fn a_quick_trip_to_settings_reads_the_channels_again() {
    use openrecord_application::services::destinations::DestinationDraft;
    use openrecord_domain::platform::PlatformId;
    use openrecord_domain::stream::Protocol;

    let services = UiServices::in_memory();
    let draft = DestinationDraft {
        platform: PlatformId::custom(),
        channel: "Mine".to_owned(),
        protocol: Protocol::Rtmps,
        ingest_url: Some("rtmps://live.example.invalid/app".to_owned()),
        enabled: false,
    };
    let id = services.destination_service.add(&draft, None).unwrap();
    let (mut cx, shell) = open_with(services.clone());
    let on = |cx: &VisualTestContext| {
        shell.read_with(cx, |shell, cx| shell.production.read(cx).channels_on())
    };
    assert_eq!(on(&cx), 0);

    // There and back with no time on the clock.
    shell.update(&mut cx, |shell, cx| shell.select_tab(Tab::Settings, cx));
    frame(&mut cx);
    services.destination_service.set_enabled(id, true).unwrap();
    shell.update(&mut cx, |shell, cx| shell.select_tab(Tab::Production, cx));
    frame(&mut cx);
    frame(&mut cx);
    assert_eq!(on(&cx), 1);
}

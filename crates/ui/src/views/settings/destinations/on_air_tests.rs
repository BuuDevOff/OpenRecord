//! Settings > Destinations while a stream runs: a destination switched
//! off or removed there leaves the air, as on the Channels panel. In
//! memory, over a Go Live that answers at once.

use std::sync::{Arc, Mutex};

use gpui::{px, size, TestAppContext, VisualTestContext, WeakEntity, Window};
use openrecord_application::ports::destinations::Secret;
use openrecord_application::ports::live::{GoLive, LiveError, LiveStatus};
use openrecord_application::services::destinations::DestinationDraft;
use openrecord_application::services::live::{NOT_IN_STREAM, STOP_ONE_FAILED};
use openrecord_domain::platform::{PlatformId, CUSTOM};
use openrecord_domain::stream::Protocol;

use super::super::SettingsCategory;
use super::*;
use crate::theme::{Appearance, ThemeSettings};

/// A stream of the destinations it holds; what it was asked, in order.
struct OnAir {
    live: bool,
    holds: Vec<u64>,
    /// Whether a stop fails.
    stuck: bool,
    asked: Mutex<Vec<(u64, bool)>>,
}

impl OnAir {
    fn switch(&self, id: DestinationId, on: bool) -> Result<(), LiveError> {
        if !self.live {
            return Err(LiveError::NotLive);
        }
        self.asked.lock().unwrap().push((id.get(), on));
        if !self.holds.contains(&id.get()) {
            return Err(LiveError::Failed(NOT_IN_STREAM.to_owned()));
        }
        if self.stuck {
            return Err(LiveError::Failed(STOP_ONE_FAILED.to_owned()));
        }
        Ok(())
    }

    fn asked(&self) -> Vec<(u64, bool)> {
        self.asked.lock().unwrap().clone()
    }
}

impl GoLive for OnAir {
    fn status(&self) -> LiveStatus {
        if self.live {
            LiveStatus::Live { destinations: 1 }
        } else {
            LiveStatus::Ready { problem: None }
        }
    }

    fn start(&self) -> Result<usize, LiveError> {
        Err(LiveError::Busy)
    }

    fn stop(&self) -> Result<(), LiveError> {
        panic!("a change of one destination never ends the stream");
    }

    fn retry(&self, _destination: DestinationId) -> Result<(), LiveError> {
        Err(LiveError::NotFailed)
    }

    fn stop_destination(&self, destination: DestinationId) -> Result<(), LiveError> {
        self.switch(destination, false)
    }

    fn start_destination(&self, destination: DestinationId) -> Result<(), LiveError> {
        self.switch(destination, true)
    }
}

/// The Destinations page with two destinations on, over `live`.
fn open(live: &Arc<OnAir>) -> (VisualTestContext, Entity<SettingsView>) {
    let services = UiServices {
        live: Arc::clone(live) as Arc<dyn GoLive>,
        ..UiServices::in_memory()
    }
    .with_destination_service();
    for name in ["one", "two"] {
        let draft = DestinationDraft {
            platform: PlatformId::custom(),
            channel: name.to_owned(),
            protocol: Protocol::Rtmps,
            ingest_url: Some("rtmps://live.example.invalid/app".to_owned()),
            enabled: true,
        };
        let key = Secret::new("test-key".to_owned());
        services.destination_service.add(&draft, Some(key)).unwrap();
    }
    let mut app = TestAppContext::single();
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1200.0), px(800.0)), |_, cx| {
        let mut view = SettingsView::new(WeakEntity::new_invalid(), cx);
        view.select(SettingsCategory::Destinations, cx);
        view
    });
    let view = window.root(&mut app).expect("the window's root");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    frame(&mut cx);
    (cx, view)
}

fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
}

fn notice(cx: &VisualTestContext, view: &Entity<SettingsView>) -> Option<String> {
    view.read_with(cx, |view, _| {
        view.destinations.notice.as_ref().map(Sentence::said)
    })
}

fn on_air(live: bool, holds: &[u64], stuck: bool) -> Arc<OnAir> {
    Arc::new(OnAir {
        live,
        holds: holds.to_vec(),
        stuck,
        asked: Mutex::default(),
    })
}

#[test]
fn a_destination_switched_or_removed_in_settings_leaves_the_air_alone() {
    let live = on_air(true, &[1, 2], false);
    let (mut cx, view) = open(&live);
    let (one, two) = (DestinationId::from_raw(1), DestinationId::from_raw(2));
    view.update(&mut cx, |view, cx| view.toggle_destination(one, cx));
    frame(&mut cx);
    assert_eq!(live.asked(), [(1, false)]);
    view.update(&mut cx, |view, cx| view.toggle_destination(one, cx));
    frame(&mut cx);
    assert_eq!(live.asked(), [(1, false), (1, true)]);
    view.update(&mut cx, |view, cx| view.remove_destination(two, cx));
    frame(&mut cx);
    assert_eq!(live.asked()[2..], [(2, false)]);
    let left = view.read_with(&cx, |view, _| view.destinations.listed().len());
    assert_eq!(left, 1);
    assert_eq!(notice(&cx, &view), None);
}

#[test]
fn a_removed_destination_that_stays_on_the_air_is_said_above_the_list() {
    let live = on_air(true, &[2], true);
    let (mut cx, view) = open(&live);
    let two = DestinationId::from_raw(2);
    view.update(&mut cx, |view, cx| view.remove_destination(two, cx));
    frame(&mut cx);
    let said = notice(&cx, &view).expect("the failure is said");
    // No row is left to stop it with: it says how.
    assert_eq!(
        said,
        "The destination is removed. The channel could not be stopped: end the stream to stop it."
    );
}

#[test]
fn a_destination_the_stream_does_not_hold_says_when_it_joins() {
    let live = on_air(true, &[1], false);
    let (mut cx, view) = open(&live);
    let two = DestinationId::from_raw(2);
    // Off: it was not on the air, nothing to say. On: it waits.
    view.update(&mut cx, |view, cx| view.toggle_destination(two, cx));
    frame(&mut cx);
    assert_eq!(notice(&cx, &view), None);
    view.update(&mut cx, |view, cx| view.toggle_destination(two, cx));
    frame(&mut cx);
    let said = notice(&cx, &view).expect("why it is not on the air");
    assert!(said.contains("it joins at the next Go Live"), "{said}");
}

#[test]
fn a_destination_added_while_live_says_when_it_joins() {
    for (streams, said) in [(true, true), (false, false)] {
        let live = on_air(streams, &[1, 2], false);
        let (mut cx, view) = open(&live);
        view.update(&mut cx, |view, cx| {
            let url = "rtmps://backup.example.invalid/app";
            view.open_form(FormModel::add(&CUSTOM), "three", url, cx);
            view.set_form_protocol(Protocol::Rtmps, cx);
            view.save_form(cx);
        });
        frame(&mut cx);
        let count = view.read_with(&cx, |view, _| view.destinations.listed().len());
        assert_eq!(count, 3, "it is saved");
        let notice = notice(&cx, &view);
        let joins = notice.is_some_and(|text| text.contains("joins at the next Go Live"));
        assert_eq!(joins, said);
        // Nothing goes on the air without a press on its switch.
        assert_eq!(live.asked(), []);
    }
}

#[test]
fn without_a_stream_the_page_only_saves() {
    let live = on_air(false, &[], false);
    let (mut cx, view) = open(&live);
    for _ in 0..2 {
        view.update(&mut cx, |view, cx| {
            view.toggle_destination(DestinationId::from_raw(1), cx);
        });
        frame(&mut cx);
        assert_eq!(notice(&cx, &view), None);
    }
    view.update(&mut cx, |view, cx| {
        view.remove_destination(DestinationId::from_raw(2), cx);
    });
    frame(&mut cx);
    assert_eq!((live.asked(), notice(&cx, &view)), (Vec::new(), None));
}

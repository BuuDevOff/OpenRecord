//! Settings > Destinations while a stream runs: a destination edited there.
//! In memory, over a Go Live that streams nothing.

use std::sync::{Arc, Mutex};

use gpui::{px, size, TestAppContext, VisualTestContext, WeakEntity, Window};
use openrecord_application::ports::destinations::Secret;
use openrecord_application::ports::live::{GoLive, LiveError};
use openrecord_application::ports::streaming::{
    DestinationStatus, LinkStatus, OutputCounters, StreamFailure, StreamStatusPort,
};
use openrecord_application::services::destinations::DestinationDraft;
use openrecord_domain::platform::{PlatformId, PLATFORMS};
use openrecord_domain::stream::Protocol;

use super::super::SettingsCategory;
use super::*;
use crate::theme::{Appearance, ThemeSettings};

/// A stream with one channel in `link`; the titles it was asked to set.
struct Streaming {
    live: bool,
    link: LinkStatus,
    titles: Mutex<Vec<u64>>,
}

impl GoLive for Streaming {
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
        panic!("an edit never ends the stream");
    }

    fn retry(&self, _: DestinationId) -> Result<(), LiveError> {
        panic!("an edit never connects a channel again");
    }

    fn set_title(&self, destination: DestinationId) -> Result<(), LiveError> {
        self.titles.lock().unwrap().push(destination.get());
        Ok(())
    }
}

impl StreamStatusPort for Streaming {
    fn statuses(&self) -> Vec<DestinationStatus> {
        vec![DestinationStatus {
            destination: DestinationId::from_raw(1),
            status: self.link,
            counters: OutputCounters::default(),
            live_for: None,
        }]
    }

    fn subscribe(&self) -> crossbeam_channel::Receiver<DestinationStatus> {
        crossbeam_channel::never()
    }
}

/// Save the first destination with a new `key`, `title` and `name`, where
/// given; what the page says above the list, and the titles asked.
fn edit(
    live: bool,
    link: LinkStatus,
    (key, title, name): (Option<&str>, Option<&str>, &str),
) -> (Option<String>, Vec<u64>) {
    let stream = Arc::new(Streaming {
        live,
        link,
        titles: Mutex::default(),
    });
    let services = UiServices {
        live: Arc::clone(&stream) as Arc<dyn GoLive>,
        stream_status: Arc::clone(&stream) as Arc<dyn StreamStatusPort>,
        ..UiServices::in_memory()
    }
    .with_destination_service();
    let draft = DestinationDraft {
        // Its titles are set by Open Record.
        platform: PlatformId::new("twitch"),
        channel: "nova".to_owned(),
        protocol: Protocol::Rtmps,
        ingest_url: Some("rtmps://live.example.invalid/app".to_owned()),
        enabled: true,
    };
    let key_before = Secret::new("test-key".to_owned());
    let service = Arc::clone(&services.destination_service);
    service.add(&draft, Some(key_before)).unwrap();
    let saved = service.list().unwrap().remove(0);
    let mut app = TestAppContext::single();
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let twitch = PLATFORMS.iter().find(|platform| platform.id == "twitch");
    let twitch = twitch.expect("in the catalog");
    let window = app.open_window(size(px(1200.0), px(800.0)), |_, cx| {
        let mut view = SettingsView::new(WeakEntity::new_invalid(), cx);
        view.select(SettingsCategory::Destinations, cx);
        view
    });
    let view = window.root(&mut app).expect("the window's root");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    frame(&mut cx);
    view.update(&mut cx, |view, cx| {
        let (model, url) = FormModel::edit(&saved, twitch, true);
        view.open_form(model, name, &url, cx);
        let Flow::Form(form) = &mut view.destinations.flow else {
            panic!("the form is open");
        };
        let field = |text: &str, cx: &mut Context<'_, SettingsView>| {
            cx.new(|cx| TextInput::plain("", "Test field", 200, cx).with_text(text))
        };
        if let Some(key) = key {
            form.key = field(key, cx);
        }
        if let Some(title) = title {
            form.title = field(title, cx);
        }
        view.save_form(cx);
    });
    frame(&mut cx);
    assert_eq!(service.list().unwrap()[0].channel, name, "it is saved");
    let said = view.read_with(&cx, |view, _| {
        view.destinations.notice.as_ref().map(Sentence::said)
    });
    let titles = stream.titles.lock().unwrap().clone();
    (said, titles)
}

fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
}

const LIVE: LinkStatus = LinkStatus::Live {
    bitrate_kbps: 6_000,
    dropped_frames: 0,
    congested: false,
};

/// The platform gave a new key: the running connection keeps the former
/// one, and the page says so and how to use the new one, never the key.
#[test]
fn a_key_changed_on_air_says_when_it_is_used() {
    let new_key = (Some("a-new-test-key"), None, "nova");
    let (said, titles) = edit(true, LIVE, new_key);
    let said = said.expect("the page says it");
    assert!(
        said.contains("former key and server: turn it off, then on again"),
        "{said}"
    );
    assert!(!said.contains("test-key"), "{said}");
    assert_eq!(titles, [0; 0]);

    // Nothing to say without a stream, for a channel that is off, or for
    // one that failed: it connects with what is saved.
    let failed = LinkStatus::Failed {
        reason: StreamFailure::Rejected,
    };
    for (live, link) in [(false, LIVE), (true, LinkStatus::Stopped), (true, failed)] {
        assert_eq!(edit(live, link, new_key).0, None, "{live} {link:?}");
    }
    // Its name is nobody's but the user's.
    assert_eq!(edit(true, LIVE, (None, None, "nova 2")), (None, vec![]));
}

#[test]
fn a_title_changed_on_air_goes_to_the_platform_at_once() {
    let new_title = (None, Some("Night run"), "nova");
    assert_eq!(edit(true, LIVE, new_title), (None, vec![1]));
    assert_eq!(edit(false, LIVE, new_title), (None, vec![]));
}

//! The upload warning in the Production view (ADR-0179): the press that
//! follows it goes live, unless a channel's switch moved meanwhile. In
//! memory, over a Go Live that starts nothing.

use std::sync::{Arc, Mutex};

use gpui::{px, size, TestAppContext, VisualTestContext};
use openrecord_application::ports::live::upload::{
    CapacitySource, FanOut, UploadCapacity, UploadCheck, UploadNeed, UploadWarning,
};
use openrecord_application::ports::live::{GoLive, LiveError, LiveStatus};
use openrecord_application::services::destinations::DestinationDraft;
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::Protocol;

use super::controls::LiveAction;
use super::ProductionView;
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};

/// Always short of upload; what it was asked, in order.
#[derive(Default)]
struct ShortOfUpload(Mutex<Vec<&'static str>>);

impl ShortOfUpload {
    fn asked(&self) -> Vec<&'static str> {
        self.0.lock().unwrap().clone()
    }
}

impl GoLive for ShortOfUpload {
    fn status(&self) -> LiveStatus {
        LiveStatus::Ready { problem: None }
    }

    fn start(&self) -> Result<usize, LiveError> {
        self.0.lock().unwrap().push("start");
        Err(LiveError::Busy)
    }

    fn stop(&self) -> Result<(), LiveError> {
        Err(LiveError::NotLive)
    }

    fn retry(&self, _: DestinationId) -> Result<(), LiveError> {
        Err(LiveError::NotFailed)
    }

    fn upload_check(&self) -> UploadCheck {
        self.0.lock().unwrap().push("check");
        UploadCheck::Warn(UploadWarning {
            need: UploadNeed {
                media_kbps: 12_320,
                overhead_kbps: 494,
                connections: 2,
                fan_out: FanOut::Direct,
                audio_assumed: true,
            },
            capacity: UploadCapacity {
                kbps: 10_000,
                source: CapacitySource::Entered,
            },
            margin_percent: 25,
            usable_kbps: 7_500,
        })
    }
}

#[test]
fn a_switch_moved_after_the_warning_has_the_upload_checked_again() {
    let live = Arc::new(ShortOfUpload::default());
    let services = UiServices {
        live: Arc::clone(&live) as Arc<dyn GoLive>,
        ..UiServices::in_memory()
    }
    .with_destination_service();
    let add = |enabled| {
        let draft = DestinationDraft {
            platform: PlatformId::custom(),
            channel: "sample".into(),
            protocol: Protocol::Rtmp,
            ingest_url: Some("rtmp://live.example.invalid/app".into()),
            enabled,
        };
        services.destination_service.add(&draft, None).unwrap()
    };
    add(true);
    let second = add(false);
    let mut app = TestAppContext::single();
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1440.0), px(900.0)), |_, cx| ProductionView::new(cx));
    let view = window.root(&mut app).expect("the window's root");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    let press = |cx: &mut VisualTestContext| {
        view.update(cx, |view, cx| view.run_live(LiveAction::Start, cx));
        cx.run_until_parked();
    };

    press(&mut cx);
    assert_eq!(live.asked(), ["check"], "held back, with the warning");
    // One more channel needs still more upload.
    view.update(&mut cx, |view, cx| view.toggle_channel(second, cx));
    cx.run_until_parked();
    press(&mut cx);
    assert_eq!(live.asked(), ["check", "check"], "not started unchecked");
    press(&mut cx);
    assert_eq!(live.asked(), ["check", "check", "start"]);
}

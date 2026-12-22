//! The adaptive policy's steps reaching the window: the preview cap and
//! the notifications, over a policy whose board the test writes.

use std::sync::{Arc, Mutex, PoisonError};

use gpui::{AppContext as _, TestAppContext};
use openrecord_application::in_memory::{
    InMemoryPreferencesStore, NoStreamStatus, UnavailableResourceMonitor,
};
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::ports::resources::{NoMediaMeters, NoOutputMeters, ResourceMonitor};
use openrecord_application::services::adaptive_policy::{
    AdaptiveAnnouncer, AdaptiveService, AdaptiveSources, OutputsNow, PreviewLoadControl,
    RunningOutputs, StepReason, StreamRateControl,
};

use super::*;
use crate::native::notifications::Notifications;

/// Outputs that run what the test sets, and a stream rate control that
/// keeps every share it is asked for.
#[derive(Default)]
pub(crate) struct FakeOutputs {
    pub(crate) now: Mutex<OutputsNow>,
    pub(crate) shares: Mutex<Vec<u8>>,
}

impl RunningOutputs for FakeOutputs {
    fn now(&self) -> OutputsNow {
        *self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl StreamRateControl for FakeOutputs {
    fn set_stream_percent(&self, percent: u8, _recording_allowed: bool) -> Result<(), String> {
        self.shares
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(percent);
        Ok(())
    }
}

/// A policy over `store`, measuring nothing, over `outputs`.
pub(crate) fn service(
    store: Arc<dyn PreferencesStore>,
    outputs: &Arc<FakeOutputs>,
) -> Arc<AdaptiveService> {
    Arc::new(AdaptiveService::new(
        store,
        AdaptiveSources {
            monitor: Box::new(|| Arc::new(UnavailableResourceMonitor) as Arc<dyn ResourceMonitor>),
            meters: Arc::new(NoOutputMeters),
            media: Arc::new(NoMediaMeters),
            streams: Arc::new(NoStreamStatus),
            outputs: Arc::clone(outputs) as Arc<dyn RunningOutputs>,
        },
        Arc::clone(outputs) as Arc<dyn StreamRateControl>,
    ))
}

/// A view that follows the policy for as long as it lives.
struct Host;

/// The app, the window's notifications and the view that follows.
type Opened = (
    TestAppContext,
    gpui::Entity<Notifications>,
    gpui::Entity<Host>,
);

fn open(adaptive: Option<Arc<AdaptiveService>>) -> Opened {
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        adaptive,
        ..UiServices::in_memory()
    });
    let notifications = app.new(Notifications::from_services);
    let host = app.new(|cx| {
        follow(cx);
        Host
    });
    (app, notifications, host)
}

fn titles(app: &TestAppContext, notifications: &gpui::Entity<Notifications>) -> Vec<String> {
    notifications.read_with(app, |notifications, _| {
        notifications
            .centre()
            .all()
            .map(|posted| posted.notification.title.to_string())
            .collect()
    })
}

fn wait(app: &mut TestAppContext) {
    app.executor().advance_clock(PERIOD * 2);
    app.run_until_parked();
}

#[test]
fn the_board_caps_the_preview_and_each_step_is_told_once() {
    let outputs = Arc::new(FakeOutputs::default());
    let policy = service(Arc::new(InMemoryPreferencesStore::default()), &outputs);
    let (mut app, notifications, _host) = open(Some(Arc::clone(&policy)));
    app.update(|cx| PreviewQuality::choose(PreviewQuality::Balanced, cx));

    let lowered = AdaptiveChange::StreamBitrate {
        from_percent: 100,
        to_percent: 85,
        reason: StepReason::Loaded,
        recording_shares: false,
    };
    policy.board().set_preview_level(PreviewLevel::Lowest);
    policy.board().announce(&lowered);
    wait(&mut app);

    app.update(|cx| {
        assert_eq!(PreviewQuality::drawn(cx), PreviewQuality::Low);
        assert_eq!(
            PreviewQuality::current(cx),
            PreviewQuality::Balanced,
            "the user's choice stays"
        );
    });
    assert_eq!(
        titles(&app, &notifications),
        ["The stream is sent at 85% of its bitrate while the computer is loaded."]
    );
    wait(&mut app);
    assert_eq!(titles(&app, &notifications).len(), 1, "told once");

    policy.board().set_preview_level(PreviewLevel::Full);
    wait(&mut app);
    app.update(|cx| assert_eq!(PreviewQuality::drawn(cx), PreviewQuality::Balanced));
}

#[test]
fn without_a_policy_or_with_it_off_nothing_is_capped_or_told() {
    let outputs = Arc::new(FakeOutputs::default());
    let off = service(Arc::new(InMemoryPreferencesStore::default()), &outputs);
    for adaptive in [None, Some(Arc::clone(&off))] {
        let (mut app, notifications, _host) = open(adaptive);
        for _ in 0..6 {
            wait(&mut app);
            off.read_once();
        }
        app.update(|cx| assert_eq!(PreviewQuality::drawn(cx), PreviewQuality::Full));
        assert_eq!(titles(&app, &notifications), Vec::<String>::new());
    }
    assert_eq!(
        *outputs
            .shares
            .lock()
            .unwrap_or_else(PoisonError::into_inner),
        Vec::<u8>::new()
    );
}

#[test]
fn each_step_is_said_in_the_window_language_and_a_lowered_recording_warns() {
    let shared = AdaptiveChange::StreamBitrate {
        from_percent: 85,
        to_percent: 70,
        reason: StepReason::Loaded,
        recording_shares: true,
    };
    let notice_en = notice(shared, Language::English);
    assert_eq!(notice_en.tone, NotificationTone::Warning);
    assert_eq!(
        notice_en.body.as_deref(),
        Some("The recording shares the stream's encoder and follows it.")
    );
    let notice_fr = notice(shared, Language::French);
    assert!(notice_fr.title.contains("70\u{a0}%"), "{}", notice_fr.title);

    let back = AdaptiveChange::StreamBitrate {
        from_percent: 85,
        to_percent: 100,
        reason: StepReason::RecordingJoined,
        recording_shares: true,
    };
    let told = notice(back, Language::English);
    assert_eq!(
        told.tone,
        NotificationTone::Info,
        "giving it back is no warning"
    );
    assert_eq!(
        told.title.as_ref(),
        "The stream is back at its full bitrate."
    );

    for (to, key) in [
        (PreviewLevel::Reduced, Key::AdaptivePreviewReduced),
        (PreviewLevel::Lowest, Key::AdaptivePreviewLowest),
        (PreviewLevel::Full, Key::AdaptivePreviewFull),
    ] {
        let step = AdaptiveChange::Preview {
            from: PreviewLevel::Full,
            to,
            reason: StepReason::Loaded,
        };
        for language in Language::ALL {
            let told = notice(step, language);
            assert_eq!(told.title.as_ref(), text(key, language));
            assert_eq!(told.tone, NotificationTone::Info);
            assert!(told.body.is_none());
        }
    }
}

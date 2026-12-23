//! The notification of a software encoder that does not keep up, over
//! meters the test writes.

use std::sync::{Mutex, PoisonError};

use gpui::{px, size, AppContext as _, TestAppContext};
use openrecord_application::ports::resources::{DroppedFrames, OutputMeters, OutputSnapshot};
use openrecord_application::services::encoder_settings::output::OutputEncoder;
use openrecord_application::services::encoder_settings::output_plan::OutputEncoderSource;
use openrecord_application::services::software_encoding::{SoftwareEncoder, WINDOW};

use super::*;
use crate::native::notifications::Notifications;
use crate::theme::ThemeSettings;
use crate::views::Shell;

/// Outputs that handle 30 frames between two readings and leave out what
/// the test sets; `None` while nothing runs.
#[derive(Default)]
struct Outputs {
    lost_each: Mutex<Option<u64>>,
    now: Mutex<DroppedFrames>,
}

impl OutputMeters for Outputs {
    fn sample(&self) -> OutputSnapshot {
        let lost = *self
            .lost_each
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut now = self.now.lock().unwrap_or_else(PoisonError::into_inner);
        OutputSnapshot {
            dropped: lost.map(|lost| {
                now.frames += 30;
                now.lost += lost;
                *now
            }),
            ..OutputSnapshot::default()
        }
    }
}

struct Encodes(Option<SoftwareEncoding>);

impl OutputEncoderSource for Encodes {
    fn output_encoder(&self) -> Option<OutputEncoder> {
        None
    }

    fn software_encoding(&self) -> Option<SoftwareEncoding> {
        self.0
    }
}

const RAV1E: SoftwareEncoding = SoftwareEncoding {
    encoder: SoftwareEncoder::Rav1e,
    most_pixels: Some(640 * 360),
    shares_encoder: false,
    faster_preset: false,
};

struct Host;

/// What the notifications say, title and body, after `seconds` with
/// `lost` of each 30 frames left out by an encoder that is `encoding`.
fn told(encoding: Option<SoftwareEncoding>, lost: Option<u64>, seconds: usize) -> Vec<String> {
    let outputs = Arc::new(Outputs::default());
    *outputs.lost_each.lock().unwrap() = lost;
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        output_meters: Arc::clone(&outputs) as _,
        output_encoder: Arc::new(Encodes(encoding)),
        ..UiServices::in_memory()
    });
    let notifications = app.new(Notifications::from_services);
    let _host = app.new(|cx| {
        follow(cx);
        Host
    });
    for _ in 0..seconds {
        app.executor().advance_clock(PERIOD);
        app.run_until_parked();
    }
    notifications.read_with(&app, |notifications, _| {
        notifications
            .centre()
            .all()
            .map(|posted| {
                let body = posted.notification.body.clone().unwrap_or_default();
                format!("{} {body}", posted.notification.title)
            })
            .collect()
    })
}

#[test]
fn an_encoder_that_stays_behind_is_told_once_with_what_to_change() {
    let said = told(Some(RAV1E), Some(12), 3 * WINDOW);
    assert_eq!(
        said,
        [
            "This computer does not encode fast enough: 40% of the pictures are left out. \
             The sound is complete, and a recording plays as usual. For the next start, \
             choose a lower frame rate or turn off a canvas in Settings > Video, or close \
             other programs. Settings > Output says why a faster encoder is not used."
        ]
    );
}

#[test]
fn nothing_is_told_when_it_keeps_up_when_nothing_runs_or_of_a_graphics_card() {
    let none: [String; 0] = [];
    assert_eq!(told(Some(RAV1E), Some(0), 3 * WINDOW), none);
    assert_eq!(told(Some(RAV1E), None, 3 * WINDOW), none);
    assert_eq!(told(None, Some(12), 3 * WINDOW), none);
}

/// The app's own window reads the outputs, whatever page it shows.
#[test]
fn the_window_tells_it() {
    let outputs = Arc::new(Outputs::default());
    *outputs.lost_each.lock().unwrap() = Some(12);
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        output_meters: outputs,
        output_encoder: Arc::new(Encodes(Some(RAV1E))),
        ..UiServices::in_memory()
    });
    app.open_window(size(px(1440.0), px(900.0)), |window, cx| {
        Shell::new(ThemeSettings::default(), window, cx)
    });
    for _ in 0..2 * WINDOW {
        app.executor().advance_clock(PERIOD);
        app.run_until_parked();
    }
    let said = app.update(|cx| notifications::said(cx));
    let behind = "This computer does not encode fast enough: 40% of the pictures are left out.";
    assert_eq!(
        said.iter().filter(|title| *title == behind).count(),
        1,
        "{said:?}"
    );
}

#[test]
fn each_advice_has_its_words_in_both_languages() {
    for language in Language::ALL {
        let said: Vec<_> = [
            KeepUpAdvice::FasterPreset,
            KeepUpAdvice::SmallerPicture,
            KeepUpAdvice::LessWork,
        ]
        .into_iter()
        .map(|advice| {
            let notice = notice(Behind { percent: 7 }, advice, language);
            assert!(notice.title.contains('7'), "{}", notice.title);
            notice.body.expect("it says what to change").to_string()
        })
        .collect();
        assert!(said[0] != said[1] && said[1] != said[2] && said[0] != said[2]);
    }
}

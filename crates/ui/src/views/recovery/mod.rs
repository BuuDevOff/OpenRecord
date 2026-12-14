//! The recovery report (ADR-0025, `TASK.md` 8.6d).
//!
//! When the startup scan found earlier recordings that need attention, a
//! calm notice sits at the top of the window, above every tab. It opens
//! the report under it, which lists each recording with its state and
//! what can be done: repair it to a copy, then remove the original, only
//! after a question that names the file and says plainly when the copy is
//! partial. The report docks above the tab instead of floating, so it
//! never covers the program preview. Check again scans the folder anew,
//! while recording too: the files being recorded are left alone.
//!
//! Every port call runs on the background executor. The status is read
//! every [`POLL`] until the startup scan is over, then after each step;
//! nothing repaints in between. Escape drops the question, else closes the
//! report.

mod model;
mod report;

use std::sync::Arc;
use std::time::Duration;

use gpui::{div, prelude::*, Context, Render, Subscription, Task, Window};
use openrecord_application::ports::startup_recovery::{
    ConfirmedRemoval, RecordingKey, StartupRecovery,
};

use self::model::RecoveryUi;
use crate::services::UiServices;
use crate::theme::Appearance;
use crate::tokens::{px, spacing};

/// How often the status is read while the startup scan runs.
const POLL: Duration = Duration::from_millis(500);

/// A step the user started.
enum Step {
    Scan,
    Repair(RecordingKey),
    Remove(ConfirmedRemoval),
}

/// The notice and the report it opens.
pub struct RecoveryView {
    ui: RecoveryUi,
    /// Reads the status until the startup scan is over.
    _watch: Option<Task<()>>,
    /// Escape, before anything else sees it, while the report is open.
    _escape: Subscription,
}

impl std::fmt::Debug for RecoveryView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RecoveryView")
            .field("open", &self.ui.open)
            .field("hidden", &self.ui.hidden)
            .finish_non_exhaustive()
    }
}

/// The recovery port, when the services are set.
fn port(cx: &Context<'_, RecoveryView>) -> Option<Arc<dyn StartupRecovery>> {
    cx.try_global::<UiServices>()
        .map(|services| Arc::clone(&services.recovery))
}

impl RecoveryView {
    /// The notice, empty until the startup scan has something to say.
    pub fn new(cx: &mut Context<'_, Self>) -> Self {
        // The focus stays where the tab puts it (Production keeps it for
        // its shortcuts), so Escape is caught before any view sees it.
        let this = cx.weak_entity();
        let escape = cx.intercept_keystrokes(move |event, _window, cx| {
            let keystroke = &event.keystroke;
            if keystroke.key != "escape" || keystroke.modifiers.modified() {
                return;
            }
            let handled = this
                .update(cx, |view, cx| {
                    let handled = view.ui.escape();
                    if handled {
                        cx.notify();
                    }
                    handled
                })
                .unwrap_or(false);
            if handled {
                cx.stop_propagation();
            }
        });
        let watch = port(cx).map(|recovery| {
            cx.spawn(async move |this, cx| loop {
                let Ok(actions) = this.update(cx, |view, _| view.ui.actions) else {
                    return;
                };
                let read = Arc::clone(&recovery);
                let status = cx
                    .background_executor()
                    .spawn(async move { read.status() })
                    .await;
                let settled = model::settled(&status);
                let applied = this.update(cx, |view, cx| {
                    if view.ui.apply_refresh(actions, status) {
                        cx.notify();
                    }
                });
                if applied.is_err() || settled {
                    return;
                }
                cx.background_executor().timer(POLL).await;
            })
        });
        Self {
            ui: RecoveryUi::default(),
            _watch: watch,
            _escape: escape,
        }
    }

    fn toggle(&mut self, cx: &mut Context<'_, Self>) {
        self.ui.toggle();
        cx.notify();
    }

    fn hide(&mut self, cx: &mut Context<'_, Self>) {
        self.ui.hide();
        cx.notify();
    }

    fn repair(&mut self, key: RecordingKey, cx: &mut Context<'_, Self>) {
        let Some(recovery) = port(cx) else {
            return;
        };
        if self.ui.begin_repair(key) {
            Self::run(recovery, Step::Repair(key), cx);
        }
    }

    fn rescan(&mut self, cx: &mut Context<'_, Self>) {
        let Some(recovery) = port(cx) else {
            return;
        };
        if self.ui.begin_rescan() {
            Self::run(recovery, Step::Scan, cx);
        }
    }

    fn ask_removal(&mut self, key: RecordingKey, cx: &mut Context<'_, Self>) {
        if self.ui.ask_removal(key) {
            cx.notify();
        }
    }

    fn keep(&mut self, cx: &mut Context<'_, Self>) {
        if self.ui.keep() {
            cx.notify();
        }
    }

    fn confirm_removal(&mut self, cx: &mut Context<'_, Self>) {
        let Some(recovery) = port(cx) else {
            return;
        };
        if let Some(removal) = self.ui.confirm_removal() {
            Self::run(recovery, Step::Remove(removal), cx);
        }
    }

    /// Run `step` on the background executor, then show the status read
    /// after it.
    fn run(recovery: Arc<dyn StartupRecovery>, step: Step, cx: &mut Context<'_, Self>) {
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (result, status) = cx
                .background_executor()
                .spawn(async move {
                    let result = match &step {
                        Step::Scan => recovery.scan(),
                        Step::Repair(key) => recovery.repair(*key),
                        Step::Remove(removal) => recovery.remove_original(removal),
                    };
                    (result, recovery.status())
                })
                .await;
            this.update(cx, |view, cx| {
                view.ui.finish(result, status);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Render for RecoveryView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let _probe = crate::probe::enter(crate::probe::View::RecoveryView);
        let root = div().flex_none().flex().flex_col();
        let Some(notice) = self.ui.notice() else {
            return root;
        };
        let palette = cx.global::<Appearance>().settings.palette();
        let root = root
            .gap(px(spacing::S))
            .pb(px(spacing::S))
            .child(self.notice_strip(&notice, &palette, cx));
        if self.ui.open && notice.review {
            root.child(self.report(&palette, cx))
        } else {
            root
        }
    }
}

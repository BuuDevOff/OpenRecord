//! The recovery report (ADR-0025, `TASK.md` 8.6d).
//!
//! When the startup scan found earlier recordings that need attention, a
//! calm notice sits at the top of the window, above every tab. It opens
//! the report under it, which lists each recording with its state and
//! what can be done: repair it to a copy, then remove the original, only
//! after a question that names the file and says plainly when the copy is
//! partial. The report docks above the tab instead of floating, so it
//! never covers the program preview. Check again scans the folder anew,
//! while recording too: the files being recorded are left alone. A
//! recording nothing can be recovered from offers Dismiss, after a
//! question saying nothing is deleted; it is then no longer listed
//! (ADR-0126). A recording whose journal confirms less than all of its
//! complete fragments also offers to copy that confirmed part only.
//!
//! Every control is a Tab stop with the focus ring: Review, Check again
//! and Hide, each row's buttons (Keep as is after the repair of a whole
//! recording, then Copy the confirmed part), then the question's Keep and
//! Remove original or Dismiss. The question takes the focus to Keep; when
//! it goes, the focus goes back to its row's button.
//!
//! Every port call runs on the background executor. The status is read
//! every [`POLL`] until the startup scan is over, then after each step;
//! nothing repaints in between. Escape drops the question, else closes the
//! report.

mod model;
mod report;
#[cfg(test)]
mod startup_tests;
#[cfg(test)]
pub(super) mod tests;

use std::sync::Arc;
use std::time::Duration;

use gpui::{
    div, prelude::*, App, Context, FocusHandle, Global, KeyDownEvent, Render, Subscription, Task,
    Window,
};
use openrecord_application::ports::startup_recovery::{
    ConfirmedDismissal, ConfirmedRemoval, RecordingKey, RecoveryStatus, StartupRecovery,
};
use openrecord_application::services::startup_recovery::scans_at_start;

use self::model::RecoveryUi;
use crate::services::UiServices;
use crate::theme::Appearance;
use crate::tokens::{px, spacing};

/// How often the status is read while the startup scan runs.
const POLL: Duration = Duration::from_millis(500);

/// How many scans finished outside the report, such as Settings >
/// Recovery's Scan now. The report reads the status again at each.
#[derive(Debug, Clone, Copy, Default)]
struct OutsideScans(u64);

impl Global for OutsideScans {}

/// A scan started outside the report finished: the report reads what it
/// found.
pub(crate) fn scanned_elsewhere(cx: &mut App) {
    let count = cx.try_global::<OutsideScans>().map_or(0, |scans| scans.0);
    cx.set_global(OutsideScans(count.wrapping_add(1)));
}

/// A step the user started.
enum Step {
    Scan,
    Repair(RecordingKey),
    Remove(ConfirmedRemoval),
    Keep(RecordingKey),
    RepairConfirmed(RecordingKey),
    Dismiss(ConfirmedDismissal),
}

/// The Tab stops of the notice and the report.
struct Stops {
    review: FocusHandle,
    rescan: FocusHandle,
    hide: FocusHandle,
    /// One per row's button, by the row's place in the list.
    rows: Vec<FocusHandle>,
    /// One per row's second button, Keep as is, likewise.
    alternatives: Vec<FocusHandle>,
    /// One per row's third button, Copy the confirmed part, likewise.
    extras: Vec<FocusHandle>,
    /// The question's first answer, and its second (Remove original or
    /// Dismiss).
    keep: FocusHandle,
    remove: FocusHandle,
}

impl Stops {
    fn new(cx: &App) -> Self {
        let stop = || cx.focus_handle().tab_stop(true);
        Self {
            review: stop(),
            rescan: stop(),
            hide: stop(),
            rows: Vec::new(),
            alternatives: Vec::new(),
            extras: Vec::new(),
            keep: stop(),
            remove: stop(),
        }
    }
}

/// The notice and the report it opens.
pub struct RecoveryView {
    ui: RecoveryUi,
    stops: Stops,
    /// Reads the status until the startup scan is over.
    _watch: Option<Task<()>>,
    /// Escape, before anything else sees it, while the report is open.
    _escape: Subscription,
    /// Reads the status again after a scan made outside the report.
    _outside: Subscription,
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
        let escape = cx.intercept_keystrokes(move |event, window, cx| {
            let keystroke = &event.keystroke;
            if keystroke.key != "escape" || keystroke.modifiers.modified() {
                return;
            }
            let handled = this
                .update(cx, |view, cx| {
                    let asked = view.ui.asked();
                    let handled = view.ui.escape();
                    if handled {
                        if let Some(key) = asked {
                            view.focus_row(key, window, cx);
                        }
                        cx.notify();
                    }
                    handled
                })
                .unwrap_or(false);
            if handled {
                cx.stop_propagation();
            }
        });
        // With the look at startup turned off (ADR-0249) no scan is coming:
        // one the user asks for is told through `scanned_elsewhere`.
        let scans = cx
            .try_global::<UiServices>()
            .is_none_or(|services| scans_at_start(services.preferences.as_ref()));
        let watch = port(cx).map(|recovery| {
            cx.spawn(async move |this, cx| loop {
                let Ok(actions) = this.update(cx, |view, _| view.ui.actions) else {
                    return;
                };
                let read = Arc::clone(&recovery);
                let (status, choices) = cx
                    .background_executor()
                    .spawn(async move { (read.status(), read.choices()) })
                    .await;
                let settled =
                    model::settled(&status) || (!scans && status == RecoveryStatus::NotScanned);
                let applied = this.update(cx, |view, cx| {
                    let offered = view.ui.set_choices(choices);
                    if view.ui.apply_refresh(actions, status) || offered {
                        cx.notify();
                    }
                });
                if applied.is_err() || settled {
                    return;
                }
                cx.background_executor().timer(POLL).await;
            })
        });
        let outside = cx.observe_global::<OutsideScans>(|_, cx| Self::read_outside_scan(cx));
        Self {
            ui: RecoveryUi::default(),
            stops: Stops::new(cx),
            _watch: watch,
            _escape: escape,
            _outside: outside,
        }
    }

    /// Read the status a scan made outside the report left, on the
    /// background executor, and show it.
    fn read_outside_scan(cx: &mut Context<'_, Self>) {
        let Some(recovery) = port(cx) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let (status, choices) = cx
                .background_executor()
                .spawn(async move { (recovery.status(), recovery.choices()) })
                .await;
            this.update(cx, |view, cx| {
                if view.ui.show_outside_scan(status) {
                    view.ui.set_choices(choices);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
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

    fn repair_confirmed(&mut self, key: RecordingKey, cx: &mut Context<'_, Self>) {
        let Some(recovery) = port(cx) else {
            return;
        };
        if self.ui.begin_repair_confirmed(key) {
            Self::run(recovery, Step::RepairConfirmed(key), cx);
        }
    }

    fn keep_as_is(&mut self, key: RecordingKey, cx: &mut Context<'_, Self>) {
        let Some(recovery) = port(cx) else {
            return;
        };
        if self.ui.begin_keep(key) {
            Self::run(recovery, Step::Keep(key), cx);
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

    /// The Tab stop of the button of the row of `key`, while it is listed.
    fn row_stop(&self, key: RecordingKey) -> Option<FocusHandle> {
        let place = self
            .ui
            .list()?
            .recordings
            .iter()
            .position(|item| item.key == key)?;
        self.stops.rows.get(place).cloned()
    }

    /// Whether a control of the notice or the report holds the focus.
    pub(crate) fn holds_focus(&self, window: &Window) -> bool {
        let stops = &self.stops;
        [
            &stops.review,
            &stops.rescan,
            &stops.hide,
            &stops.keep,
            &stops.remove,
        ]
        .into_iter()
        .chain(&stops.rows)
        .chain(&stops.alternatives)
        .chain(&stops.extras)
        .any(|stop| stop.is_focused(window))
    }

    /// Whether the question's Keep holds the focus.
    #[cfg(test)]
    pub(super) fn keep_has_focus(&self, window: &Window) -> bool {
        self.stops.keep.is_focused(window)
    }

    /// Move the focus to the button of the row of `key`.
    fn focus_row(&self, key: RecordingKey, window: &mut Window, cx: &mut App) {
        if let Some(stop) = self.row_stop(key) {
            window.focus(&stop, cx);
        }
    }

    /// Give every row of the list its Tab stops.
    fn grow_row_stops(&mut self, cx: &App) {
        let count = self.ui.list().map_or(0, |list| list.recordings.len());
        for stops in [
            &mut self.stops.rows,
            &mut self.stops.alternatives,
            &mut self.stops.extras,
        ] {
            while stops.len() < count {
                stops.push(cx.focus_handle().tab_stop(true));
            }
        }
    }

    fn ask_removal(&mut self, key: RecordingKey, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.ui.ask_removal(key) {
            // Keep is the safe answer, so the keyboard lands there.
            window.focus(&self.stops.keep, cx);
            cx.notify();
        }
    }

    fn ask_dismissal(
        &mut self,
        key: RecordingKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.ui.ask_dismissal(key) {
            // Keeping it listed is the safe answer, so the keyboard lands
            // there.
            window.focus(&self.stops.keep, cx);
            cx.notify();
        }
    }

    fn confirm_dismissal(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(recovery) = port(cx) else {
            return;
        };
        if let Some(dismissal) = self.ui.confirm_dismissal() {
            self.focus_row(dismissal.key, window, cx);
            Self::run(recovery, Step::Dismiss(dismissal), cx);
        }
    }

    fn keep(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let asked = self.ui.asked();
        if self.ui.keep() {
            if let Some(key) = asked {
                self.focus_row(key, window, cx);
            }
            cx.notify();
        }
    }

    fn confirm_removal(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(recovery) = port(cx) else {
            return;
        };
        if let Some(removal) = self.ui.confirm_removal() {
            self.focus_row(removal.key, window, cx);
            Self::run(recovery, Step::Remove(removal), cx);
        }
    }

    /// Run `step` on the background executor, then show the status read
    /// after it.
    fn run(recovery: Arc<dyn StartupRecovery>, step: Step, cx: &mut Context<'_, Self>) {
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (result, status, choices) = cx
                .background_executor()
                .spawn(async move {
                    let result = match &step {
                        Step::Scan => recovery.scan(),
                        Step::Repair(key) => recovery.repair(*key),
                        Step::Remove(removal) => recovery.remove_original(removal),
                        Step::Keep(key) => recovery.keep_as_is(*key),
                        Step::RepairConfirmed(key) => recovery.repair_confirmed(*key),
                        Step::Dismiss(dismissal) => recovery.dismiss(dismissal),
                    };
                    (result, recovery.status(), recovery.choices())
                })
                .await;
            this.update(cx, |view, cx| {
                view.ui.set_choices(choices);
                view.ui.finish(result, status);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Render for RecoveryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let _probe = crate::probe::enter(crate::probe::View::RecoveryView);
        let root = div().flex_none().flex().flex_col();
        let language = crate::locale::language(cx);
        let Some(notice) = self.ui.notice(language) else {
            return root;
        };
        self.grow_row_stops(cx);
        let palette = cx.global::<Appearance>().settings.palette();
        let ring = report::Ring {
            keyboard: window.last_input_was_keyboard(),
            window,
            palette: &palette,
            language,
        };
        let root = root
            .gap(px(spacing::S))
            .pb(px(spacing::S))
            // Tab and Shift+Tab move through the window's tab stops from
            // here too: the notice sits above the tab, outside the views
            // that handle them.
            .on_key_down(|event: &KeyDownEvent, window, cx| {
                let modifiers = event.keystroke.modifiers;
                if event.keystroke.key != "tab"
                    || modifiers.control
                    || modifiers.alt
                    || modifiers.platform
                {
                    return;
                }
                cx.stop_propagation();
                if modifiers.shift {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
            })
            .child(self.notice_strip(&notice, &ring, cx));
        if self.ui.open && notice.review {
            root.child(self.report(&ring, cx))
        } else {
            root
        }
    }
}

//! The Go Live control's state in the view, and its start and stop
//! (ADR-0072).
//!
//! The status is read with each resource sample, beside the recorder's
//! (see [`super::sampling`]); the first read probes the hardware, on the
//! background executor like every call of the port. Start and stop block
//! (opening the encoder, connecting, draining the destinations) and run
//! there too; the control is disabled until they return.
//!
//! The control is worked out when the status or the action in flight
//! changes, for both "some channel on" and "every channel off", not on
//! every frame: the Production view renders with every preview frame.

use std::sync::Arc;

use gpui::Context;
use openrecord_application::ports::live::LiveStatus;

use super::controls::{GoLiveControl, LiveAction};
use super::ProductionView;
use crate::services::UiServices;

/// The Go Live control as the view knows it.
#[derive(Debug)]
pub(super) struct LiveState {
    /// Last status read; `None` until the first answer.
    status: Option<LiveStatus>,
    /// A start or stop in flight.
    pending: Option<LiveAction>,
    /// Bumped when a start or stop is issued and when it completes. A
    /// status read remembers this count, so a read made before or during a
    /// start or stop never replaces the status read after it.
    pub actions: u64,
    /// The control with some channel on.
    shown_on: GoLiveControl,
    /// The control with every channel off.
    shown_off: GoLiveControl,
}

impl Default for LiveState {
    fn default() -> Self {
        Self {
            status: None,
            pending: None,
            actions: 0,
            shown_on: GoLiveControl::from_status(None, None, 1),
            shown_off: GoLiveControl::from_status(None, None, 0),
        }
    }
}

impl LiveState {
    /// Begin `action`. Returns `false` when a start or stop is already in
    /// flight.
    pub fn begin(&mut self, action: LiveAction) -> bool {
        if self.pending.is_some() {
            return false;
        }
        self.actions += 1;
        self.pending = Some(action);
        self.reshow();
        true
    }

    /// The start or stop in flight returned; `status` was read after it,
    /// and holds the failure's sentence if it failed.
    pub fn finish(&mut self, status: LiveStatus) {
        self.actions += 1;
        self.pending = None;
        self.status = Some(status);
        self.reshow();
    }

    /// Apply `status`, read when the count was `actions`. Returns whether
    /// what is shown changed.
    pub fn apply_refresh(&mut self, actions: u64, status: LiveStatus) -> bool {
        if actions != self.actions || self.status.as_ref() == Some(&status) {
            return false;
        }
        self.status = Some(status);
        self.reshow();
        true
    }

    /// The control, with `channels_on` channels switched on.
    pub fn shown(&self, channels_on: usize) -> &GoLiveControl {
        if channels_on == 0 {
            &self.shown_off
        } else {
            &self.shown_on
        }
    }

    fn reshow(&mut self) {
        self.shown_on = GoLiveControl::from_status(self.status.as_ref(), self.pending, 1);
        self.shown_off = GoLiveControl::from_status(self.status.as_ref(), self.pending, 0);
    }
}

impl ProductionView {
    /// Go live or end the stream on the background executor.
    pub(super) fn run_live(&mut self, action: LiveAction, cx: &mut Context<'_, Self>) {
        if !self.live.begin(action) {
            return;
        }
        self.request_redraw(cx);
        let live = Arc::clone(&cx.global::<UiServices>().live);
        cx.spawn(async move |this, cx| {
            let status = cx
                .background_executor()
                .spawn(async move {
                    // A failed start or stop leaves its sentence in the
                    // status read just after.
                    let result = match action {
                        LiveAction::Start => live.start().map(|_| ()),
                        LiveAction::Stop => live.stop(),
                    };
                    if let Err(error) = result {
                        tracing::info!(%error, "go live: the start or stop did not complete");
                    }
                    live.status()
                })
                .await;
            this.update(cx, |view, cx| {
                view.live.finish(status);
                view.request_redraw(cx);
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ready() -> LiveStatus {
        LiveStatus::Ready { problem: None }
    }

    #[test]
    fn a_read_applies_a_new_status_once() {
        let mut live = LiveState::default();
        assert!(live.shown(2).is_blocked(), "checking first");
        assert!(live.apply_refresh(0, ready()));
        assert!(!live.apply_refresh(0, ready()));
        assert_eq!(live.shown(2).action, Some(LiveAction::Start));
        assert_eq!(live.shown(0).action, None);
    }

    #[test]
    fn one_start_or_stop_at_a_time_and_older_reads_are_ignored() {
        let mut live = LiveState::default();
        assert!(live.apply_refresh(0, ready()));
        let before = live.actions;
        assert!(live.begin(LiveAction::Start));
        assert!(!live.begin(LiveAction::Stop));
        assert_eq!(live.shown(2).label, "Starting…");
        // A read started before the press does not undo it.
        assert!(!live.apply_refresh(before, ready()));
        live.finish(LiveStatus::Live { destinations: 2 });
        assert_eq!(live.shown(2).label, "End Live");
        assert_eq!(live.shown(0).action, Some(LiveAction::Stop));
        assert!(live.begin(LiveAction::Stop));
        live.finish(ready());
        assert_eq!(live.shown(2).label, "Go Live");
    }
}

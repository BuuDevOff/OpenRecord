//! The part of the Saved clips section about Open Record without its window
//! (`TASK.md` 18.5, ADR-0391): keep clipping once the window is closed, and
//! start with the system. Both are off by default. The second is kept by the
//! system, which is asked each time the page comes back.

use std::sync::Arc;

use gpui::{div, prelude::*, Context, Div};
use openrecord_application::ports::preferences::ClipPreferences;
use openrecord_application::ports::system_start::{SystemStart, SystemStarts};

use crate::locale::{self, text, Key};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{px, spacing};
use crate::views::settings::page::{error_note, note};
use crate::views::settings::SettingsView;

/// The focus names of the switches, in Tab order.
pub(in crate::views::settings) const IN_BACKGROUND: &str = "recording-clips-in-background";
/// Starts Open Record with the system.
pub(in crate::views::settings) const WITH_SYSTEM: &str = "recording-clips-with-system";

/// What the system answered.
#[derive(Debug, Default)]
pub(in crate::views::settings) struct StartPart {
    /// The last answer; `None` until the first.
    state: Option<SystemStart>,
    stale: bool,
    /// A question to the system runs.
    asking: bool,
    /// The last one failed.
    failed: bool,
}

impl StartPart {
    /// The page is left: the system's settings may change meanwhile.
    pub(in crate::views::settings) fn leave(&mut self) {
        self.stale = true;
    }

    /// Whether the system did not answer the last question.
    #[cfg(test)]
    pub(in crate::views::settings) fn failed(&self) -> bool {
        self.failed
    }
}

fn starts(cx: &gpui::App) -> Option<Arc<dyn SystemStarts>> {
    let services = cx.try_global::<UiServices>()?;
    services.startup.background.as_ref()?.starts.clone()
}

impl SettingsView {
    /// Ask the system, after turning the start `on` or off if asked.
    fn ask_system_start(&mut self, set: Option<bool>, cx: &mut Context<'_, Self>) {
        let Some(starts) = starts(cx).filter(|_| !self.recording.start.asking) else {
            return;
        };
        self.recording.start.asking = true;
        self.recording.start.stale = false;
        cx.spawn(async move |this, cx| {
            let answer = cx
                .background_executor()
                .spawn(async move {
                    let changed = set.map_or(Ok(()), |on| starts.set(on));
                    (changed, starts.state())
                })
                .await;
            this.update(cx, |view, cx| {
                let part = &mut view.recording.start;
                part.asking = false;
                part.failed = answer.0.is_err() || answer.1.is_err();
                part.state = Some(
                    answer
                        .1
                        .or(part.state.ok_or(()))
                        .unwrap_or(SystemStart::Off),
                );
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The part; `None` where the system has no notification area.
    pub(super) fn clip_background(
        &mut self,
        clips: &ClipPreferences,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Option<Div> {
        let services = cx.try_global::<UiServices>()?;
        services.media.clips.as_ref()?;
        services.startup.background.as_ref()?;
        let language = locale::language(cx);
        let say = |key| text(key, language);
        let stays = clips.in_background;
        let background = self.selection_switch(
            IN_BACKGROUND,
            0,
            say(Key::ClipInBackground).into(),
            stays,
            palette,
            cx,
            move |view, cx| view.save_clips(move |clips| clips.in_background = !stays, cx),
        );
        let column = div()
            .flex()
            .flex_col()
            .gap(px(spacing::S))
            .child(background)
            .child(note(say(Key::ClipInBackgroundHelp), palette));
        if starts(cx).is_none() {
            return Some(column);
        }
        if self.recording.start.state.is_none() || self.recording.start.stale {
            self.ask_system_start(None, cx);
        }
        let state = self.recording.start.state;
        let on = state == Some(SystemStart::On);
        let with_system = self.selection_switch(
            WITH_SYSTEM,
            0,
            say(Key::ClipWithSystem).into(),
            on,
            palette,
            cx,
            move |view, cx| view.ask_system_start(Some(!on), cx),
        );
        let help = if state == Some(SystemStart::Refused) {
            Key::ClipWithSystemRefused
        } else {
            Key::ClipWithSystemHelp
        };
        Some(
            column
                .child(with_system)
                .child(note(say(help), palette))
                .when(self.recording.start.failed, |column| {
                    column.child(error_note(
                        "recording-clips-with-system-problem",
                        say(Key::ClipWithSystemFailed),
                        palette,
                    ))
                }),
        )
    }
}

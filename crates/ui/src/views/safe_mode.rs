//! The safe mode notice (ADR-0219, ADR-0265): while a start is a safe
//! one, a strip above every tab says so, what is left closed and how to
//! leave safe mode. Nothing is drawn on a normal start.

use gpui::{div, prelude::*, App, Div, FontWeight, Role, SharedString};
use openrecord_application::services::safe_mode::{SafeModeReason, StartupMode};

use crate::components::{rim, status_dot, StatusTone};
use crate::locale::{self, fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{px, radius, spacing};

/// What the notice says of `mode` in `language`: why this start is a safe
/// one, what it leaves closed and how to leave it; `None` on a normal
/// start.
pub(crate) fn said(mode: StartupMode, language: Language) -> Option<String> {
    let why = match mode.safe_mode()? {
        SafeModeReason::Asked => text(Key::SafeModeAsked, language).to_owned(),
        SafeModeReason::FailedStarts { unfinished_starts } => fill(
            Key::SafeModeFailedStarts,
            language,
            &[("count", &unfinished_starts.to_string())],
        ),
    };
    let leave = match mode.safe_mode()? {
        SafeModeReason::Asked => Key::SafeModeLeaveAsked,
        SafeModeReason::FailedStarts { .. } => Key::SafeModeLeaveAgain,
    };
    Some(format!(
        "{why} {} {}",
        text(Key::SafeModeClosed, language),
        text(leave, language)
    ))
}

/// The mode of the services the composition root set; normal without.
fn mode(cx: &App) -> StartupMode {
    cx.try_global::<UiServices>()
        .map_or(StartupMode::NORMAL, |services| services.startup.mode)
}

/// `docked`, what sits above the tab, under the notice on a safe start.
pub(crate) fn above(docked: impl IntoElement, palette: &Palette, cx: &App) -> Div {
    div()
        .flex_none()
        .flex()
        .flex_col()
        .children(notice(palette, cx))
        .child(docked)
}

/// The notice strip, `None` on a normal start.
fn notice(palette: &Palette, cx: &App) -> Option<Div> {
    let language = locale::language(cx);
    let body: SharedString = said(mode(cx), language)?.into();
    let title = text(Key::SafeModeTitle, language);
    Some(
        div().flex_none().pb(px(spacing::S)).child(
            div()
                .id("safe-mode-notice")
                .role(Role::Status)
                .aria_label(SharedString::from(format!("{title}. {body}")))
                .flex()
                .items_center()
                .gap(px(spacing::S))
                .py(px(spacing::XS))
                .px(px(spacing::M))
                .rounded(px(radius::MD))
                .bg(palette.panel)
                .border_1()
                .border_color(StatusTone::Warning.color(palette))
                .shadow(vec![rim(palette.specular)])
                .child(status_dot(StatusTone::Warning, palette))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                        .child(div().child(body)),
                ),
        ),
    )
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use openrecord_application::ports::start_history::StartRecord;

    use super::*;
    use crate::theme::ThemeSettings;

    #[test]
    fn the_strip_is_drawn_on_a_safe_start_only() {
        let app = TestAppContext::single();
        app.update(|cx| {
            let palette = ThemeSettings::default().palette();
            // Without services, and with the in-memory ones: normal.
            assert!(notice(&palette, cx).is_none());
            cx.set_global(UiServices::in_memory());
            assert!(notice(&palette, cx).is_none());
            let mut services = UiServices::in_memory();
            services.startup.mode = StartupMode::decide(true, StartRecord::default());
            cx.set_global(services);
            assert!(notice(&palette, cx).is_some());
        });
    }

    #[test]
    fn a_normal_start_says_nothing() {
        for language in Language::ALL {
            assert_eq!(said(StartupMode::NORMAL, language), None);
        }
    }

    #[test]
    fn a_safe_start_says_why_what_stays_closed_and_how_to_leave_it() {
        let asked = StartupMode::decide(true, StartRecord::default());
        let english = said(asked, Language::English).unwrap();
        assert!(english.contains("--safe-mode"), "{english}");
        assert!(english.contains(text(Key::SafeModeClosed, Language::English)));
        assert!(english.ends_with(text(Key::SafeModeLeaveAsked, Language::English)));

        let crashed = StartupMode::decide(
            false,
            StartRecord {
                unfinished_starts: 3,
            },
        );
        for language in Language::ALL {
            let said = said(crashed, language).unwrap();
            assert!(said.contains('3'), "{said}");
            assert!(!said.contains("{count}"), "{said}");
            assert!(said.ends_with(text(Key::SafeModeLeaveAgain, language)));
        }
    }
}

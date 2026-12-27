//! What the Privacy page adds to the performance statistics' switch while
//! it is on (ADR-0369): how much is measured, and the last summary to the
//! letter, sent or still waiting.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{div, prelude::*, App, Context, Div, Global, SharedString};
use openrecord_application::ports::performance_reports::{StatisticsChoices, StatisticsLevel};

use super::SettingsView;
use crate::components::{button, segmented, ButtonKind, OnChange};
use crate::locale::{self, fill, text, Key};
use crate::native::clipboard::copy_text;
use crate::native::notifications::{self, Notification, NotificationTone};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};

/// What describes every field of a summary.
const FIELDS_PAGE: &str = "https://github.com/BuuDevOff/OpenRecord/blob/main/docs/telemetry.md";
/// The height of the summary shown; it scrolls past it.
const SUMMARY_HEIGHT: f32 = 260.0;
const LEVEL: &str = "statistics-level";

/// The level the user chose in this run.
#[derive(Debug, Clone, Copy)]
struct Chosen(StatisticsLevel);

impl Global for Chosen {}

/// The last summary, as the page shows it.
#[derive(Debug, Clone, Default)]
pub(super) enum Summary {
    /// Not asked for.
    #[default]
    Hidden,
    /// None was written yet.
    Missing,
    /// What was written, and the same over several lines.
    Shown {
        /// To the letter.
        written: String,
        /// To read.
        lines: SharedString,
    },
}

/// The level to show: the last one chosen, or the one of the start.
fn level(cx: &App) -> StatisticsLevel {
    cx.try_global::<Chosen>().map_or_else(
        || {
            cx.try_global::<UiServices>()
                .map_or_else(StatisticsLevel::default, |services| {
                    services.startup.statistics_level
                })
        },
        |chosen| chosen.0,
    )
}

fn choices(cx: &App) -> Option<Arc<dyn StatisticsChoices>> {
    let services = cx.try_global::<UiServices>()?;
    Some(Arc::clone(&services.startup.statistics_choices))
}

/// `json` with a line for each field of the outer objects. Only spaces
/// between its parts are added.
fn over_lines(json: &str) -> String {
    let mut lines = String::with_capacity(json.len() * 5 / 4);
    let (mut depth, mut lists, mut quoted, mut escaped) = (0_usize, 0_usize, false, false);
    for letter in json.chars() {
        if quoted {
            lines.push(letter);
            quoted = escaped || letter != '"';
            escaped = letter == '\\' && !escaped;
            continue;
        }
        let new_line = |lines: &mut String, depth: usize| {
            lines.push('\n');
            lines.extend(std::iter::repeat_n("  ", depth));
        };
        match letter {
            '"' => quoted = true,
            '[' => lists += 1,
            ']' => lists = lists.saturating_sub(1),
            '{' => depth += 1,
            '}' => {
                depth = depth.saturating_sub(1);
                if depth < 2 && lists == 0 {
                    new_line(&mut lines, depth);
                }
            }
            _ => {}
        }
        lines.push(letter);
        match letter {
            '{' | ',' if depth <= 2 && lists == 0 => new_line(&mut lines, depth),
            ',' | ':' => lines.push(' '),
            _ => {}
        }
    }
    lines
}

impl SettingsView {
    /// Measure at `next` from the next recording or stream on. When it is
    /// not saved, the control goes back.
    fn choose_statistics_level(&mut self, next: StatisticsLevel, cx: &mut Context<'_, Self>) {
        let Some(choices) = choices(cx) else {
            return;
        };
        cx.set_global(Chosen(next));
        cx.notify();
        let save = self.level_saves.begin();
        cx.spawn(async move |this, cx| {
            let ordered = save.clone();
            let saved = cx
                .background_executor()
                .spawn(async move {
                    ordered.run(|| {
                        choices
                            .save_level(next)
                            .map_err(|error| (error, choices.level()))
                    })
                })
                .await;
            let _ = this.update(cx, |_, cx| {
                if let (true, Some(Err((error, kept)))) = (save.is_newest(), saved) {
                    cx.set_global(Chosen(kept));
                    let reason = error.to_string();
                    let said = fill(
                        Key::PrivacyStatisticsNotSaved,
                        locale::language(cx),
                        &[("reason", &reason)],
                    );
                    notifications::post(
                        Notification::new(NotificationTone::Failure, said).with_details(reason),
                        cx,
                    );
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Show the last summary, or hide it.
    fn turn_summary(&mut self, cx: &mut Context<'_, Self>) {
        if !matches!(self.summary, Summary::Hidden) {
            self.summary = Summary::Hidden;
            return cx.notify();
        }
        let Some(choices) = choices(cx) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move {
                    choices.last_summary().map(|written| {
                        let lines = over_lines(&written).into();
                        (written, lines)
                    })
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.summary = read.map_or(Summary::Missing, |(written, lines)| Summary::Shown {
                    written,
                    lines,
                });
                cx.notify();
            });
        })
        .detach();
    }

    /// The level, the last summary and the page that describes it.
    pub(super) fn statistics_choices(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let say = |key| text(key, language);
        let level = level(cx);
        let labels = StatisticsLevel::ALL.map(|level| {
            SharedString::from(say(match level {
                StatisticsLevel::Standard => Key::PrivacyLevelStandard,
                StatisticsLevel::Advanced => Key::PrivacyLevelAdvanced,
                StatisticsLevel::Diagnostic => Key::PrivacyLevelDiagnostic,
            }))
        });
        let this = cx.entity().downgrade();
        let on_select: OnChange<usize> = Rc::new(move |index, _window, cx| {
            // The view only goes away with its window; nothing to do then.
            let _ = this.update(cx, |view, cx| {
                view.choose_statistics_level(StatisticsLevel::ALL[index], cx);
            });
        });
        let focus = self.focus.get(LEVEL, 0, cx);
        let ringed = self.visible_focus.as_ref() == Some(&focus);
        let selected = StatisticsLevel::ALL
            .iter()
            .position(|known| *known == level)
            .unwrap_or(0);
        let shown = !matches!(self.summary, Summary::Hidden);
        let mut buttons = div().flex().flex_wrap().gap(px(spacing::S));
        for (id, label, action) in [
            (
                "statistics-summary",
                if shown {
                    Key::PrivacySummaryHide
                } else {
                    Key::PrivacySummaryShow
                },
                Self::turn_summary as fn(&mut Self, &mut Context<'_, Self>),
            ),
            ("statistics-fields", Key::PrivacySummaryFields, |_, cx| {
                cx.open_url(FIELDS_PAGE);
            }),
        ] {
            buttons = buttons.child(self.quiet_button(id, label, action, palette, cx));
        }
        let mut panel = div()
            .flex()
            .flex_col()
            .gap(px(spacing::S))
            .child(
                segmented(
                    LEVEL, &labels, selected, &focus, ringed, palette, &on_select,
                )
                .aria_label(say(Key::PrivacyLevel))
                .flex_wrap()
                .max_w_full(),
            )
            .child(
                div()
                    .text_size(px(font_size::CAPTION))
                    .text_color(palette.text_faint)
                    .child(say(match level {
                        StatisticsLevel::Standard => Key::PrivacyLevelStandardHelp,
                        StatisticsLevel::Advanced => Key::PrivacyLevelAdvancedHelp,
                        StatisticsLevel::Diagnostic => Key::PrivacyLevelDiagnosticHelp,
                    })),
            )
            .child(buttons);
        match self.summary.clone() {
            Summary::Hidden => {}
            Summary::Missing => {
                panel = panel.child(
                    div()
                        .text_size(px(font_size::CAPTION))
                        .child(say(Key::PrivacySummaryNone)),
                );
            }
            Summary::Shown { lines, .. } => {
                panel = panel
                    .child(
                        div()
                            .id("statistics-summary-text")
                            .max_h(px(SUMMARY_HEIGHT))
                            .overflow_y_scroll()
                            .p(px(spacing::M))
                            .rounded(px(radius::MD))
                            .border_1()
                            .border_color(palette.border)
                            .text_size(px(font_size::CAPTION))
                            .child(lines),
                    )
                    .child(div().flex().child(self.quiet_button(
                        "statistics-summary-copy",
                        Key::PrivacySummaryCopy,
                        |view, cx| {
                            if let Summary::Shown { written, .. } = &view.summary {
                                copy_text(written.clone(), cx);
                            }
                        },
                        palette,
                        cx,
                    )));
            }
        }
        panel
    }

    fn quiet_button(
        &mut self,
        id: &'static str,
        label: Key,
        action: fn(&mut Self, &mut Context<'_, Self>),
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Stateful<Div> {
        let focus = self.focus.get(id, 0, cx);
        let label = text(label, locale::language(cx));
        self.focusable(
            button(id, label, ButtonKind::Secondary, false, palette),
            &focus,
            radius::MD,
            palette,
        )
        .on_click(cx.listener(move |view, _, _, cx| action(view, cx)))
    }
}

/// Tell, once on this computer, that nothing is sent and where to choose.
pub(crate) fn say_at_first_start(cx: &mut App) {
    let first = cx
        .try_global::<UiServices>()
        .is_some_and(|services| services.startup.first_start);
    if first {
        let language = locale::language(cx);
        notifications::post(
            Notification::new(
                NotificationTone::Info,
                text(Key::PrivacyFirstStart, language),
            )
            .with_body(text(Key::PrivacyFirstStartHelp, language)),
            cx,
        );
    }
}

#[cfg(test)]
mod tests {
    use gpui::{size, TestAppContext, WeakEntity};
    use openrecord_application::errors::ApplicationError;

    use super::*;
    use crate::theme::{Appearance, ThemeSettings};

    const WRITTEN: &str = r#"{"a":1,"b":{"c":"x,{\"y","d":{"e":[1,2],"f":null}},"g":[{"h":2}]}"#;

    #[test]
    fn a_summary_is_shown_over_lines_with_nothing_changed() {
        let lines = over_lines(WRITTEN);
        let expected = "{\n  \"a\": 1,\n  \"b\": {\n    \"c\": \"x,{\\\"y\",\n    \"d\": {\"e\": [1, 2], \"f\": null}\n  },\n  \"g\": [{\"h\": 2}]\n}";
        assert_eq!(lines, expected);
    }

    /// Choices that keep nothing.
    struct Refusing;

    impl StatisticsChoices for Refusing {
        fn level(&self) -> StatisticsLevel {
            StatisticsLevel::Standard
        }

        fn save_level(&self, _: StatisticsLevel) -> Result<(), ApplicationError> {
            Err(ApplicationError::Adapter("the disk is full".into()))
        }

        fn last_summary(&self) -> Option<String> {
            Some(WRITTEN.into())
        }
    }

    #[test]
    fn the_summary_is_read_when_asked_and_a_level_not_kept_goes_back() {
        let mut app = TestAppContext::single();
        let mut services = UiServices::in_memory();
        services.startup.statistics_choices = Arc::new(Refusing);
        app.set_global(services);
        app.set_global(Appearance {
            settings: ThemeSettings::default(),
        });
        let window = app.open_window(size(px(900.0), px(600.0)), |_, cx| {
            SettingsView::new(WeakEntity::new_invalid(), cx)
        });
        let view = window.root(&mut app).expect("the root is the view");
        view.update(&mut app, |view, cx| {
            view.choose_statistics_level(StatisticsLevel::Advanced, cx);
            assert_eq!(level(cx), StatisticsLevel::Advanced, "shown at once");
            view.turn_summary(cx);
        });
        app.run_until_parked();
        view.update(&mut app, |view, cx| {
            assert_eq!(level(cx), StatisticsLevel::Standard);
            assert!(matches!(&view.summary, Summary::Shown { written, .. } if written == WRITTEN));
            view.turn_summary(cx);
            assert!(matches!(view.summary, Summary::Hidden));
        });
    }
}

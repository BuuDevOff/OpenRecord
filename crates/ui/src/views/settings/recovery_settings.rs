//! The Recovery page (TASK.md 11.7, ADR-0249): what the last look for
//! unfinished recordings found (ADR-0025), Scan now, which looks again
//! and says what it found, the switch that turns the look at startup on
//! or off, saved with the preferences, and how recordings are kept safe.
//!
//! Scan now runs the recovery port's scan on the background executor,
//! the one the report's Check again runs, so the files being recorded
//! are left alone. When it found something, the report at the top of the
//! window reads the status again ([`crate::views::recovery::scanned_elsewhere`]).
//! The switch is read by the composition root as Open Record starts
//! ([`scans_at_start`](openrecord_application::services::startup_recovery::scans_at_start)),
//! so a change applies at the next start. The folder for repaired copies
//! and the size of the emergency reserve are set below (`upkeep/`,
//! ADR-0344); recordings, copies and dismissals never expire, and the
//! page says so.

use std::sync::Arc;

use gpui::{div, prelude::*, AnyElement, Context, Div, FontWeight, Role, SharedString, Toggled};
use openrecord_application::ports::preferences::{default_reserve_mib, RecoveryPreferences};
use openrecord_application::ports::startup_recovery::{
    RecoveryActionError, RecoveryStatus, StartupRecovery,
};

use super::page::{column, error_note, page_header};
use super::status_pages::facts_panel;
use super::{SettingsCategory, SettingsView};
use crate::components::{button, glass_panel, section_header, toggle, ButtonKind};
use crate::locale::{self, fill, text, Key, Language, Reason};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};
use crate::views::save_order::SaveOrder;

/// Corner radius of the switch, for its focus ring.
const SWITCH_RADIUS: f32 = 11.0;

/// Where Scan now stands.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) enum ScanNow {
    /// Not pressed since the page was opened.
    #[default]
    Idle,
    /// Looking now.
    Running,
    /// Looked: the status says what it found.
    Done,
    /// Refused, in the port's words.
    Refused(String),
}

/// What the page holds between frames.
#[derive(Debug, Default)]
pub(super) struct RecoveryPage {
    /// The switch as the user set it, until the store has saved it.
    pending: Option<bool>,
    /// Saves the switch in the order it was pressed.
    saves: SaveOrder,
    /// Why the switch could not be saved, in the store's words.
    pub(super) error: Option<String>,
    /// Where Scan now stands.
    pub(super) scan: ScanNow,
    /// Whether the page was left and not drawn since.
    away: bool,
}

impl RecoveryPage {
    /// The page is being left: a look that ended is no longer "just now"
    /// when the user comes back. One still running goes on.
    pub(super) fn leave(&mut self) {
        self.away = true;
        if self.scan != ScanNow::Running {
            self.scan = ScanNow::Idle;
        }
    }

    /// The look Scan now started ended with `result`. When the page is
    /// away, it says what was found once the user is back, but not that it
    /// was just now; a refusal is said whenever that is.
    pub(super) fn ended(&mut self, result: Result<(), RecoveryActionError>) {
        self.scan = match result {
            Ok(()) if self.away => ScanNow::Idle,
            Ok(()) => ScanNow::Done,
            Err(RecoveryActionError::Unavailable(reason)) => ScanNow::Refused(reason),
            Err(error) => ScanNow::Refused(error.to_string()),
        };
    }

    /// Why the switch could not be saved, in a sentence of `language`.
    pub(super) fn error_text(&self, language: Language) -> Option<String> {
        self.error.as_ref().map(|reason| {
            fill(
                Key::RecoverySettingsNotSaved,
                language,
                &[("reason", reason)],
            )
        })
    }
}

/// What the last look for unfinished recordings found, in a sentence of
/// `language`. A reason is the port's own words.
pub(super) fn found_line(status: &RecoveryStatus, language: Language) -> String {
    match status {
        RecoveryStatus::Unavailable { reason } => Reason::from(reason.clone()).said_in(language),
        RecoveryStatus::NotScanned => text(Key::StatusNotScanned, language).to_owned(),
        RecoveryStatus::Scanning => text(Key::StatusScanning, language).to_owned(),
        RecoveryStatus::ScanFailed { reason } => {
            fill(Key::StatusScanFailed, language, &[("reason", reason)])
        }
        RecoveryStatus::Scanned(list) => match list.recordings.len() {
            0 => text(Key::StatusNoneFound, language).to_owned(),
            1 => text(Key::StatusOneFound, language).to_owned(),
            count => fill(
                Key::StatusManyFound,
                language,
                &[("count", &count.to_string())],
            ),
        },
    }
}

/// What the line beside Scan now says: what the last look found, with
/// that it looked just now once Scan now did, or why it could not look.
pub(super) fn scan_line(scan: &ScanNow, status: &RecoveryStatus, language: Language) -> String {
    match scan {
        ScanNow::Idle => found_line(status, language),
        ScanNow::Running => text(Key::StatusScanning, language).to_owned(),
        ScanNow::Done => format!(
            "{} {}",
            text(Key::RecoverySettingsLookedNow, language),
            found_line(status, language)
        ),
        ScanNow::Refused(reason) => fill(
            Key::RecoverySettingsScanRefused,
            language,
            &[("reason", reason)],
        ),
    }
}

/// Whether Scan now can be pressed: not while a look runs, nor where
/// nothing can be checked.
pub(super) fn can_scan(scan: &ScanNow, status: &RecoveryStatus) -> bool {
    *scan != ScanNow::Running
        && !matches!(
            status,
            RecoveryStatus::Scanning | RecoveryStatus::Unavailable { .. }
        )
}

/// How recordings are kept safe, one sentence each: with copies in the
/// folder `chosen` or next to their recording, and `reserve_mib` held
/// while recording.
pub(super) fn safety_facts(chosen: bool, reserve_mib: u32, language: Language) -> Vec<String> {
    let mut facts: Vec<String> = [
        Key::StatusRepairCopy,
        if chosen {
            Key::CopiesPlaceChosen
        } else {
            Key::RecoverySettingsCopyPlace
        },
        Key::RecoverySettingsNothingRemoved,
        Key::RecoverySettingsDismissed,
    ]
    .into_iter()
    .map(|key| text(key, language).to_owned())
    .collect();
    facts.push(fill(
        Key::StatusReserve,
        language,
        &[("mib", &reserve_mib.to_string())],
    ));
    facts
}

impl SettingsView {
    /// The Recovery page.
    pub(super) fn render_recovery(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        self.recovery.away = false;
        let language = locale::language(cx);
        let category = SettingsCategory::Recovery;
        let Some(services) = cx.try_global::<UiServices>().cloned() else {
            return column()
                .child(page_header(
                    category.label_in(language),
                    category.summary_in(language),
                    palette,
                ))
                .into_any_element();
        };
        let status = services.recovery.status();
        let mut scan = glass_panel(palette)
            .child(section_header(
                text(Key::RecoverySettingsScanSection, language),
                None,
                palette,
            ))
            .child(self.scan_row(&services, &status, palette, cx));
        // Where nothing can be checked, the line under the title says why
        // and the startup scan has nothing to look at.
        if !matches!(status, RecoveryStatus::Unavailable { .. }) {
            scan = scan.child(self.recovery_switch(&services, palette, cx));
        }
        if let Some(error) = self.recovery.error_text(language) {
            scan = scan.child(error_note("recovery-error", error, palette));
        }
        let kept = &services.preferences;
        let chosen = kept.repaired_copies_folder().ok().flatten().is_some();
        let reserve = kept.emergency_reserve_mib().ok().flatten();
        let reserve = reserve.unwrap_or_else(default_reserve_mib);
        let facts: Vec<SharedString> = safety_facts(chosen, reserve, language)
            .into_iter()
            .map(SharedString::from)
            .collect();
        column()
            .child(page_header(
                category.label_in(language),
                category.summary_in(language),
                palette,
            ))
            .child(scan)
            .children(self.copies_section(palette, cx))
            .child(self.reserve_section(palette, cx))
            .child(facts_panel(
                text(Key::RecoverySettingsKeptSafe, language),
                &facts,
                palette,
            ))
            .into_any_element()
    }

    /// Scan now and what the last look found.
    fn scan_row(
        &mut self,
        services: &UiServices,
        status: &RecoveryStatus,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let enabled = can_scan(&self.recovery.scan, status);
        // What the line under the title says already is not said again.
        let line = Some(scan_line(&self.recovery.scan, status, language))
            .filter(|line| {
                super::service_notice::current(SettingsCategory::Recovery, cx).as_ref()
                    != Some(line)
            })
            .unwrap_or_default();
        let focus = self.focus.get("recovery-scan", 0, cx);
        let port = Arc::clone(&services.recovery);
        let scan_now = self
            .focusable(
                button(
                    "recovery-scan-now",
                    text(Key::RecoverySettingsScanNow, language),
                    ButtonKind::Secondary,
                    !enabled,
                    palette,
                )
                .role(Role::Button)
                .aria_label(text(Key::RecoverySettingsScanNowName, language)),
                &focus,
                radius::MD,
                palette,
            )
            .when(enabled, |scan_now| {
                scan_now.on_click(cx.listener(move |view, _, _, cx| {
                    view.scan_recordings(Arc::clone(&port), cx);
                }))
            });
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(spacing::M))
            .py(px(spacing::XS))
            .child(scan_now)
            .child(
                div()
                    .id("recovery-scan-status")
                    .role(Role::Status)
                    .flex_1()
                    .min_w(px(200.0))
                    .text_size(px(font_size::BODY))
                    .text_color(palette.text_muted)
                    .child(line),
            )
    }

    /// Look for unfinished recordings now, on the background executor,
    /// then say what was found and let the report read it.
    pub(super) fn scan_recordings(
        &mut self,
        port: Arc<dyn StartupRecovery>,
        cx: &mut Context<'_, Self>,
    ) {
        if self.recovery.scan == ScanNow::Running {
            return;
        }
        self.recovery.scan = ScanNow::Running;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { port.scan() })
                .await;
            let _ = this.update(cx, |view, cx| {
                if result.is_ok() {
                    crate::views::recovery::scanned_elsewhere(cx);
                }
                view.recovery.ended(result);
                cx.notify();
            });
        })
        .detach();
    }

    /// Show the switch at `on` at once, and save it on the background
    /// executor.
    pub(super) fn set_scan_at_start(&mut self, on: bool, cx: &mut Context<'_, Self>) {
        let Some(services) = cx.try_global::<UiServices>() else {
            return;
        };
        let store = Arc::clone(&services.preferences);
        let save = self.recovery.saves.begin();
        self.recovery.pending = Some(on);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let ordered = save.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    ordered.run(|| {
                        store.save_recovery_preferences(RecoveryPreferences { scan_at_start: on })
                    })
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                if save.is_newest() {
                    view.recovery.pending = None;
                    view.recovery.error =
                        result.and_then(Result::err).map(|error| error.to_string());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The switch that turns the look at startup on or off.
    fn recovery_switch(
        &mut self,
        services: &UiServices,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let saved = services
            .preferences
            .recovery_preferences()
            .ok()
            .flatten()
            .unwrap_or_default();
        let on = self.recovery.pending.unwrap_or(saved.scan_at_start);
        let focus = self.focus.get("recovery-switch", 0, cx);
        let switch = self
            .focusable(
                toggle("recovery-at-startup", on, palette)
                    .role(Role::Switch)
                    .aria_label(text(Key::RecoverySettingsAtStartup, language))
                    .aria_toggled(if on { Toggled::True } else { Toggled::False }),
                &focus,
                SWITCH_RADIUS,
                palette,
            )
            .on_click(cx.listener(move |view, _, _, cx| view.set_scan_at_start(!on, cx)));
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(spacing::L))
            .py(px(spacing::XS))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .child(text(Key::RecoverySettingsAtStartup, language)),
                    )
                    .child(
                        div()
                            .text_size(px(font_size::CAPTION))
                            .text_color(palette.text_faint)
                            .child(text(Key::RecoverySettingsAtStartupHelp, language)),
                    ),
            )
            .child(switch)
    }
}

//! The Adaptive resources section of Settings > Advanced (ADR-0220,
//! ADR-0266): the switch that turns the opt-in adaptive resource policy
//! on (off by default), the leave to lower a recording that shares the
//! stream's encoder (off by default), and the lowest share of the
//! stream's bitrate the policy may reach.
//!
//! A change shows at once and is put in force and saved by the
//! composition root's policy on the background executor: putting it in
//! force may wait for the encoder to switch its rate. A change that was
//! not saved still applies until Open Record closes, and the section says
//! why it was not saved. Without a policy in the services the section
//! says it is not available. Where the encoder cannot change its bitrate
//! while it runs, the policy only lowers the preview: the section says
//! so and leaves the two settings of the bitrate out (ADR-0292).

use std::rc::Rc;
use std::sync::Arc;

use gpui::{div, prelude::*, Context, Div, FontWeight, Role, SharedString, Toggled};
use openrecord_application::ports::preferences::AdaptivePolicyPreferences;
use openrecord_application::services::adaptive_policy::AdaptiveService;

use super::page::error_note;
use super::{program_facts, SettingsView};
use crate::components::{glass_panel, section_header, segmented, toggle, OnChange, SWITCH_RADIUS};
use crate::locale::{self, fill, text, Key};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{font_size, px, spacing};
use crate::views::save_order::SaveOrder;

/// The lowest shares of the stream's bitrate offered, in percent: from
/// the policy's own lowest to none taken away.
pub(super) const FLOORS: [u8; 4] = [
    AdaptivePolicyPreferences::MIN_STREAM_FLOOR_PERCENT,
    50,
    75,
    100,
];

/// What the section holds between frames.
#[derive(Debug, Default)]
pub(super) struct AdaptiveSection {
    /// The settings as the user set them, until the policy has them.
    pending: Option<AdaptivePolicyPreferences>,
    /// Puts the changes in force and saves them in the order they were
    /// made; only the newest one's answer clears `pending`.
    saves: SaveOrder,
    /// Why the last change was not saved, in the policy's words.
    pub(super) error: Option<String>,
}

impl SettingsView {
    /// The Adaptive resources section.
    pub(super) fn adaptive_panel(&mut self, palette: &Palette, cx: &mut Context<'_, Self>) -> Div {
        let language = locale::language(cx);
        let panel = glass_panel(palette)
            .debug_selector(|| "adaptive-section".to_owned())
            .child(section_header(
                text(Key::AdaptiveSection, language),
                None,
                palette,
            ));
        let Some(service) = cx
            .try_global::<UiServices>()
            .and_then(|services| services.adaptive.clone())
        else {
            return panel.child(
                div()
                    .debug_selector(|| "adaptive-unavailable".to_owned())
                    .text_color(palette.text_muted)
                    .child(text(Key::AdaptiveUnavailable, language)),
            );
        };
        let now = self
            .adaptive
            .pending
            .unwrap_or_else(|| service.preferences());
        let stream_fixed = program_facts::stream_bitrate_fixed(program_facts::current(cx));
        let on = self.adaptive_switch(
            &service,
            &Switch {
                id: "adaptive-switch",
                title: Key::AdaptiveSwitch,
                help: if stream_fixed {
                    Key::AdaptiveSwitchHelpPreview
                } else {
                    Key::AdaptiveSwitchHelp
                },
                on: now.enabled,
                next: AdaptivePolicyPreferences {
                    enabled: !now.enabled,
                    ..now
                },
            },
            palette,
            cx,
        );
        let mut panel = panel.child(on);
        if !stream_fixed {
            let recording = self.adaptive_switch(
                &service,
                &Switch {
                    id: "adaptive-recording",
                    title: Key::AdaptiveRecording,
                    help: Key::AdaptiveRecordingHelp,
                    on: now.may_lower_recording,
                    next: AdaptivePolicyPreferences {
                        may_lower_recording: !now.may_lower_recording,
                        ..now
                    },
                },
                palette,
                cx,
            );
            let floor = self.adaptive_floor(&service, now, palette, cx);
            panel = panel.child(recording).child(floor);
        }
        if let Some(reason) = &self.adaptive.error {
            panel = panel.child(error_note(
                "adaptive-error",
                fill(Key::AdaptiveNotSaved, language, &[("reason", reason)]),
                palette,
            ));
        }
        panel
    }

    /// One switch of the section, with its title and what it means.
    fn adaptive_switch(
        &mut self,
        service: &Arc<AdaptiveService>,
        switch: &Switch,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let focus = self.focus.get(switch.id, 0, cx);
        let service = Arc::clone(service);
        let next = switch.next;
        let control = self
            .focusable(
                toggle(switch.id, switch.on, palette)
                    .role(Role::Switch)
                    .aria_label(text(switch.title, language))
                    .aria_toggled(if switch.on {
                        Toggled::True
                    } else {
                        Toggled::False
                    }),
                &focus,
                SWITCH_RADIUS,
                palette,
            )
            .on_click(cx.listener(move |view, _, _, cx| {
                view.change_adaptive(Arc::clone(&service), next, cx);
            }));
        setting(
            text(switch.title, language),
            text(switch.help, language),
            control.into_any_element(),
            palette,
        )
    }

    /// The lowest share of the stream's bitrate, one choice of
    /// [`FLOORS`].
    fn adaptive_floor(
        &mut self,
        service: &Arc<AdaptiveService>,
        now: AdaptivePolicyPreferences,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let labels: Vec<SharedString> = FLOORS
            .iter()
            .map(|percent| {
                fill(
                    Key::AdaptiveFloorChoice,
                    language,
                    &[("percent", &percent.to_string())],
                )
                .into()
            })
            .collect();
        let selected = FLOORS
            .iter()
            .position(|percent| *percent == now.stream_floor_percent)
            .unwrap_or(1);
        let view = cx.entity().downgrade();
        let service = Arc::clone(service);
        let on_select: OnChange<usize> = Rc::new(move |index: usize, _, cx| {
            let Some(floor) = FLOORS.get(index).copied() else {
                return;
            };
            let next = AdaptivePolicyPreferences {
                stream_floor_percent: floor,
                ..now
            };
            let service = Arc::clone(&service);
            // The view only goes away with its window.
            let _ = view.update(cx, |view, cx| view.change_adaptive(service, next, cx));
        });
        let focus = self.focus.get("adaptive-floor", 0, cx);
        let ringed = self.visible_focus.as_ref() == Some(&focus);
        let choices = segmented(
            "adaptive-floor",
            &labels,
            selected,
            &focus,
            ringed,
            palette,
            &on_select,
        )
        .aria_label(text(Key::AdaptiveFloor, language));
        setting(
            text(Key::AdaptiveFloor, language),
            text(Key::AdaptiveFloorHelp, language),
            choices.into_any_element(),
            palette,
        )
    }

    /// Show `next` at once, and put it in force and save it on the
    /// background executor.
    pub(super) fn change_adaptive(
        &mut self,
        service: Arc<AdaptiveService>,
        next: AdaptivePolicyPreferences,
        cx: &mut Context<'_, Self>,
    ) {
        let save = self.adaptive.saves.begin();
        self.adaptive.pending = Some(next);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let ordered = save.clone();
            let result = cx
                .background_executor()
                .spawn(async move { ordered.run(|| service.set_preferences(next).map(|_| ())) })
                .await;
            let _ = this.update(cx, |view, cx| {
                if save.is_newest() {
                    view.adaptive.pending = None;
                    view.adaptive.error =
                        result.and_then(Result::err).map(|error| error.to_string());
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

/// One switch of the section.
struct Switch {
    /// Its element id, and its focus handle's name.
    id: &'static str,
    title: Key,
    help: Key,
    /// Whether it is on now.
    on: bool,
    /// The settings a click puts in force.
    next: AdaptivePolicyPreferences,
}

/// A row: `title` over `help` on the left, `control` on the right.
fn setting(
    title: &'static str,
    help: &'static str,
    control: gpui::AnyElement,
    palette: &Palette,
) -> Div {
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
                .child(div().font_weight(FontWeight::MEDIUM).child(title))
                .child(
                    div()
                        .text_size(px(font_size::CAPTION))
                        .text_color(palette.text_faint)
                        .child(help),
                ),
        )
        .child(control)
}

#[cfg(test)]
#[path = "adaptive_tests.rs"]
mod tests;

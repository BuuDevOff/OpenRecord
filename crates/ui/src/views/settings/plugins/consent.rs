//! The permission prompt of the Plugins page (ADR-0215 decision 8,
//! ADR-0256): shown in a plugin's row before it is turned on, it says in
//! plain words what the plugin will be able to do, the domain's
//! [`ConsentPrompt`] lines in its order (elevated first). For a plugin
//! that runs as a program it says so, with the user's rights; for that
//! plugin, and for any plugin asking for an elevated permission, Allow
//! and turn on waits until the user ticks the box. Cancel, or Escape,
//! closes it and turns nothing on.

use gpui::{
    div, prelude::*, AnyElement, Context, Div, FontWeight, KeyDownEvent, Role, SharedString,
    Toggled,
};
use openrecord_application::ports::plugin_host::InstalledPlugin;
use openrecord_domain::plugin::ConsentPrompt;

use super::{permission_text, Asking, TURN_FOCUS};
use crate::components::{button, ButtonKind};
use crate::locale::{fill, text, Key, Language};
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};
use crate::views::settings::page::note;
use crate::views::settings::SettingsView;

/// The focus name of the prompt's box.
const CHECK_FOCUS: &str = "plugin-consent-check";
/// The focus name of the prompt's Cancel.
const CANCEL_FOCUS: &str = "plugin-consent-cancel";
/// The focus name of the prompt's Allow and turn on.
const ALLOW_FOCUS: &str = "plugin-consent-allow";
/// The side of the prompt's box.
const BOX: f32 = 18.0;

/// The prompt of `plugin`: every permission its manifest asks for, since
/// turning a plugin on grants all of them or none.
pub(super) fn prompt_of(plugin: &InstalledPlugin) -> ConsentPrompt {
    ConsentPrompt::new(&plugin.manifest, &plugin.manifest.capabilities)
}

/// Whether Allow and turn on may be pressed.
pub(super) fn may_allow(asking: &Asking) -> bool {
    asking.ticked || !prompt_of(&asking.plugin).needs_check_box
}

impl SettingsView {
    /// Show the permission prompt of `plugin`, row `index`, and take the
    /// focus to its first control.
    pub(super) fn ask_consent(
        &mut self,
        index: u64,
        plugin: InstalledPlugin,
        cx: &mut Context<'_, Self>,
    ) {
        let first = if prompt_of(&plugin).needs_check_box {
            CHECK_FOCUS
        } else {
            ALLOW_FOCUS
        };
        self.plugins.refused = None;
        self.plugins.asking = Some(Asking {
            plugin,
            ticked: false,
        });
        self.pending_focus = Some(self.focus.get(first, index, cx));
        cx.notify();
    }

    /// Close the prompt of row `index` and turn nothing on.
    pub(super) fn cancel_consent(&mut self, index: u64, cx: &mut Context<'_, Self>) {
        self.plugins.asking = None;
        self.pending_focus = Some(self.focus.get(TURN_FOCUS, index, cx));
        cx.notify();
    }

    /// Allow the plugin asked about and turn it on, if the box is ticked
    /// when it must be.
    fn allow_consent(&mut self, cx: &mut Context<'_, Self>) {
        let Some(asking) = self.plugins.asking.clone() else {
            return;
        };
        if !may_allow(&asking) {
            return;
        }
        let manifest = asking.plugin.manifest;
        self.turn_plugin(manifest.id, manifest.name, true, cx);
    }

    /// The prompt of `asking`, in row `index`.
    pub(super) fn consent_panel(
        &mut self,
        index: u64,
        asking: &Asking,
        palette: &Palette,
        language: Language,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let manifest = &asking.plugin.manifest;
        let prompt = prompt_of(&asking.plugin);
        let title = fill(
            Key::PluginsConsentTitle,
            language,
            &[("name", &manifest.name)],
        );
        let mut lines = div().flex().flex_col().gap(px(spacing::XS));
        if prompt.lines.is_empty() {
            lines = lines.child(note(text(Key::PluginsConsentNothing, language), palette));
        }
        for line in &prompt.lines {
            lines = lines.child(
                div()
                    .flex()
                    .gap(px(spacing::S))
                    .child(div().flex_none().text_color(palette.text_faint).child("•"))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(permission_text(line.capability, language)),
                    ),
            );
        }
        let mut panel = div()
            .id(SharedString::from(format!(
                "plugin-consent-{}",
                manifest.id
            )))
            .role(Role::Group)
            .aria_label(SharedString::from(title.clone()))
            .flex()
            .flex_col()
            .gap(px(spacing::M))
            .p(px(spacing::M))
            .rounded(px(radius::MD))
            .border_1()
            .border_color(palette.control_border)
            .on_key_down(cx.listener(move |view, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                    cx.stop_propagation();
                    view.cancel_consent(index, cx);
                }
            }))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
            .child(fill(
                Key::PluginsConsentIntro,
                language,
                &[("name", &manifest.name), ("publisher", &manifest.publisher)],
            ))
            .child(lines);
        if prompt.runs_as_program {
            panel = panel.child(
                div()
                    .text_size(px(font_size::BODY))
                    .text_color(palette.error_text)
                    .child(text(Key::PluginsConsentRunsAsProgram, language)),
            );
        }
        if prompt.needs_check_box {
            panel = panel.child(self.consent_box(index, asking.ticked, language, palette, cx));
        }
        let buttons = self.consent_buttons(index, may_allow(asking), language, palette, cx);
        panel.child(buttons).into_any_element()
    }

    /// Cancel, and Allow and turn on, which waits for the box when
    /// `allowed` is false.
    fn consent_buttons(
        &mut self,
        index: u64,
        allowed: bool,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let cancel_focus = self.focus.get(CANCEL_FOCUS, index, cx);
        let cancel = self
            .focusable(
                button(
                    "plugin-consent-cancel",
                    text(Key::PluginsConsentCancel, language),
                    ButtonKind::Quiet,
                    false,
                    palette,
                ),
                &cancel_focus,
                radius::MD,
                palette,
            )
            .on_click(cx.listener(move |view, _, _, cx| view.cancel_consent(index, cx)));
        let allow_focus = self.focus.get(ALLOW_FOCUS, index, cx);
        let allow = self.focusable(
            button(
                "plugin-consent-allow",
                text(Key::PluginsConsentAllow, language),
                ButtonKind::Primary,
                !allowed,
                palette,
            ),
            &allow_focus,
            radius::MD,
            palette,
        );
        #[cfg(test)]
        let allow = allow.debug_selector(|| "plugin-consent-allow".to_owned());
        let allow = if allowed {
            allow
                .on_click(cx.listener(|view, _, _, cx| view.allow_consent(cx)))
                .into_any_element()
        } else {
            allow.into_any_element()
        };
        div()
            .flex()
            .flex_wrap()
            .justify_end()
            .gap(px(spacing::M))
            .child(cancel)
            .child(allow)
    }

    /// The box of the prompt, ticked or not.
    fn consent_box(
        &mut self,
        index: u64,
        ticked: bool,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let label = text(Key::PluginsConsentCheckBox, language);
        let focus = self.focus.get(CHECK_FOCUS, index, cx);
        let mark = div()
            .flex_none()
            .size(px(BOX))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(radius::SM))
            .border_1()
            .border_color(palette.control_border)
            .when(ticked, |mark| {
                mark.bg(palette.shared.accent)
                    .text_color(palette.shared.on_accent)
                    .child("✓")
            });
        let control = self
            .focusable(
                div()
                    .id("plugin-consent-check")
                    .role(Role::CheckBox)
                    .aria_label(label)
                    .aria_toggled(if ticked {
                        Toggled::True
                    } else {
                        Toggled::False
                    })
                    .flex()
                    .items_center()
                    .gap(px(spacing::S))
                    .cursor_pointer()
                    .child(mark)
                    .child(label),
                &focus,
                radius::SM,
                palette,
            )
            .on_click(cx.listener(|view, _, _, cx| {
                if let Some(asking) = &mut view.plugins.asking {
                    asking.ticked = !asking.ticked;
                    cx.notify();
                }
            }));
        #[cfg(test)]
        let control = control.debug_selector(|| "plugin-consent-check".to_owned());
        control.into_any_element()
    }
}

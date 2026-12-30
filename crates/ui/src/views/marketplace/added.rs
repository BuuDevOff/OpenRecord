//! The plugins the user added to the Marketplace themself, with
//! `or plugin add` (ADR-0448), under the registry's: where each comes from,
//! what it asks for, and a button that has it reviewed, with its warning,
//! as any package (ADR-0290). Without one, nothing is shown.

use std::sync::Arc;

use gpui::{prelude::*, AnyElement, Context, FocusHandle, Window};
use openrecord_application::ports::plugin_registry::{AddedPlugin, AddedPluginsPort};

use super::browse::{line, row, MAX_WIDTH};
use super::MarketplaceView;
use crate::components::{glass_panel, section_header, ButtonKind};
use crate::locale::{self, fill, text, Key};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{px, spacing};

/// What the tab holds of them between frames.
pub(super) struct Added {
    pub(super) port: Option<Arc<dyn AddedPluginsPort>>,
    plugins: Vec<AddedPlugin>,
    /// The focus of each row's button.
    focus: Vec<FocusHandle>,
}

impl Added {
    /// Those of the services. Reads nothing.
    pub(super) fn new(cx: &Context<'_, MarketplaceView>) -> Self {
        Self {
            port: cx
                .try_global::<UiServices>()
                .and_then(|services| services.added_plugins.clone()),
            plugins: Vec::new(),
            focus: Vec::new(),
        }
    }
}

impl MarketplaceView {
    /// Read the user's list again: a command may have changed it.
    pub(super) fn read_added(&self, cx: &Context<'_, Self>) {
        let port = self
            .browse
            .as_ref()
            .and_then(|browse| browse.added.port.clone());
        let Some(port) = port else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let plugins = cx
                .background_executor()
                .spawn(async move { port.added() })
                .await;
            this.update(cx, |view, cx| {
                if let Some(browse) = &mut view.browse {
                    browse.added.plugins = plugins;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// The panel of the plugins the user added; `None` without one.
    pub(super) fn added_panel(
        &mut self,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<AnyElement> {
        let language = locale::language(cx);
        let browse = self.browse.as_mut()?;
        if browse.added.plugins.is_empty() {
            return None;
        }
        while browse.added.focus.len() < browse.added.plugins.len() {
            let focus = cx.focus_handle().tab_stop(true);
            browse.added.focus.push(focus);
        }
        let busy = browse.is_busy();
        let mut panel = glass_panel(palette)
            .w_full()
            .max_w(px(MAX_WIDTH))
            .gap(px(spacing::S))
            .child(section_header(
                text(Key::MarketplaceAdded, language),
                None,
                palette,
            ))
            .child(line(
                text(Key::MarketplaceAddedBody, language),
                palette.text_muted,
            ));
        for (plugin, focus) in browse.added.plugins.iter().zip(&browse.added.focus) {
            let version = plugin.version.to_string();
            let installed = browse.installed.iter().any(|installed| {
                installed.manifest.id == plugin.id && installed.manifest.version == plugin.version
            });
            let control = if installed {
                line(
                    text(Key::MarketplaceInstalled, language),
                    palette.text_muted,
                )
                .into_any_element()
            } else {
                let wanted = plugin.clone();
                let name = [("name", plugin.name.as_str()), ("version", &version)];
                Self::browse_button(
                    format!("marketplace-added-get-{}", plugin.id),
                    text(Key::MarketplaceInstall, language).into(),
                    fill(Key::MarketplaceInstallName, language, &name).into(),
                    ButtonKind::Secondary,
                    busy,
                    focus,
                    palette,
                    window,
                )
                .when(!busy, |get| {
                    get.on_click(cx.listener(move |view, _, _, cx| view.get_added(&wanted, cx)))
                })
                .into_any_element()
            };
            panel = panel.child(row(
                format!("marketplace-added-{}", plugin.id),
                format!("{} {version}", plugin.name),
                [&plugin.publisher, ""],
                &plugin.origin,
                &plugin.asks,
                control,
                language,
                palette,
            ));
        }
        Some(panel.into_any_element())
    }
}

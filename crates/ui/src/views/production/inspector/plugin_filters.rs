//! The filters plugins make, in the source inspector (ADR-0451): the ones
//! it offers to add, the name a filter goes by, and what its card says of
//! the plugin behind it.
//!
//! Where each plugin stands, and how it filters the inspected source, is
//! read on the background executor while the inspector is open, every
//! [`READ_PERIOD`].

use std::sync::Arc;
use std::time::Duration;

use gpui::{div, prelude::*, ClickEvent, Context, Div, Role, SharedString, Task, Window};
use openrecord_application::ports::plugin_filters::FilterStanding;
use openrecord_application::ports::plugin_sounds::{PluginSoundSource, PluginSoundState};
use openrecord_domain::ids::SourceId;
use openrecord_domain::plugin::PluginId;
use openrecord_domain::scene::{ItemContent, PluginFilter, SourceFilter};

use super::draw::{caption, keep_press, text_button};
use super::plugin_effects::{offered, problems_of};
use super::{SourceInspector, Stop};
use crate::locale::{say, say_with, Key};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{px, spacing};

/// How often the plugins are read again.
pub(super) const READ_PERIOD: Duration = Duration::from_secs(1);

/// An installed plugin that filters pictures, and how it filters the
/// inspected source, when it does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FilterPlugin {
    pub(super) plugin: PluginSoundSource,
    pub(super) standing: Option<FilterStanding>,
    /// Whether it is an effect on the graphics card (ADR-0467), not a
    /// program.
    pub(super) effect: bool,
}

/// What `plugin` is called: its name, or its identifier until it is known.
pub(super) fn name(plugin: &PluginId, known: Option<&[FilterPlugin]>) -> SharedString {
    found(plugin, known).map_or_else(
        || plugin.to_string().into(),
        |found| found.plugin.name.clone().into(),
    )
}

fn found<'a>(plugin: &PluginId, known: Option<&'a [FilterPlugin]>) -> Option<&'a FilterPlugin> {
    let mut known = known.unwrap_or_default().iter();
    known.find(|known| known.plugin.plugin == *plugin)
}

/// What the card of a filter says of `plugin`; `None` until the plugins are
/// read.
pub(super) fn words(plugin: &PluginId, known: Option<&[FilterPlugin]>) -> Option<SharedString> {
    known?;
    let Some(FilterPlugin {
        plugin, standing, ..
    }) = found(plugin, known)
    else {
        return Some(say(Key::InspectPluginMissing).into());
    };
    let said = say(match (plugin.state, standing) {
        (PluginSoundState::Running, Some(FilterStanding::Late)) => Key::InspectPluginLate,
        (PluginSoundState::Running, Some(FilterStanding::Unreadable)) => {
            Key::InspectPluginUnreadable
        }
        (PluginSoundState::Running, _) => Key::InspectPluginRunning,
        (PluginSoundState::Starting, _) => Key::InspectPluginStarting,
        (PluginSoundState::Off, _) => Key::InspectPluginOff,
        (PluginSoundState::Stopped, _) => Key::InspectPluginStopped,
    });
    if plugin.late == 0 {
        return Some(said.into());
    }
    let count = plugin.late.to_string();
    let late = say_with(Key::InspectPluginLateCount, &[("count", &count)]);
    Some(format!("{said} {late}").into())
}

impl SourceInspector {
    /// Read the plugins while the inspector is open. Closing it, or opening
    /// it on another item, drops the task.
    pub(super) fn watch_plugins(&self, cx: &mut Context<'_, Self>) -> Task<()> {
        let Some(source) = self.inspected_source() else {
            return Task::ready(());
        };
        let offers = Arc::clone(&cx.global::<UiServices>().source_filters);
        let pictures = cx.global::<UiServices>().plugin_pictures.clone();
        cx.spawn(async move |this, cx| loop {
            let files = this.read_with(cx, |inspector, cx| inspector.effect_pictures(cx));
            let Ok(files) = files else { return };
            let (offers, pictures) = (Arc::clone(&offers), pictures.clone());
            let read = cx.background_spawn(async move {
                let plugins = offers.filters().into_iter();
                let with_standing = plugins.map(|plugin| FilterPlugin {
                    standing: offers.standing(source, &plugin.plugin),
                    plugin,
                    effect: false,
                });
                let problems = problems_of(files, pictures.as_deref());
                (with_standing.collect::<Vec<_>>(), problems)
            });
            let (mut read, problems) = read.await;
            let shown = this.update(cx, |inspector, cx| {
                read.extend(offered(cx));
                let same = inspector.plugins.as_ref() == Some(&read);
                if !same || inspector.effects.problems != problems {
                    inspector.plugins = Some(read);
                    inspector.effects.problems = problems;
                    inspector.sync(cx);
                    cx.notify();
                }
            });
            if shown.is_err() {
                return;
            }
            cx.background_executor().timer(READ_PERIOD).await;
        })
    }

    /// The source the inspected item shows.
    fn inspected_source(&self) -> Option<SourceId> {
        let (scene, item) = self.target?;
        match self.read.item(scene, item)?.content {
            ItemContent::Source(source) => Some(source),
            _ => None,
        }
    }

    /// The buttons that add the filter of a plugin, when one is installed.
    pub(super) fn add_plugins(
        &mut self,
        full: bool,
        order: &mut Vec<Stop>,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<Div> {
        let plugins = self.plugins.clone().filter(|known| !known.is_empty())?;
        let mut row = div().flex().flex_none().flex_wrap().gap(px(2.0));
        for (number, FilterPlugin { plugin, .. }) in plugins.into_iter().enumerate() {
            let label = say_with(Key::InspectPluginAdd, &[("name", &plugin.name)]);
            let element = text_button(("inspector-add-plugin", number), false, full, palette)
                .debug_selector(move || format!("inspector-add-plugin-{number}"))
                .role(Role::Button)
                .aria_label(label.clone())
                .child(label);
            row = row.child(if full {
                element
            } else {
                let element =
                    element.on_click(cx.listener(move |inspector, _: &ClickEvent, _, cx| {
                        inspector.add(
                            SourceFilter::Plugin(PluginFilter::new(plugin.plugin.clone())),
                            cx,
                        );
                    }));
                let stop = Stop::AddPlugin(number);
                self.reach(keep_press(element), stop, order, palette, window, cx)
            });
        }
        let heading = caption(say(Key::InspectPluginFilters), palette.text_muted);
        Some(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .gap(px(spacing::XS))
                .child(heading)
                .child(row),
        )
    }
}

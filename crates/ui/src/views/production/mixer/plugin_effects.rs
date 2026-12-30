//! The effects plugins make, in the effects editor (ADR-0449): the ones
//! the add menu offers, the name an effect goes by, and what its card says
//! of the plugin behind it.
//!
//! Where each plugin stands is read on the background executor while the
//! editor is open and offers or shows one, every [`READ_PERIOD`].

use std::sync::Arc;
use std::time::Duration;

use gpui::{AppContext as _, Context, SharedString, Task};
use openrecord_application::ports::plugin_sounds::{PluginSoundSource, PluginSoundState};
use openrecord_domain::audio_routing::{Effect, EffectChain, PluginEffect};

use super::panel::MixerPanel;
use crate::locale::{say, say_with, Key};
use crate::services::UiServices;

/// How often the plugins are read again.
const READ_PERIOD: Duration = Duration::from_secs(2);

/// The name of `effect` when a plugin makes it: the plugin's, or its
/// identifier until it is known.
pub(super) fn name(effect: &Effect, plugins: Option<&[PluginSoundSource]>) -> Option<SharedString> {
    let Effect::Plugin(made_by) = effect else {
        return None;
    };
    Some(source(*made_by, plugins).map_or_else(
        || SharedString::new_static(made_by.as_str()),
        |source| source.name.clone().into(),
    ))
}

fn source(
    made_by: PluginEffect,
    plugins: Option<&[PluginSoundSource]>,
) -> Option<&PluginSoundSource> {
    let mut plugins = plugins.unwrap_or_default().iter();
    plugins.find(|source| source.plugin.as_str() == made_by.as_str())
}

/// What the card of `effect` says of its plugin; `None` for another
/// effect, and until the plugins are read.
pub(super) fn words(
    effect: &Effect,
    plugins: Option<&[PluginSoundSource]>,
) -> Option<SharedString> {
    let Effect::Plugin(made_by) = effect else {
        return None;
    };
    plugins?;
    let Some(source) = source(*made_by, plugins) else {
        return Some(say(Key::FxPluginMissing).into());
    };
    let said = say(match source.state {
        PluginSoundState::Running => Key::FxPluginRunning,
        PluginSoundState::Starting => Key::FxPluginStarting,
        PluginSoundState::Off => Key::FxPluginOff,
        PluginSoundState::Stopped => Key::FxPluginStopped,
    });
    if source.late == 0 {
        return Some(said.into());
    }
    let late = say_with(Key::FxPluginLate, &[("count", &source.late.to_string())]);
    Some(format!("{said} {late}").into())
}

/// The effects the add menu offers besides Open Record's own.
pub(super) fn offered(plugins: Option<&[PluginSoundSource]>) -> Vec<(PluginEffect, SharedString)> {
    let plugins = plugins.unwrap_or_default().iter();
    plugins
        .map(|source| {
            let name = source.name.clone().into();
            (PluginEffect::new(&source.plugin), name)
        })
        .collect()
}

fn holds_one(chain: &EffectChain) -> bool {
    let mut slots = chain.slots.iter();
    slots.any(|slot| matches!(slot.effect, Effect::Plugin(_)))
}

impl MixerPanel {
    /// Read the plugins that make an effect while the open editor offers
    /// or shows one. Closing the editor drops the task.
    pub(super) fn watch_plugin_effects(cx: &mut Context<'_, Self>) -> Task<()> {
        let offers = Arc::clone(&cx.global::<UiServices>().audio_inputs);
        cx.spawn(async move |this, cx| loop {
            let wanted = this.update(cx, |panel, _| {
                let editor = panel.effects.as_ref()?;
                Some(editor.plugins.is_none() || editor.adding || holds_one(&editor.chain))
            });
            let Ok(Some(wanted)) = wanted else {
                return;
            };
            if wanted {
                let offers = Arc::clone(&offers);
                let read = cx.background_spawn(async move { offers.effects() }).await;
                let shown = this.update(cx, |panel, cx| {
                    if let Some(editor) = panel.effects.as_mut() {
                        if editor.set_plugins(read) {
                            editor.keep_stops(cx);
                            cx.notify();
                        }
                    }
                });
                if shown.is_err() {
                    return;
                }
            }
            cx.background_executor().timer(READ_PERIOD).await;
        })
    }
}

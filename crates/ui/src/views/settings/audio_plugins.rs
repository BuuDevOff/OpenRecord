//! The plugins among the sources of the Audio page (ADR-0342): what an
//! input that plays one says of it, whether it runs, is off, stopped or
//! was removed, and how often it was late.
//!
//! Where each plugin stands is read with the device report, on the
//! background executor, and only while an input plays one.

use openrecord_application::ports::audio_inputs::AudioInputOffers;
use openrecord_application::ports::plugin_sounds::{PluginSoundSource, PluginSoundState};
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_domain::audio_routing::InputKind;

use crate::locale::{fill, text, Key, Language};

/// The plugins that provide sound, for the inputs that play one; `None`,
/// as before the first read, when no input does. Reads files.
pub(super) fn read(
    routing: Option<&AudioRoutingService>,
    offers: &dyn AudioInputOffers,
) -> Option<Vec<PluginSoundSource>> {
    let played = routing.is_some_and(|routing| {
        let document = routing.document();
        let mut kinds = document.inputs.iter().map(|input| &input.kind);
        kinds.any(|kind| kind.played_plugin().is_some())
    });
    played.then(|| offers.plugins())
}

/// What an input of `kind` that plays a plugin says of it, from
/// `sources`, `None` until they are read; `None` for another kind.
pub(super) fn words(
    kind: &InputKind,
    sources: Option<&[PluginSoundSource]>,
    language: Language,
) -> Option<String> {
    let plugin = kind.played_plugin()?;
    let Some(sources) = sources else {
        return Some(text(Key::AudioSourcePluginUnread, language).to_owned());
    };
    let Some(source) = sources.iter().find(|source| source.plugin == plugin) else {
        return Some(fill(
            Key::AudioSourcePluginMissing,
            language,
            &[("plugin", plugin.as_str())],
        ));
    };
    let key = match source.state {
        PluginSoundState::Running => Key::AudioSourcePlugin,
        PluginSoundState::Starting => Key::AudioSourcePluginStarting,
        PluginSoundState::Off => Key::AudioSourcePluginOff,
        PluginSoundState::Stopped => Key::AudioSourcePluginStopped,
    };
    let mut said = fill(key, language, &[("name", &source.name)]);
    if source.late > 0 {
        said.push_str(if said.ends_with('.') { " " } else { ". " });
        said.push_str(&fill(
            Key::AudioSourcePluginLate,
            language,
            &[("count", &source.late.to_string())],
        ));
    }
    Some(said)
}

#[cfg(test)]
#[path = "audio_plugins_tests.rs"]
mod tests;

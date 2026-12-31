//! The effect a package of the kind `effect` holds (ADR-0455): its entry, a
//! description in JSON, and the WGSL it names. Nothing of it runs here.

use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::Arc;

use openrecord_application::ports::plugin_host::PluginHostError;
use openrecord_domain::plugin::effect::{
    color_of, EffectControl, EffectDescription, EffectPass, EffectPreset, EffectSetting,
};
use openrecord_domain::plugin::settings::{LocalText, SettingOption};
use openrecord_domain::plugin::PluginKind;
use serde::Deserialize;

use crate::package::CheckedPackage;

/// The longest description, and the longest shader, in bytes.
pub const MAX_EFFECT_BYTES: u64 = 64 * 1024;

type Label = BTreeMap<String, String>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Description {
    passes: Vec<Pass>,
    #[serde(default)]
    settings: Vec<Setting>,
    #[serde(default)]
    presets: Vec<Preset>,
    #[serde(default)]
    moves: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pass {
    shader: String,
    #[serde(default = "one")]
    shrink: u32,
}

const fn one() -> u32 {
    1
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Setting {
    key: String,
    label: Label,
    #[serde(default)]
    only_when: Option<(String, String)>,
    control: Control,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
enum Control {
    Number {
        min: f32,
        max: f32,
        step: f32,
        default: f32,
    },
    Color {
        default: String,
    },
    Toggle {
        default: bool,
    },
    Choice {
        options: Vec<Choice>,
        default: String,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Choice {
    value: String,
    label: Label,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Preset {
    label: Label,
    values: BTreeMap<String, String>,
}

/// An effect read from its package.
#[derive(Debug, Clone, PartialEq)]
pub struct CardEffect {
    /// Its passes and what the user sets.
    pub description: EffectDescription,
    /// Its shaders in WGSL, by place.
    pub shaders: Vec<Arc<str>>,
}

impl CardEffect {
    /// The effect described by `bytes`, whose shaders `read` gives by their
    /// path in the package. `None` when it breaks a rule.
    pub fn read(bytes: &[u8], mut read: impl FnMut(&str) -> Option<Vec<u8>>) -> Option<Self> {
        let written: Description = serde_json::from_slice(bytes).ok()?;
        let mut places: HashMap<String, usize> = HashMap::new();
        let mut shaders = Vec::new();
        let mut passes = Vec::new();
        for pass in written.passes {
            let shader = if let Some(&place) = places.get(&pass.shader) {
                place
            } else {
                shaders.push(Arc::from(String::from_utf8(read(&pass.shader)?).ok()?));
                places.insert(pass.shader, shaders.len() - 1);
                shaders.len() - 1
            };
            passes.push(EffectPass {
                shader,
                shrink: pass.shrink,
            });
        }
        let presets = written.presets.into_iter().map(|preset| {
            Some(EffectPreset {
                label: LocalText::new(preset.label)?,
                values: preset.values,
            })
        });
        let description = EffectDescription {
            shaders: shaders.len(),
            passes,
            settings: written
                .settings
                .into_iter()
                .map(setting)
                .collect::<Option<_>>()?,
            presets: presets.collect::<Option<_>>()?,
            moves: written.moves,
        };
        description.validate().ok()?;
        Some(Self {
            description,
            shaders,
        })
    }

    /// The effect of a package just checked, whose files are in `folder`.
    ///
    /// # Errors
    ///
    /// [`PluginHostError::Invalid`] when it breaks a rule.
    pub fn of_package(folder: &Path, package: &CheckedPackage) -> Result<Self, PluginHostError> {
        let bytes = |path: &str| {
            // Only what the signature covers.
            let listed = package.file.files().iter().any(|f| f.path.as_str() == path);
            if !listed {
                return None;
            }
            let mut whole = folder.to_path_buf();
            whole.extend(path.split('/'));
            let mut bytes = Vec::new();
            let file = File::open(whole).ok()?;
            file.take(MAX_EFFECT_BYTES + 1)
                .read_to_end(&mut bytes)
                .ok()?;
            (bytes.len() as u64 <= MAX_EFFECT_BYTES).then_some(bytes)
        };
        bytes(package.entry.as_str())
            .and_then(|description| Self::read(&description, bytes))
            .ok_or(PluginHostError::Invalid)
    }
}

/// [`CardEffect::of_package`] for an effect; nothing to do for the others.
pub(crate) fn check_package(
    folder: &Path,
    package: &CheckedPackage,
) -> Result<(), PluginHostError> {
    if package.file.manifest().kind == PluginKind::Effect {
        CardEffect::of_package(folder, package)?;
    }
    Ok(())
}

fn setting(written: Setting) -> Option<EffectSetting> {
    let control = match written.control {
        Control::Number {
            min,
            max,
            step,
            default,
        } => EffectControl::Number {
            min,
            max,
            step,
            default,
        },
        Control::Color { default } => EffectControl::Color {
            default: color_of(&default)?,
        },
        Control::Toggle { default } => EffectControl::Toggle { default },
        Control::Choice { options, default } => {
            let default = options.iter().position(|option| option.value == default)?;
            let options = options.into_iter().map(|option| {
                Some(SettingOption {
                    value: option.value,
                    label: LocalText::new(option.label)?,
                })
            });
            EffectControl::Choice {
                options: options.collect::<Option<_>>()?,
                default,
            }
        }
    };
    Some(EffectSetting {
        key: written.key,
        label: LocalText::new(written.label)?,
        control,
        only_when: written.only_when,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLUR: &str = r##"{
        "passes": [
            {"shader": "down.wgsl", "shrink": 2},
            {"shader": "down.wgsl", "shrink": 4},
            {"shader": "up.wgsl"}
        ],
        "settings": [
            {"key": "strength", "label": {"en": "Strength", "fr": "Intensité"},
             "control": {"type": "number", "min": 0, "max": 100, "step": 1, "default": 20}},
            {"key": "tint", "label": {"en": "Tint"},
             "control": {"type": "color", "default": "#ff000033"}}
        ],
        "presets": [{"label": {"en": "Strong"}, "values": {"strength": "80"}}]
    }"##;

    fn files(path: &str) -> Option<Vec<u8>> {
        matches!(path, "down.wgsl" | "up.wgsl").then(|| path.as_bytes().to_vec())
    }

    #[test]
    fn a_shader_used_twice_is_kept_once() {
        let effect = CardEffect::read(BLUR.as_bytes(), files).unwrap();
        assert_eq!(effect.shaders.len(), 2);
        let passes: Vec<_> = effect
            .description
            .passes
            .iter()
            .map(|pass| (pass.shader, pass.shrink))
            .collect();
        assert_eq!(passes, [(0, 2), (0, 4), (1, 1)]);
        assert_eq!(effect.description.settings.len(), 2);
    }

    #[test]
    fn what_breaks_a_rule_is_not_an_effect() {
        for (from, to) in [
            ("up.wgsl", "gone.wgsl"),
            ("\"shrink\": 2", "\"shrink\": 0"),
            ("#ff000033", "red"),
            ("\"en\": \"Strength\", ", ""),
            ("\"passes\"", "\"more\": 1, \"passes\""),
            ("\"type\": \"number\"", "\"type\": \"sound\""),
        ] {
            assert!(BLUR.contains(from), "{from}");
            let broken = BLUR.replace(from, to);
            assert!(CardEffect::read(broken.as_bytes(), files).is_none(), "{to}");
        }
        assert!(CardEffect::read(BLUR.as_bytes(), |_| Some(vec![0xff])).is_none());
    }
}

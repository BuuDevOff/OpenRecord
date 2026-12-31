//! The effect a package of the kind `effect` holds (ADR-0455): its entry, a
//! description in JSON, and the WGSL it names. Nothing of it runs here.

use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::Arc;

use openrecord_application::ports::plugin_host::PluginHostError;
use openrecord_domain::plugin::effect::{
    color_of, EffectAction, EffectControl, EffectDescription, EffectError, EffectGrow, EffectHides,
    EffectMoves, EffectPass, EffectPreset, EffectSetting,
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
    moves: Option<Moves>,
    #[serde(default)]
    grow: Option<Grow>,
    #[serde(default)]
    remembers: Option<Remembers>,
    #[serde(default)]
    actions: Vec<Action>,
    #[serde(default)]
    hides: Option<Moves>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BySetting {
    setting: String,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Moves {
    Said(bool),
    By(BySetting),
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Grow {
    Pixels(u32),
    By(BySetting),
}

/// `true` for the last pass, or the place of one.
#[derive(Deserialize)]
#[serde(untagged)]
enum Remembers {
    Said(bool),
    Pass(usize),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Action {
    id: String,
    label: Label,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pass {
    shader: String,
    #[serde(default = "one")]
    shrink: u32,
    #[serde(default)]
    only_when: Option<(String, String)>,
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
    Picture {},
    Shader {},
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
    /// Its shaders in WGSL, by place. That of a file of the user's is
    /// empty: see [`Self::texts`].
    pub shaders: Vec<Arc<str>>,
}

/// What is wrong with the description of an effect, for who writes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectProblem {
    /// The line of the description, from 1, when it is known.
    pub line: Option<usize>,
    /// What is wrong, in English and without a point.
    pub what: String,
}

const BAD_LABEL: &str =
    "a label needs a text in English, `en`, and each is 1 to 64 characters on one line";

/// The line of the field `name` of `text` that comes after `before` others,
/// from 1.
fn line_of(text: &str, name: &str, before: usize) -> Option<usize> {
    let quoted = format!("\"{name}\"");
    let mut fields = text.match_indices(&quoted).filter(|(at, found)| {
        let after = text.get(at + found.len()..).unwrap_or_default();
        after.trim_start().starts_with(':')
    });
    let (at, _) = fields.nth(before)?;
    Some(text.get(..at)?.matches('\n').count() + 1)
}

/// The line of what breaks the rule `error` says, and the words for it.
fn whose(
    effect: &EffectDescription,
    error: EffectError,
    at: impl Fn(&str, usize) -> Option<usize>,
) -> (Option<usize>, String) {
    let field = match error {
        EffectError::BadSettings | EffectError::BadCondition => {
            // The first setting that is wrong with those before it alone.
            let wrong = (1..=effect.settings.len()).find(|&count| {
                let some = EffectDescription {
                    shaders: 1,
                    passes: vec![EffectPass {
                        shader: 0,
                        shrink: 1,
                        only_when: None,
                    }],
                    settings: effect.settings[..count].to_vec(),
                    ..EffectDescription::default()
                };
                some.validate() == Err(error)
            });
            if let Some(count) = wrong {
                let key = &effect.settings[count - 1].key;
                return (
                    at("key", count - 1),
                    format!("the setting `{key}`: {error}"),
                );
            }
            "settings"
        }
        EffectError::BadPasses
        | EffectError::LastPassTooSmall
        | EffectError::BadPassCondition
        | EffectError::BadUserShader => "passes",
        EffectError::BadPresets => "presets",
        EffectError::BadGrow => "grow",
        EffectError::BadMoves => "moves",
        EffectError::BadHides => "hides",
        EffectError::BadMemory => "remembers",
        EffectError::BadActions => "actions",
    };
    (at(field, 0), error.to_string())
}

/// What a shader named `@key` begins with: the file of that setting.
const OF_THE_USER: char = '@';

impl CardEffect {
    /// The effect described by `bytes`, whose shaders `read` gives by their
    /// path in the package. `None` when it breaks a rule.
    pub fn read(bytes: &[u8], read: impl FnMut(&str) -> Option<Vec<u8>>) -> Option<Self> {
        Self::read_or_why(bytes, read).ok()
    }

    /// The same, for who writes it.
    ///
    /// # Errors
    ///
    /// The first rule it breaks, and where.
    pub fn read_or_why(
        bytes: &[u8],
        mut read: impl FnMut(&str) -> Option<Vec<u8>>,
    ) -> Result<Self, EffectProblem> {
        let problem = |line, what: String| EffectProblem { line, what };
        let written: Description = serde_json::from_slice(bytes).map_err(|error| {
            let said = error.to_string();
            // The place is given on its own.
            let what = said.split(" at line ").next().unwrap_or(&said);
            problem(Some(error.line()).filter(|line| *line > 0), what.to_owned())
        })?;
        let text = String::from_utf8_lossy(bytes);
        let at = |field: &str, place: usize| line_of(&text, field, place);
        let mut places: HashMap<String, usize> = HashMap::new();
        let mut shaders = Vec::new();
        let mut passes = Vec::new();
        let mut user_shaders = BTreeMap::new();
        for (number, pass) in written.passes.into_iter().enumerate() {
            let shader = if let Some(&place) = places.get(&pass.shader) {
                place
            } else {
                if let Some(key) = pass.shader.strip_prefix(OF_THE_USER) {
                    user_shaders.insert(shaders.len(), key.to_owned());
                    shaders.push(Arc::from(""));
                } else {
                    let wrong = |what: &str| {
                        let what = format!("the shader `{}` {what}", pass.shader);
                        problem(at("shader", number), what)
                    };
                    let bytes = read(&pass.shader).ok_or_else(|| wrong("is not there"))?;
                    let source = String::from_utf8(bytes);
                    let source = source.map_err(|_| wrong("is not a UTF-8 text"))?;
                    shaders.push(Arc::from(source));
                }
                places.insert(pass.shader, shaders.len() - 1);
                shaders.len() - 1
            };
            passes.push(EffectPass {
                shader,
                shrink: pass.shrink,
                only_when: pass.only_when,
            });
        }
        let actions = written.actions.into_iter().enumerate();
        let actions = actions.map(|(number, action)| {
            let what = format!("the action `{}`: {BAD_LABEL}", action.id);
            Ok(EffectAction {
                label: LocalText::new(action.label)
                    .ok_or_else(|| problem(at("id", number), what))?,
                id: action.id,
            })
        });
        let presets = written.presets.into_iter().enumerate();
        let presets = presets.map(|(number, preset)| {
            let what = format!("a preset: {BAD_LABEL}");
            Ok(EffectPreset {
                label: LocalText::new(preset.label)
                    .ok_or_else(|| problem(at("values", number), what))?,
                values: preset.values,
            })
        });
        let settings = written.settings.into_iter().enumerate();
        let settings = settings.map(|(number, written)| {
            let key = written.key.clone();
            setting(written)
                .map_err(|what| problem(at("key", number), format!("the setting `{key}`: {what}")))
        });
        let description = EffectDescription {
            shaders: shaders.len(),
            user_shaders,
            remembers: match written.remembers {
                None | Some(Remembers::Said(false)) => None,
                Some(Remembers::Said(true)) => passes.len().checked_sub(1),
                Some(Remembers::Pass(pass)) => Some(pass),
            },
            passes,
            settings: settings.collect::<Result<_, _>>()?,
            presets: presets.collect::<Result<_, _>>()?,
            hides: match written.hides {
                None | Some(Moves::Said(false)) => EffectHides::Never,
                Some(Moves::Said(true)) => EffectHides::Always,
                Some(Moves::By(by)) => EffectHides::Setting(by.setting),
            },
            moves: match written.moves {
                None | Some(Moves::Said(false)) => EffectMoves::Never,
                Some(Moves::Said(true)) => EffectMoves::Always,
                Some(Moves::By(by)) => EffectMoves::Setting(by.setting),
            },
            grow: match written.grow {
                None => EffectGrow::default(),
                Some(Grow::Pixels(pixels)) => EffectGrow::Fixed(pixels),
                Some(Grow::By(by)) => EffectGrow::Setting(by.setting),
            },
            actions: actions.collect::<Result<_, _>>()?,
        };
        if let Err(error) = description.validate() {
            let (line, what) = whose(&description, error, at);
            return Err(problem(line, what));
        }
        Ok(Self {
            description,
            shaders,
        })
    }

    /// The WGSL of every shader, by place, those of the user's files given
    /// by `file` for the key of their setting. Each compiles alone, so an
    /// error is that of one file.
    ///
    /// # Errors
    ///
    /// The key of the first setting `file` has no text for.
    pub fn texts(
        &self,
        mut file: impl FnMut(&str) -> Option<Arc<str>>,
    ) -> Result<Vec<Arc<str>>, String> {
        let shaders = self.shaders.iter().enumerate();
        shaders
            .map(
                |(place, text)| match self.description.user_shaders.get(&place) {
                    Some(key) => file(key).ok_or_else(|| key.clone()),
                    None => Ok(Arc::clone(text)),
                },
            )
            .collect()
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

fn setting(written: Setting) -> Result<EffectSetting, &'static str> {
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
            default: color_of(&default).ok_or("its color is not written `#rrggbbaa`")?,
        },
        Control::Toggle { default } => EffectControl::Toggle { default },
        Control::Choice { options, default } => {
            let default = options.iter().position(|option| option.value == default);
            let default = default.ok_or("its first value is not one of its options")?;
            let options = options.into_iter().map(|option| {
                Ok(SettingOption {
                    value: option.value,
                    label: LocalText::new(option.label).ok_or(BAD_LABEL)?,
                })
            });
            EffectControl::Choice {
                options: options.collect::<Result<_, &str>>()?,
                default,
            }
        }
        Control::Picture {} => EffectControl::Picture,
        Control::Shader {} => EffectControl::Shader,
    };
    Ok(EffectSetting {
        key: written.key,
        label: LocalText::new(written.label).ok_or(BAD_LABEL)?,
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

    const HOLD: &str = r#"{
        "passes": [
            {"shader": "@code", "only_when": ["own", "true"]},
            {"shader": "up.wgsl"}
        ],
        "settings": [
            {"key": "own", "label": {"en": "Mine"}, "control": {"type": "toggle", "default": false}},
            {"key": "room", "label": {"en": "Room"},
             "control": {"type": "number", "min": 0, "max": 90, "step": 1, "default": 9}},
            {"key": "code", "label": {"en": "Code"}, "control": {"type": "shader"}},
            {"key": "logo", "label": {"en": "Logo"}, "control": {"type": "picture"}}
        ],
        "grow": {"setting": "room"},
        "moves": {"setting": "own"},
        "hides": {"setting": "own"},
        "remembers": true,
        "actions": [{"id": "hold", "label": {"en": "Hold"}}]
    }"#;

    #[test]
    fn a_shader_room_memory_and_actions_are_read() {
        let effect = CardEffect::read(HOLD.as_bytes(), files).unwrap();
        let description = &effect.description;
        assert_eq!(description.user_shaders, [(0, "code".to_owned())].into());
        assert_eq!(description.remembers, Some(1));
        assert_eq!(description.grow, EffectGrow::Setting("room".into()));
        assert_eq!(description.moves, EffectMoves::Setting("own".into()));
        assert_eq!(description.hides, EffectHides::Setting("own".into()));
        assert_eq!(description.actions[0].id, "hold");
        assert_eq!(effect.texts(|_| None), Err("code".to_owned()));
        let texts = effect.texts(|key| Some(Arc::from(key))).unwrap();
        assert_eq!(
            texts.iter().map(|t| &**t).collect::<Vec<_>>(),
            ["code", "up.wgsl"]
        );

        let read = |from: &str, to: &str| {
            assert!(HOLD.contains(from), "{from}");
            CardEffect::read(HOLD.replace(from, to).as_bytes(), files)
        };
        let remembers = |to: &str| read("\"remembers\": true", to).map(|e| e.description.remembers);
        assert_eq!(remembers("\"remembers\": 0"), Some(Some(0)));
        assert_eq!(remembers("\"remembers\": false"), Some(None));
        assert_eq!(remembers("\"remembers\": 2"), None);
        let grow = read("{\"setting\": \"room\"}", "12").unwrap();
        assert_eq!(grow.description.grow, EffectGrow::Fixed(12));
        for (from, to) in [
            ("@code", "@logo"),
            ("@code", "@none"),
            ("{\"setting\": \"room\"}", "-1"),
            (
                "\"type\": \"picture\"",
                "\"type\": \"picture\", \"more\": 1",
            ),
        ] {
            assert!(read(from, to).is_none(), "{to}");
        }
    }
}

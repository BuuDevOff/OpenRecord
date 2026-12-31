//! The settings of a source and the viewers of the streams, as they cross
//! the pipe (ADR-0450).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

/// A text by language, English at least: `{"en": "Logo", "fr": "Logo"}`.
pub type Label = BTreeMap<String, String>;

/// Most settings a plugin may offer.
pub const MAX_SETTINGS: usize = 16;

/// Most options of one choice.
pub const MAX_OPTIONS: usize = 32;

/// Longest key of a setting, in bytes.
pub const MAX_KEY_BYTES: usize = 32;

/// Longest value of a setting, in bytes.
pub const MAX_VALUE_BYTES: usize = 4096;

/// Longest label, in characters.
pub const MAX_LABEL_CHARS: usize = 64;

/// One option of a choice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    /// What the plugin is given back.
    pub value: String,
    /// What the user reads.
    pub label: Label,
}

/// One setting of a source.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
#[non_exhaustive]
pub enum Setting {
    /// One of several options.
    Choice {
        /// Its key: `a-z`, `0-9`, `-` and `_`.
        key: String,
        /// What the user reads.
        label: Label,
        /// 1 to 32 of them.
        options: Vec<Choice>,
        /// The value of the first one chosen.
        default: String,
    },
    /// `true` or `false`.
    Toggle {
        /// Its key.
        key: String,
        /// What the user reads.
        label: Label,
        /// Whether it is on at first.
        default: bool,
    },
    /// A picture of the user's: its value is a path in the plugin's data
    /// folder, or empty.
    Picture {
        /// Its key.
        key: String,
        /// What the user reads.
        label: Label,
    },
    /// A number on a slider, written in decimal such as `12.5`. Since host
    /// API 0.1.4, as those below.
    Number {
        /// Its key.
        key: String,
        /// What the user reads.
        label: Label,
        /// The smallest.
        min: f64,
        /// The largest.
        max: f64,
        /// From one value to the next.
        step: f64,
        /// The first one.
        default: f64,
        /// Show it only while another one, offered before it, has a value.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        only_when: Option<(String, String)>,
    },
    /// A color, `#rrggbbaa`.
    Color {
        /// Its key.
        key: String,
        /// What the user reads.
        label: Label,
        /// The first one.
        default: String,
        /// As for a number.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        only_when: Option<(String, String)>,
    },
    /// A text on one line.
    Text {
        /// Its key.
        key: String,
        /// What the user reads.
        label: Label,
        /// The first one, which may be empty.
        default: String,
        /// The most characters it has, 1 to 1,024.
        max_chars: u16,
        /// As for a number.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        only_when: Option<(String, String)>,
    },
    /// A file of the user's, copied into the plugin's data folder as a
    /// picture is; 16 MiB at most.
    File {
        /// Its key.
        key: String,
        /// What the user reads.
        label: Label,
        /// The ends of name taken, such as `json`, in lower case, 1 to 8.
        extensions: Vec<String>,
        /// As for a number.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        only_when: Option<(String, String)>,
    },
    /// A sound of the mixer: a source, a bus or a track. Its value is for
    /// `Call::Listen` and means nothing else; empty is the whole mix. Needs
    /// `audio-analysis`.
    Sound {
        /// Its key.
        key: String,
        /// What the user reads.
        label: Label,
    },
}

impl Setting {
    /// Its key, when it keeps the rules a setting has on its own.
    fn sound_key(&self) -> Option<&str> {
        let (key, label, sound) = match self {
            Self::Choice {
                key,
                label,
                options,
                default,
            } => {
                let mut values = BTreeSet::new();
                let sound = (1..=MAX_OPTIONS).contains(&options.len())
                    && options.iter().all(|option| {
                        is_value(&option.value)
                            && is_label(&option.label)
                            && values.insert(option.value.as_str())
                    })
                    && values.contains(default.as_str());
                (key, label, sound)
            }
            Self::Toggle { key, label, .. }
            | Self::Picture { key, label }
            | Self::Sound { key, label } => (key, label, true),
            Self::Number {
                key,
                label,
                min,
                max,
                step,
                default,
                ..
            } => {
                let finite = [min, max, step, default].iter().all(|n| n.is_finite());
                let sound = finite
                    && min < max
                    && *step > 0.0
                    && *step <= max - min
                    && (min..=max).contains(&default);
                (key, label, sound)
            }
            Self::Color {
                key,
                label,
                default,
                ..
            } => (key, label, is_color(default)),
            Self::Text {
                key,
                label,
                default,
                max_chars,
                ..
            } => {
                let sound = (1..=1024).contains(max_chars)
                    && default.chars().count() <= usize::from(*max_chars)
                    && is_value(default);
                (key, label, sound)
            }
            Self::File {
                key,
                label,
                extensions,
                ..
            } => {
                let end = |end: &String| {
                    (1..=16).contains(&end.len())
                        && end
                            .bytes()
                            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
                };
                let sound = (1..=8).contains(&extensions.len()) && extensions.iter().all(end);
                (key, label, sound)
            }
        };
        (sound && is_setting_key(key) && is_label(label)).then_some(key)
    }

    /// The setting this one depends on, and the value it needs.
    #[must_use]
    pub const fn only_when(&self) -> Option<&(String, String)> {
        match self {
            Self::Number { only_when, .. }
            | Self::Color { only_when, .. }
            | Self::Text { only_when, .. }
            | Self::File { only_when, .. } => only_when.as_ref(),
            _ => None,
        }
    }
}

/// Whether a plugin may offer `settings`: at most [`MAX_SETTINGS`], no key
/// twice, labels in English at least, and choices that hold their first value
/// once each. The host refuses the others: a plugin's tests can check its own.
///
/// The host's own rule is `openrecord_domain::plugin::settings`, which the kit
/// does not build; a test of `openrecord-plugins` holds the two together.
#[must_use]
pub fn may_be_offered(settings: &[Setting]) -> bool {
    let mut keys = BTreeSet::new();
    settings.len() <= MAX_SETTINGS
        && settings.iter().all(|setting| {
            let depends = setting
                .only_when()
                .is_none_or(|(key, _)| keys.contains(key.as_str()));
            depends && setting.sound_key().is_some_and(|key| keys.insert(key))
        })
}

fn is_setting_key(key: &str) -> bool {
    let allowed = |byte: u8| {
        byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
    };
    (1..=MAX_KEY_BYTES).contains(&key.len()) && key.bytes().all(allowed)
}

/// Whether a plugin may offer `actions`.
pub(super) fn are_actions(actions: &[super::OfferedAction]) -> bool {
    let mut ids = BTreeSet::new();
    actions.len() <= super::MAX_ACTIONS
        && actions.iter().all(|action| {
            is_setting_key(&action.id) && is_label(&action.label) && ids.insert(action.id.as_str())
        })
}

fn is_color(text: &str) -> bool {
    text.strip_prefix('#')
        .is_some_and(|d| matches!(d.len(), 6 | 8) && d.bytes().all(|b| b.is_ascii_hexdigit()))
}

pub(super) fn is_value(value: &str) -> bool {
    value.len() <= MAX_VALUE_BYTES && !value.chars().any(char::is_control)
}

fn is_label(label: &Label) -> bool {
    label.contains_key("en")
        && label.values().all(|text| {
            !text.trim().is_empty()
                && text.chars().count() <= MAX_LABEL_CHARS
                && !text.chars().any(char::is_control)
        })
}

/// How a platform's stream stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OnAir {
    /// On air: `viewers` is there.
    Live,
    /// Not on air.
    Offline,
    /// On air perhaps, but the number is not known.
    Unknown,
}

/// The viewers of one platform the user streams to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Audience {
    /// The platform: `twitch`, `youtube`, `kick`, `tiktok` and the like.
    pub platform: String,
    /// How its stream stands.
    pub state: OnAir,
    /// How many people watch, when it is [`OnAir::Live`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub viewers: Option<u64>,
}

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
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
            Self::Toggle { key, label, .. } | Self::Picture { key, label } => (key, label, true),
        };
        (sound && is_setting_key(key) && is_label(label)).then_some(key)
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
        && settings
            .iter()
            .all(|setting| setting.sound_key().is_some_and(|key| keys.insert(key)))
}

fn is_setting_key(key: &str) -> bool {
    let allowed = |byte: u8| {
        byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
    };
    (1..=MAX_KEY_BYTES).contains(&key.len()) && key.bytes().all(allowed)
}

fn is_value(value: &str) -> bool {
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

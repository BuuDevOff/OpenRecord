//! What a source plugin lets the user set, for each source that shows it
//! (ADR-0450).

use std::collections::{BTreeMap, BTreeSet};

/// Most settings a plugin may offer.
pub const MAX_SETTINGS: usize = 16;

/// Most options of one choice.
pub const MAX_OPTIONS: usize = 32;

/// Longest key of a setting, in bytes.
pub const MAX_KEY_BYTES: usize = 32;

/// Longest value of a setting, in bytes: the longest path of a picture.
pub const MAX_VALUE_BYTES: usize = 4096;

/// Longest label, in characters.
pub const MAX_LABEL_CHARS: usize = 64;

/// The settings of one source: values by key. A key the plugin does not
/// offer any more is kept and does nothing.
pub type SettingValues = BTreeMap<String, String>;

/// A text in the languages the plugin's author wrote.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LocalText(BTreeMap<String, String>);

impl LocalText {
    /// The text by language (`en`, `fr`). `None` without English, or when
    /// one is empty, too long, or holds a control character.
    #[must_use]
    pub fn new(texts: BTreeMap<String, String>) -> Option<Self> {
        let good = |text: &String| {
            !text.trim().is_empty()
                && text.chars().count() <= MAX_LABEL_CHARS
                && !text.chars().any(char::is_control)
        };
        (texts.contains_key("en") && texts.values().all(good)).then_some(Self(texts))
    }

    /// It in `language`, or in English.
    #[must_use]
    pub fn in_language(&self, language: &str) -> &str {
        let text = self.0.get(language).or_else(|| self.0.get("en"));
        text.map_or("", String::as_str)
    }

    /// Every text, by language.
    #[must_use]
    pub const fn all(&self) -> &BTreeMap<String, String> {
        &self.0
    }
}

/// One option of a choice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingOption {
    /// What the plugin is given.
    pub value: String,
    /// What the user reads.
    pub label: LocalText,
}

/// What a setting holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingKind {
    /// One of these.
    Choice {
        /// The options, in order.
        options: Vec<SettingOption>,
        /// The value of the one chosen at first.
        default: String,
    },
    /// On (`true`) or off (`false`).
    Toggle {
        /// Whether it is on at first.
        default: bool,
    },
    /// A picture of the user's, none at first. The user's choice holds its
    /// path; the plugin is given a copy in its own folder.
    Picture,
}

/// One thing the user can set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceSetting {
    /// What its value is kept under.
    pub key: String,
    /// What the user reads.
    pub label: LocalText,
    /// What it holds.
    pub kind: SettingKind,
}

impl SourceSetting {
    /// The value of this setting in `values`: the user's when it is one the
    /// plugin offers, otherwise the first one.
    #[must_use]
    pub fn value_in(&self, values: &SettingValues) -> String {
        let chosen = values.get(&self.key);
        match &self.kind {
            SettingKind::Choice { options, default } => chosen
                .filter(|chosen| options.iter().any(|option| option.value == **chosen))
                .unwrap_or(default)
                .clone(),
            SettingKind::Toggle { default } => chosen
                .and_then(|chosen| chosen.parse::<bool>().ok())
                .unwrap_or(*default)
                .to_string(),
            SettingKind::Picture => chosen.cloned().unwrap_or_default(),
        }
    }
}

/// Whether `key` may name a setting: ASCII lower-case letters, digits, `-`
/// and `_`.
#[must_use]
pub fn is_setting_key(key: &str) -> bool {
    let allowed = |byte: u8| {
        byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
    };
    (1..=MAX_KEY_BYTES).contains(&key.len()) && key.bytes().all(allowed)
}

/// Whether a plugin may offer `settings`: not too many, no key twice, and
/// choices that hold their first value once each.
#[must_use]
pub fn may_be_offered(settings: &[SourceSetting]) -> bool {
    let mut keys = BTreeSet::new();
    settings.len() <= MAX_SETTINGS
        && settings.iter().all(|setting| {
            let kind = match &setting.kind {
                SettingKind::Choice { options, default } => {
                    let mut values = BTreeSet::new();
                    (1..=MAX_OPTIONS).contains(&options.len())
                        && options.iter().all(|option| {
                            is_setting_value(&option.value) && values.insert(option.value.as_str())
                        })
                        && values.contains(default.as_str())
                }
                SettingKind::Toggle { .. } | SettingKind::Picture => true,
            };
            kind && is_setting_key(&setting.key) && keys.insert(setting.key.as_str())
        })
}

/// Whether `value` may be kept for a setting.
#[must_use]
pub fn is_setting_value(value: &str) -> bool {
    value.len() <= MAX_VALUE_BYTES && !value.chars().any(char::is_control)
}

/// Whether a source may keep `values`.
#[must_use]
pub fn may_be_kept(values: &SettingValues) -> bool {
    values.len() <= MAX_SETTINGS
        && values
            .iter()
            .all(|(key, value)| is_setting_key(key) && is_setting_value(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(english: &str) -> LocalText {
        LocalText::new([("en".into(), english.into())].into()).unwrap()
    }

    fn platform() -> SourceSetting {
        let option = |value: &str| SettingOption {
            value: value.into(),
            label: text(value),
        };
        SourceSetting {
            key: "platform".into(),
            label: text("Platform"),
            kind: SettingKind::Choice {
                options: vec![option("all"), option("twitch")],
                default: "all".into(),
            },
        }
    }

    #[test]
    fn a_text_falls_back_to_english_and_needs_it() {
        let both = LocalText::new(
            [
                ("en".into(), "Platform".into()),
                ("fr".into(), "Plateforme".into()),
            ]
            .into(),
        )
        .unwrap();
        assert_eq!(both.in_language("fr"), "Plateforme");
        assert_eq!(both.in_language("de"), "Platform");
        assert_eq!(LocalText::new([("fr".into(), "Seul".into())].into()), None);
        assert_eq!(LocalText::new([("en".into(), "a\nb".into())].into()), None);
        assert_eq!(LocalText::new([("en".into(), "é".repeat(65))].into()), None);
    }

    #[test]
    fn a_value_the_plugin_does_not_offer_is_the_first_one() {
        let setting = platform();
        let values = |value: &str| SettingValues::from([("platform".into(), value.into())]);
        assert_eq!(setting.value_in(&SettingValues::new()), "all");
        assert_eq!(setting.value_in(&values("twitch")), "twitch");
        assert_eq!(setting.value_in(&values("myspace")), "all");
        let toggle = SourceSetting {
            kind: SettingKind::Toggle { default: true },
            ..setting
        };
        assert_eq!(toggle.value_in(&values("false")), "false");
        assert_eq!(toggle.value_in(&values("maybe")), "true");
    }

    #[test]
    fn settings_that_break_a_rule_are_not_offered() {
        assert!(may_be_offered(&[]));
        assert!(may_be_offered(&[platform()]));
        assert!(!may_be_offered(&[platform(), platform()]), "a key twice");
        let mut broken = platform();
        broken.key = "Platform".into();
        assert!(!may_be_offered(&[broken]));
        let mut broken = platform();
        if let SettingKind::Choice { default, .. } = &mut broken.kind {
            *default = "none".into();
        }
        assert!(!may_be_offered(&[broken]), "a first value not offered");
    }

    #[test]
    fn what_a_source_keeps_is_bounded() {
        assert!(may_be_kept(&SettingValues::from([(
            "logo".into(),
            "C:\\é.png".into()
        )])));
        let long = SettingValues::from([("logo".into(), "a".repeat(MAX_VALUE_BYTES + 1))]);
        assert!(!may_be_kept(&long));
        let many = (0..=MAX_SETTINGS).map(|n| (format!("k{n}"), String::new()));
        assert!(!may_be_kept(&many.collect()));
    }
}

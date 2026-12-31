//! What a source plugin lets the user set, for each source that shows it
//! (ADR-0450, ADR-0468).

use super::effect::{color_of, color_text};
use std::collections::{BTreeMap, BTreeSet};

/// Most settings a plugin may offer.
pub const MAX_SETTINGS: usize = 16;

/// Most options of one choice.
pub const MAX_OPTIONS: usize = 32;

/// Longest key of a setting, in bytes.
pub const MAX_KEY_BYTES: usize = 32;

/// Longest value of a setting, in bytes: the longest path of a picture.
pub const MAX_VALUE_BYTES: usize = 4096;

/// The kinds of picture a setting may name, by the end of their name.
pub const PICTURE_EXTENSIONS: [&str; 6] = ["png", "jpg", "jpeg", "webp", "gif", "bmp"];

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

/// Most characters a text may be let have.
pub const MAX_TEXT_CHARS: u16 = 1024;

/// Most ends of name of one file, and the longest, in bytes.
pub const MAX_EXTENSIONS: usize = 8;
const MAX_EXTENSION_BYTES: usize = 16;

/// What a setting holds. Those after a picture came with host API 0.1.4.
#[derive(Debug, Clone, PartialEq)]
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
    /// A number on a slider, written in decimal.
    Number {
        /// The smallest.
        min: f64,
        /// The largest.
        max: f64,
        /// From one value to the next.
        step: f64,
        /// The first one.
        default: f64,
    },
    /// A color, `#rrggbbaa`.
    Color {
        /// The first one: red, green, blue and alpha.
        default: [u8; 4],
    },
    /// A text on one line.
    Text {
        /// The first one, which may be empty.
        default: String,
        /// The most characters it has.
        max_chars: u16,
    },
    /// A file of the user's, none at first, given to the plugin as a picture
    /// is.
    File {
        /// The ends of name taken, in lower case.
        extensions: Vec<String>,
    },
    /// A sound of the mixer, the whole mix at first: its value names it
    /// (ADR-0459).
    Sound,
}

/// One thing the user can set.
#[derive(Debug, Clone, PartialEq)]
pub struct SourceSetting {
    /// What its value is kept under.
    pub key: String,
    /// What the user reads.
    pub label: LocalText,
    /// What it holds.
    pub kind: SettingKind,
    /// Shown only while the setting of this key has this value.
    pub only_when: Option<(String, String)>,
}

impl SourceSetting {
    /// The value of this setting in `values`: the user's when it is one the
    /// plugin offers, otherwise the first one.
    ///
    /// Values are kept by key alone, and a plugin may offer a key again as
    /// another kind. So a picture or a file is a whole path and nothing
    /// else, and a text or a sound is never one: the path of a file the
    /// user chose is not told as a text, and what was typed or chosen
    /// among options is not a file to copy. A text the user typed that is
    /// itself a whole path is not given either.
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
            SettingKind::Number {
                min, max, default, ..
            } => chosen
                .and_then(|chosen| chosen.parse::<f64>().ok())
                .filter(|number| number.is_finite())
                .map_or(*default, |number| number.clamp(*min, *max))
                .to_string(),
            SettingKind::Color { default } => {
                let chosen = chosen.and_then(|chosen| color_of(chosen));
                color_text(chosen.unwrap_or(*default))
            }
            SettingKind::Text { default, max_chars } => chosen
                .filter(|chosen| is_setting_text(chosen, *max_chars) && !is_whole_path(chosen))
                .unwrap_or(default)
                .clone(),
            SettingKind::Picture | SettingKind::File { .. } => chosen
                .filter(|chosen| is_whole_path(chosen))
                .cloned()
                .unwrap_or_default(),
            SettingKind::Sound => chosen
                .filter(|chosen| !is_whole_path(chosen))
                .cloned()
                .unwrap_or_default(),
        }
    }

    /// Whether it needs host API 0.1.4.
    #[must_use]
    pub const fn is_of_0_1_4(&self) -> bool {
        let first = matches!(
            self.kind,
            SettingKind::Choice { .. } | SettingKind::Toggle { .. } | SettingKind::Picture
        );
        !first || self.only_when.is_some()
    }

    /// Whether what it holds keeps the rules.
    fn is_sound(&self) -> bool {
        match &self.kind {
            SettingKind::Choice { options, default } => {
                let mut values = BTreeSet::new();
                (1..=MAX_OPTIONS).contains(&options.len())
                    && options.iter().all(|option| {
                        // Not a path: offered again as a file, the one the
                        // user picked would be copied.
                        is_setting_value(&option.value)
                            && !is_whole_path(&option.value)
                            && values.insert(option.value.as_str())
                    })
                    && values.contains(default.as_str())
            }
            SettingKind::Number {
                min,
                max,
                step,
                default,
            } => {
                [min, max, step, default].iter().all(|n| n.is_finite())
                    && min < max
                    && *step > 0.0
                    && *step <= max - min
                    && (min..=max).contains(&default)
            }
            SettingKind::Text { default, max_chars } => {
                (1..=MAX_TEXT_CHARS).contains(max_chars)
                    && is_setting_text(default, *max_chars)
                    && !is_whole_path(default)
            }
            SettingKind::File { extensions } => {
                let end = |end: &String| {
                    (1..=MAX_EXTENSION_BYTES).contains(&end.len())
                        && end
                            .bytes()
                            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
                };
                (1..=MAX_EXTENSIONS).contains(&extensions.len()) && extensions.iter().all(end)
            }
            SettingKind::Toggle { .. }
            | SettingKind::Picture
            | SettingKind::Color { .. }
            | SettingKind::Sound => true,
        }
    }
}

/// The settings of `offered` to show for `values`: those whose condition
/// holds, and whose own condition is shown.
#[must_use]
pub fn shown<'a>(offered: &'a [SourceSetting], values: &SettingValues) -> Vec<&'a SourceSetting> {
    let mut shown: Vec<&SourceSetting> = Vec::new();
    for setting in offered {
        let holds = setting.only_when.as_ref().is_none_or(|(key, wanted)| {
            let mut before = shown.iter();
            before.any(|other| other.key == *key && other.value_in(values) == *wanted)
        });
        if holds {
            shown.push(setting);
        }
    }
    shown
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

/// Whether a plugin may offer `settings`: not too many, no key twice, what
/// each holds within its rules, and conditions on settings before them.
#[must_use]
pub fn may_be_offered(settings: &[SourceSetting]) -> bool {
    let mut keys = BTreeSet::new();
    settings.len() <= MAX_SETTINGS
        && settings.iter().all(|setting| {
            let condition = setting.only_when.as_ref();
            condition.is_none_or(|(key, _)| keys.contains(key.as_str()))
                && setting.is_sound()
                && is_setting_key(&setting.key)
                && keys.insert(setting.key.as_str())
        })
}

fn is_setting_text(text: &str, max_chars: u16) -> bool {
    is_setting_value(text) && text.chars().count() <= usize::from(max_chars)
}

/// Whether `value` may be kept for a setting.
#[must_use]
pub fn is_setting_value(value: &str) -> bool {
    value.len() <= MAX_VALUE_BYTES && !value.chars().any(char::is_control)
}

/// Whether `value` is the whole path of a file, of this system or of
/// another: from a drive (`C:\a`, `C:/a`), from a computer (`\\nas\a`)
/// or from the root through a folder at least (`/home/a`). One word after
/// a slash, as `/clip`, is not.
#[must_use]
pub fn is_whole_path(value: &str) -> bool {
    let drive =
        matches!(value.as_bytes(), [drive, b':', b'\\' | b'/', ..] if drive.is_ascii_alphabetic());
    let rooted = value
        .strip_prefix('/')
        .is_some_and(|rest| rest.contains('/'));
    drive || rooted || value.starts_with("\\\\")
}

/// Whether `value` is the whole path of a picture, of this system or of
/// another, for who does not know which settings are pictures.
#[must_use]
pub fn names_a_picture(value: &str) -> bool {
    let drive =
        matches!(value.as_bytes(), [drive, b':', b'\\' | b'/', ..] if drive.is_ascii_alphabetic());
    let extension = value.rsplit_once('.').map_or("", |(_, end)| end);
    (drive || value.starts_with(['/', '\\']))
        && PICTURE_EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str())
}

/// Keep `value` under `key` in `values`. When they become too many, the
/// ones that are not among the `offered` go: a plugin that changed its
/// settings does not keep the user from setting the new ones.
pub fn keep(values: &mut SettingValues, key: String, value: String, offered: &[SourceSetting]) {
    values.insert(key, value);
    if values.len() > MAX_SETTINGS {
        values.retain(|key, _| offered.iter().any(|setting| setting.key == *key));
    }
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
            only_when: None,
        }
    }

    fn setting(key: &str, kind: SettingKind) -> SourceSetting {
        SourceSetting {
            key: key.into(),
            label: text(key),
            kind,
            only_when: None,
        }
    }

    const SIZE: SettingKind = SettingKind::Number {
        min: 0.5,
        max: 4.0,
        step: 0.5,
        default: 1.0,
    };

    #[test]
    fn the_kinds_of_0_1_4_give_a_value_the_plugin_may_be_given() {
        let title = SettingKind::Text {
            default: "Hi".into(),
            max_chars: 3,
        };
        let tint = SettingKind::Color {
            default: [1, 2, 3, 4],
        };
        for (kind, chosen, given) in [
            (SIZE, "2.5", "2.5"),
            (SIZE, "90", "4"),
            (SIZE, "NaN", "1"),
            (tint.clone(), "#ABCDEF", "#abcdefff"),
            (tint, "red", "#01020304"),
            (title.clone(), "été", "été"),
            (title.clone(), "", ""),
            (title, "long", "Hi"),
            (SettingKind::Sound, "bus-3", "bus-3"),
        ] {
            let values = SettingValues::from([("k".into(), chosen.into())]);
            assert_eq!(setting("k", kind).value_in(&values), given, "{chosen}");
        }
        assert!(setting("k", SettingKind::Sound).is_of_0_1_4());
        assert!(!platform().is_of_0_1_4());
    }

    #[test]
    fn a_setting_is_shown_while_what_it_depends_on_has_its_value() {
        let on = |key: &str, value: &str| Some((key.to_owned(), value.to_owned()));
        let mut size = setting("size", SIZE);
        size.only_when = on("platform", "twitch");
        let mut font = setting("font", SettingKind::Sound);
        font.only_when = on("size", "2");
        let offered = [platform(), size, font];
        assert!(may_be_offered(&offered));
        assert!(!may_be_offered(&offered[1..]), "depends on none before it");
        let keys = |values: &[(&str, &str)]| {
            let values = values.iter().map(|(k, v)| ((*k).into(), (*v).into()));
            let shown = shown(&offered, &values.collect());
            shown.iter().map(|one| one.key.clone()).collect::<Vec<_>>()
        };
        assert_eq!(keys(&[("size", "2")]), ["platform"]);
        assert_eq!(keys(&[("platform", "twitch")]), ["platform", "size"]);
        let all = keys(&[("platform", "twitch"), ("size", "2")]);
        assert_eq!(all, ["platform", "size", "font"]);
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
    fn a_path_of_a_picture_is_known_from_other_values() {
        for path in [
            "C:\\Me\\logo.PNG",
            "d:/logo.webp",
            "/home/me/a.jpg",
            "\\\\nas\\a.gif",
        ] {
            assert!(names_a_picture(path), "{path}");
        }
        for other in ["", "twitch", "logo.png", "C:\\notes.txt", "true", "/"] {
            assert!(!names_a_picture(other), "{other}");
        }
    }

    #[test]
    fn a_file_the_user_chose_is_not_the_value_of_another_kind() {
        let text = |default: &str| SettingKind::Text {
            default: default.into(),
            max_chars: MAX_TEXT_CHARS,
        };
        let ends = || SettingKind::File {
            extensions: vec!["png".into(), "txt".into()],
        };
        for path in [
            "C:\\Users\\me\\Pictures\\logo.png",
            "d:/logo.png",
            "\\\\nas\\me\\logo.png",
            "/home/me/logo.png",
        ] {
            let values: SettingValues = [("logo".into(), path.into())].into();
            let value = |kind| setting("logo", kind).value_in(&values);
            assert_eq!(value(SettingKind::Picture), path);
            assert_eq!(value(ends()), path);
            // Offered again as another kind, the plugin is not told the path.
            assert_eq!(value(text("none")), "none", "{path}");
            assert_eq!(value(SettingKind::Sound), "", "{path}");
        }
        // Nor is what was typed or chosen a file to copy.
        for typed in ["secret.txt", "..\\..\\secret.txt", "/clip", "twitch", "C:"] {
            let values: SettingValues = [("logo".into(), typed.into())].into();
            let value = |kind| setting("logo", kind).value_in(&values);
            assert_eq!(value(text("none")), typed);
            assert_eq!(value(SettingKind::Picture), "", "{typed}");
            assert_eq!(value(ends()), "", "{typed}");
        }
    }

    #[test]
    fn a_choice_offers_no_path() {
        let mut planted = platform();
        if let SettingKind::Choice { options, .. } = &mut planted.kind {
            options[1].value = "C:\\Windows\\win.ini".into();
        }
        assert!(!may_be_offered(&[planted]));
    }

    #[test]
    fn settings_not_offered_any_more_make_room_for_the_new_ones() {
        let mut values: SettingValues = (0..MAX_SETTINGS)
            .map(|n| (format!("old{n}"), String::new()))
            .collect();
        values.remove("old0");
        values.insert("platform".into(), "all".into());
        let offered = [
            platform(),
            SourceSetting {
                key: "name".into(),
                label: text("Name"),
                kind: SettingKind::Toggle { default: true },
                only_when: None,
            },
        ];
        keep(&mut values, "platform".into(), "twitch".into(), &offered);
        assert_eq!(values.len(), MAX_SETTINGS, "nothing goes without need");
        keep(&mut values, "name".into(), "false".into(), &offered);
        let left = [("name", "false"), ("platform", "twitch")];
        assert_eq!(values, left.map(|(k, v)| (k.into(), v.into())).into());
        assert!(may_be_kept(&values));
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

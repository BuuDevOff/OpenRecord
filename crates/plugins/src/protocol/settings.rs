//! The settings of a source and the viewers of the streams, as they cross
//! the pipe (ADR-0450).

use std::collections::BTreeMap;

use openrecord_application::ports::viewers::{PlatformViewers, Viewers};
use openrecord_domain::plugin::settings::{
    may_be_offered, LocalText, SettingKind, SettingOption, SourceSetting,
};
use serde::{Deserialize, Serialize};

/// A text by language, English at least: `{"en": "Logo", "fr": "Logo"}`.
pub type Label = BTreeMap<String, String>;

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
    fn read(self) -> Option<SourceSetting> {
        let (key, label, kind) = match self {
            Self::Choice {
                key,
                label,
                options,
                default,
            } => {
                let options = options.into_iter().map(|option| {
                    Some(SettingOption {
                        value: option.value,
                        label: LocalText::new(option.label)?,
                    })
                });
                let options = options.collect::<Option<_>>()?;
                (key, label, SettingKind::Choice { options, default })
            }
            Self::Toggle {
                key,
                label,
                default,
            } => (key, label, SettingKind::Toggle { default }),
            Self::Picture { key, label } => (key, label, SettingKind::Picture),
        };
        Some(SourceSetting {
            key,
            label: LocalText::new(label)?,
            kind,
        })
    }
}

/// `settings` checked; `None` when one breaks a rule.
#[must_use]
pub fn read_settings(settings: &[Setting]) -> Option<Vec<SourceSetting>> {
    let read = settings.iter().cloned().map(Setting::read);
    let read: Vec<SourceSetting> = read.collect::<Option<_>>()?;
    may_be_offered(&read).then_some(read)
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

impl From<&PlatformViewers> for Audience {
    fn from(of: &PlatformViewers) -> Self {
        let (state, viewers) = match of.viewers {
            Viewers::Live(count) => (OnAir::Live, Some(count)),
            Viewers::Offline => (OnAir::Offline, None),
            Viewers::Unknown => (OnAir::Unknown, None),
        };
        Self {
            platform: of.platform.as_str().to_owned(),
            state,
            viewers,
        }
    }
}

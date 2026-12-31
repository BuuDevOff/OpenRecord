//! The settings of a source and the viewers of the streams: the kit's
//! ([`openrecord_plugin_kit::protocol::settings`]), and what they are in the
//! domain (ADR-0450, ADR-0468).

use openrecord_application::ports::viewers::{PlatformViewers, Viewers};
use openrecord_domain::plugin::effect::color_of;
use openrecord_domain::plugin::settings::{
    may_be_offered, LocalText, SettingKind, SettingOption, SourceSetting,
};

pub use openrecord_plugin_kit::protocol::settings::{Audience, Choice, Label, OnAir, Setting};

fn read(setting: Setting) -> Option<SourceSetting> {
    let only_when = setting.only_when().cloned();
    let (key, label, kind) = match setting {
        Setting::Choice {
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
        Setting::Toggle {
            key,
            label,
            default,
        } => (key, label, SettingKind::Toggle { default }),
        Setting::Picture { key, label } => (key, label, SettingKind::Picture),
        Setting::Number {
            key,
            label,
            min,
            max,
            step,
            default,
            ..
        } => {
            let kind = SettingKind::Number {
                min,
                max,
                step,
                default,
            };
            (key, label, kind)
        }
        Setting::Color {
            key,
            label,
            default,
            ..
        } => {
            let default = color_of(&default)?;
            (key, label, SettingKind::Color { default })
        }
        Setting::Text {
            key,
            label,
            default,
            max_chars,
            ..
        } => (key, label, SettingKind::Text { default, max_chars }),
        Setting::File {
            key,
            label,
            extensions,
            ..
        } => (key, label, SettingKind::File { extensions }),
        Setting::Sound { key, label } => (key, label, SettingKind::Sound),
        // A kind the host does not know yet.
        _ => return None,
    };
    Some(SourceSetting {
        key,
        label: LocalText::new(label)?,
        kind,
        only_when,
    })
}

/// `settings` checked; `None` when one breaks a rule.
#[must_use]
pub fn read_settings(settings: &[Setting]) -> Option<Vec<SourceSetting>> {
    let read = settings.iter().cloned().map(read);
    let read: Vec<SourceSetting> = read.collect::<Option<_>>()?;
    may_be_offered(&read).then_some(read)
}

/// The viewers of a platform, as a plugin is told them.
pub(crate) fn audience(of: &PlatformViewers) -> Audience {
    let (state, viewers) = match of.viewers {
        Viewers::Live(count) => (OnAir::Live, Some(count)),
        Viewers::Offline => (OnAir::Offline, None),
        Viewers::Unknown => (OnAir::Unknown, None),
    };
    Audience {
        platform: of.platform.as_str().to_owned(),
        state,
        viewers,
    }
}

#[cfg(test)]
#[path = "setting_kinds_tests.rs"]
mod tests;

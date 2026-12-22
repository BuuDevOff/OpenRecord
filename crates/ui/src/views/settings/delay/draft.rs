//! The delay being edited on the Instant Delay page, apart from GPUI:
//! the last delay the fields agreed on and what is wrong with a field
//! that does not read as one, the catalog sentence of each refusal, and
//! a delay written in the unit the user prefers.

use openrecord_application::ports::preferences::PresetError;
use openrecord_domain::stream::delay::{DelayError, DelayUnit, StreamDelay};

use crate::locale::{fill, Key, Language};

/// One of the two entry fields, each reading its own unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EntryField {
    /// Whole seconds.
    Seconds,
    /// Minutes and seconds, `MM:SS`.
    MinutesSeconds,
}

impl EntryField {
    /// Both fields, in the order the page draws them.
    pub(super) const ALL: [Self; 2] = [Self::Seconds, Self::MinutesSeconds];

    /// The unit the field reads.
    pub(super) fn unit(self) -> DelayUnit {
        match self {
            Self::Seconds => DelayUnit::Seconds,
            Self::MinutesSeconds => DelayUnit::MinutesSeconds,
        }
    }

    /// The other field.
    pub(super) fn other(self) -> Self {
        match self {
            Self::Seconds => Self::MinutesSeconds,
            Self::MinutesSeconds => Self::Seconds,
        }
    }

    /// The field's label, also its accessible name.
    pub(super) fn label(self) -> Key {
        match self {
            Self::Seconds => Key::DelaySecondsLabel,
            Self::MinutesSeconds => Key::DelayMinutesLabel,
        }
    }

    /// The line under the field while it reads.
    pub(super) fn help(self) -> Key {
        match self {
            Self::Seconds => Key::DelaySecondsHelp,
            Self::MinutesSeconds => Key::DelayMinutesHelp,
        }
    }
}

/// The delay being edited: the last value both fields agreed on, and the
/// field that holds text that is not a delay, with why.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct DelayDraft {
    value: StreamDelay,
    problem: Option<(EntryField, DelayError)>,
}

impl DelayDraft {
    /// A draft of `value`, both fields agreeing.
    pub(super) fn new(value: StreamDelay) -> Self {
        Self {
            value,
            problem: None,
        }
    }

    /// The last delay the fields agreed on.
    pub(super) fn value(self) -> StreamDelay {
        self.value
    }

    /// The field that does not read as a delay, and why.
    pub(super) fn problem(self) -> Option<(EntryField, DelayError)> {
        self.problem
    }

    /// Whether both fields read as [`Self::value`].
    pub(super) fn is_valid(self) -> bool {
        self.problem.is_none()
    }

    /// `field` now holds `text`, typed. When it reads as a delay (spaces
    /// around it forgiven), that is the new value and the result is the
    /// text the other field takes; otherwise the value stays and the
    /// field is marked with why.
    pub(super) fn typed(&mut self, field: EntryField, text: &str) -> Option<String> {
        match field.unit().parse(text.trim()) {
            Ok(value) => {
                self.value = value;
                self.problem = None;
                Some(field.other().unit().format(value))
            }
            Err(error) => {
                self.problem = Some((field, error));
                None
            }
        }
    }

    /// `value` set from a slider, a step or a preset: both fields take
    /// it.
    pub(super) fn set(&mut self, value: StreamDelay) {
        self.value = value;
        self.problem = None;
    }
}

/// The sentence of `error`, the domain's message (17.1b) as the catalog
/// writes it in each language.
pub(super) fn error_key(error: DelayError) -> Key {
    match error {
        DelayError::Empty => Key::DelayErrorEmpty,
        DelayError::Negative => Key::DelayErrorNegative,
        DelayError::Fraction => Key::DelayErrorFraction,
        DelayError::AboveMaximum => Key::DelayErrorAboveMaximum,
        DelayError::SecondsField => Key::DelayErrorSecondsField,
        DelayError::Invalid => Key::DelayErrorInvalid,
    }
}

/// The sentence of a refused preset.
pub(super) fn preset_error_key(error: PresetError) -> Key {
    match error {
        PresetError::NameEmpty => Key::DelayPresetNameEmpty,
        PresetError::NameTooLong => Key::DelayPresetNameTooLong,
        PresetError::NameControl => Key::DelayPresetNameControl,
        PresetError::NameTaken => Key::DelayPresetNameTaken,
        PresetError::Full => Key::DelayPresetFull,
        PresetError::Missing => Key::DelayPresetMissing,
        PresetError::KeysInvalid => Key::DelayPresetKeysInvalid,
        PresetError::KeysTaken => Key::DelayPresetKeysTaken,
    }
}

/// `delay` as the page shows it in `unit`: `90 s` or `01:30`.
pub(super) fn shown(delay: StreamDelay, unit: DelayUnit, language: Language) -> String {
    match unit {
        DelayUnit::Seconds => fill(
            Key::DelaySecondsValue,
            language,
            &[("seconds", &delay.seconds_text())],
        ),
        DelayUnit::MinutesSeconds => delay.minutes_seconds_text(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::locale::text;

    fn delay(seconds: u32) -> StreamDelay {
        StreamDelay::from_seconds(seconds).unwrap()
    }

    #[test]
    fn typing_in_one_field_gives_the_other_its_text() {
        let mut draft = DelayDraft::new(StreamDelay::OFF);
        assert_eq!(
            draft.typed(EntryField::Seconds, "90"),
            Some("01:30".to_owned())
        );
        assert_eq!(draft.value(), delay(90));
        assert_eq!(
            draft.typed(EntryField::MinutesSeconds, " 20:00 "),
            Some("1200".to_owned())
        );
        assert_eq!(draft.value(), StreamDelay::MAX);
        // Leading zeros read; the other field takes the canonical form.
        assert_eq!(
            draft.typed(EntryField::Seconds, "015"),
            Some("00:15".to_owned())
        );
        assert_eq!(
            draft.typed(EntryField::MinutesSeconds, "1:30"),
            Some("90".to_owned())
        );
        assert!(draft.is_valid());
    }

    #[test]
    fn a_partial_or_wrong_entry_keeps_the_last_value_and_says_why() {
        let mut draft = DelayDraft::new(delay(90));
        let cases = [
            (EntryField::Seconds, "", DelayError::Empty),
            (EntryField::Seconds, "-5", DelayError::Negative),
            (EntryField::Seconds, "1.5", DelayError::Fraction),
            (EntryField::Seconds, "1201", DelayError::AboveMaximum),
            (EntryField::Seconds, "99999999999", DelayError::AboveMaximum),
            (EntryField::Seconds, "1:30", DelayError::Invalid),
            (
                EntryField::MinutesSeconds,
                "20:01",
                DelayError::AboveMaximum,
            ),
            (EntryField::MinutesSeconds, "1:60", DelayError::SecondsField),
            (EntryField::MinutesSeconds, "1:3", DelayError::Invalid),
            (EntryField::MinutesSeconds, "90", DelayError::Invalid),
        ];
        for (field, typed, error) in cases {
            assert_eq!(draft.typed(field, typed), None, "{typed}");
            assert_eq!(draft.problem(), Some((field, error)), "{typed}");
            assert_eq!(draft.value(), delay(90), "{typed}");
            assert!(!draft.is_valid());
        }
        draft.set(delay(30));
        assert!(draft.is_valid());
        assert_eq!(draft.value(), delay(30));
    }

    #[test]
    fn each_refusal_says_the_domain_message_as_a_sentence() {
        let errors = [
            DelayError::Empty,
            DelayError::Negative,
            DelayError::Fraction,
            DelayError::AboveMaximum,
            DelayError::SecondsField,
            DelayError::Invalid,
        ];
        for error in errors {
            let message = error.to_string();
            let mut sentence = message[..1].to_uppercase();
            sentence.push_str(&message[1..]);
            sentence.push('.');
            assert_eq!(text(error_key(error), Language::English), sentence);
            let french = text(error_key(error), Language::French);
            assert!(french.ends_with('.'), "{french}");
        }
    }

    #[test]
    fn a_delay_is_shown_in_the_preferred_unit() {
        assert_eq!(
            shown(delay(90), DelayUnit::Seconds, Language::English),
            "90 s"
        );
        assert_eq!(
            shown(delay(90), DelayUnit::Seconds, Language::French),
            "90\u{a0}s"
        );
        assert_eq!(
            shown(delay(90), DelayUnit::MinutesSeconds, Language::French),
            "01:30"
        );
        assert_eq!(
            shown(
                StreamDelay::MAX,
                DelayUnit::MinutesSeconds,
                Language::English
            ),
            "20:00"
        );
    }

    #[test]
    fn every_preset_refusal_has_its_own_sentence() {
        let errors = [
            PresetError::NameEmpty,
            PresetError::NameTooLong,
            PresetError::NameControl,
            PresetError::NameTaken,
            PresetError::Full,
            PresetError::Missing,
        ];
        let keys: std::collections::HashSet<Key> =
            errors.into_iter().map(preset_error_key).collect();
        assert_eq!(keys.len(), errors.len());
    }
}

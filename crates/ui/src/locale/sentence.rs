//! A sentence a view keeps between frames (ADR-0294): the key and the
//! values of its slots, worded when it is drawn. What a page said a while
//! ago so follows a change of language at once, as the rest of the page
//! does.

use super::{fill, shortcut_label_in, Key, Language, Reason};

/// What fills a slot of a [`Sentence`].
#[derive(Debug, Clone, PartialEq, Eq)]
enum Value {
    /// The same in every language: a name, a number.
    Written(String),
    /// Another sentence, or a name of the catalog.
    Said(Sentence),
    /// The keys of a shortcut, in GPUI syntax.
    Shortcut(String),
    /// Why a service failed.
    Reason(Reason),
    /// The same without its full stop.
    Clause(Reason),
}

/// A string of the catalog with what fills its slots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Sentence {
    key: Key,
    values: Vec<(&'static str, Value)>,
}

impl From<Key> for Sentence {
    fn from(key: Key) -> Self {
        Self::new(key)
    }
}

impl Sentence {
    /// The string of `key`, its slots still empty.
    pub(crate) fn new(key: Key) -> Self {
        Self {
            key,
            values: Vec::new(),
        }
    }

    /// The same, with `value` in the slot `name`, as it is written in
    /// every language.
    #[must_use]
    pub(crate) fn with(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.values.push((name, Value::Written(value.into())));
        self
    }

    /// The same, with `said` in the slot `name`, worded in the language
    /// the sentence is.
    #[must_use]
    pub(crate) fn with_said(mut self, name: &'static str, said: impl Into<Sentence>) -> Self {
        self.values.push((name, Value::Said(said.into())));
        self
    }

    /// The same, with the shortcut `keys` (GPUI syntax) in the slot
    /// `name`, its keys named in the language the sentence is.
    #[must_use]
    pub(crate) fn with_shortcut(mut self, name: &'static str, keys: &str) -> Self {
        self.values.push((name, Value::Shortcut(keys.to_owned())));
        self
    }

    /// The same, with `reason` in the slot `name`.
    #[must_use]
    pub(crate) fn with_reason(mut self, name: &'static str, reason: impl Into<Reason>) -> Self {
        self.values.push((name, Value::Reason(reason.into())));
        self
    }

    /// The same, with `reason` in the slot `name` of a sentence that goes
    /// on after it or closes with its own full stop: the reason's own is
    /// left out.
    #[must_use]
    pub(crate) fn with_clause(mut self, name: &'static str, reason: impl Into<Reason>) -> Self {
        self.values.push((name, Value::Clause(reason.into())));
        self
    }

    /// The sentence in `language`.
    pub(crate) fn said_in(&self, language: Language) -> String {
        let values: Vec<(&str, String)> = self
            .values
            .iter()
            .map(|(name, value)| {
                let value = match value {
                    Value::Written(text) => text.clone(),
                    Value::Said(sentence) => sentence.said_in(language),
                    Value::Shortcut(keys) => shortcut_label_in(keys, language),
                    Value::Reason(reason) => reason.said_in(language),
                    Value::Clause(reason) => {
                        reason.said_in(language).trim_end_matches('.').to_owned()
                    }
                };
                (*name, value)
            })
            .collect();
        let slots: Vec<(&str, &str)> = values
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        fill(self.key, language, &slots)
    }

    /// The sentence in the language of the moment.
    pub(crate) fn said(&self) -> String {
        self.said_in(super::current())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kept_sentence_is_worded_again_in_another_language() {
        let kept = Sentence::new(Key::RailNotSaved).with_said("reason", Key::RailRefusedNothing);
        assert_eq!(
            kept.said_in(Language::English),
            "Scenes not saved: Nothing is selected.. Your next change retries."
        );
        assert_eq!(
            kept.said_in(Language::French),
            "Scènes non enregistrées\u{a0}: Rien n’est sélectionné.. Votre prochaine \
             modification réessaiera."
        );
        let keys = Sentence::new(Key::RailUndoEdit).with_shortcut("edit", "ctrl-shift-z");
        assert_eq!(keys.said_in(Language::English), "Undo Ctrl+Shift+Z");
        assert_eq!(keys.said_in(Language::French), "Annuler Ctrl+Maj+Z");
        let name = Sentence::new(Key::RailLockName).with("name", "Cam");
        assert_eq!(name.said(), "Lock Cam");
    }
}

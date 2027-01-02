//! Words that follow a number, in one place for every language.
//!
//! A text of the catalog may hold a plural group, `{count:file|files}`:
//! the slot of the same sentence that holds the number, then the forms of
//! the language, in the order of [`Language::plural_forms`]. [`worded`]
//! writes the form that goes with the value of the slot, and the number
//! itself stays a slot of its own. A view so gives a count and knows
//! nothing of the forms: Russian has three where English has two.
//!
//! The sentences that come as a key for one thing and a key for several
//! stay as they are: the first is said for exactly one, and the second,
//! where a language needs it, holds a group.

use std::borrow::Cow;

use super::Language;

/// Which form of a word goes with a number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    /// One thing.
    One,
    /// A few things, in a language that tells them from many.
    Few,
    /// Any other number.
    Many,
}

/// How a language counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PluralRule {
    /// One form for exactly 1, one for the others.
    OneOrMore,
    /// One form below 2, as in French: 0, 1 and 1.5 take the singular.
    UnderTwo,
    /// One for 1, 21 and 101, few for 2 to 4, 22 to 24 and a number with
    /// decimals, many for the others, 11 to 14 included.
    Slavic,
}

impl PluralRule {
    /// How many forms a group has.
    pub(super) const fn forms(self) -> usize {
        match self {
            Self::OneOrMore | Self::UnderTwo => 2,
            Self::Slavic => 3,
        }
    }

    /// The form that goes with `value`, a number as it is shown, its
    /// decimals after a point or a comma. What is not a number counts as
    /// many.
    fn form(self, value: &str) -> Form {
        let value = value.trim();
        let (whole, decimals) = match value.split_once(['.', ',']) {
            Some((whole, decimals)) => (whole, Some(decimals)),
            None => (value, None),
        };
        let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
        if !digits(whole) || !decimals.is_none_or(digits) {
            return Form::Many;
        }
        // The last two digits decide, however long the number is.
        let last_two = whole
            .bytes()
            .rev()
            .take(2)
            .zip([1, 10])
            .map(|(digit, place)| u32::from(digit - b'0') * place)
            .sum::<u32>();
        let number = whole.trim_start_matches('0');
        match self {
            Self::OneOrMore if number == "1" && decimals.is_none() => Form::One,
            Self::UnderTwo if number.is_empty() || number == "1" => Form::One,
            Self::OneOrMore | Self::UnderTwo => Form::Many,
            Self::Slavic if decimals.is_some() => Form::Few,
            Self::Slavic => match (last_two / 10, last_two % 10) {
                (1, _) => Form::Many,
                (_, 1) => Form::One,
                (_, 2..=4) => Form::Few,
                _ => Form::Many,
            },
        }
    }

    /// Where `form` is among the forms of a group.
    const fn place(self, form: Form) -> usize {
        match form {
            Form::One => 0,
            Form::Few => 1,
            Form::Many => self.forms() - 1,
        }
    }
}

/// A plural group of a text.
struct Group<'a> {
    /// The text before it.
    before: &'a str,
    /// The slot that holds the number.
    slot: &'a str,
    /// The forms, between bars.
    forms: &'a str,
    /// The text after it.
    after: &'a str,
}

/// The first plural group of `text`.
fn first_group(text: &str) -> Option<Group<'_>> {
    let mut from = 0;
    while let Some(open) = text[from..].find('{').map(|at| from + at) {
        let close = open + text[open..].find('}')?;
        if let Some((slot, forms)) = text[open + 1..close].split_once(':') {
            return Some(Group {
                before: &text[..open],
                slot,
                forms,
                after: &text[close + 1..],
            });
        }
        from = close + 1;
    }
    None
}

/// `text`, a template of the catalog in `language`, with the form that
/// goes with the value in `slots` in place of each plural group. A text
/// without one, nearly all of them, is given back as it is.
pub(super) fn worded<'a>(
    text: &'a str,
    language: Language,
    slots: &[(&str, &str)],
) -> Cow<'a, str> {
    let Some(mut group) = first_group(text) else {
        return Cow::Borrowed(text);
    };
    let rule = language.plural_rule();
    let mut out = String::with_capacity(text.len());
    loop {
        let value = slots
            .iter()
            .find(|(name, _)| *name == group.slot)
            .map_or("", |(_, value)| *value);
        let place = rule.place(rule.form(value));
        out.push_str(group.before);
        out.push_str(group.forms.split('|').nth(place).unwrap_or_default());
        match first_group(group.after) {
            Some(next) => group = next,
            None => {
                out.push_str(group.after);
                return Cow::Owned(out);
            }
        }
    }
}

/// The plural groups of `text`: the slot of each and its forms.
#[cfg(test)]
pub(super) fn groups(text: &str) -> Vec<(&str, Vec<&str>)> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(group) = first_group(rest) {
        found.push((group.slot, group.forms.split('|').collect()));
        rest = group.after;
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slavic_language_has_three_forms_and_the_teens_apart() {
        let form = |value| PluralRule::Slavic.form(value);
        for one in ["1", "21", "101", "1001"] {
            assert_eq!(form(one), Form::One, "{one}");
        }
        for few in ["2", "3", "4", "22", "104", "1.5", "1,5", "21,5"] {
            assert_eq!(form(few), Form::Few, "{few}");
        }
        for many in ["0", "5", "11", "12", "14", "20", "25", "111", "112", "x", ""] {
            assert_eq!(form(many), Form::Many, "{many}");
        }
    }

    #[test]
    fn two_forms_are_told_apart_as_the_language_does() {
        let form = |value| PluralRule::OneOrMore.form(value);
        assert_eq!(form("1"), Form::One);
        for many in ["0", "2", "11", "21", "1.5", "12 s"] {
            assert_eq!(form(many), Form::Many, "{many}");
        }
        for one in ["0", "1", "1,5"] {
            assert_eq!(PluralRule::UnderTwo.form(one), Form::One, "{one}");
        }
        assert_eq!(PluralRule::UnderTwo.form("2"), Form::Many);
    }

    #[test]
    fn a_group_takes_the_form_of_its_number() {
        let said = |count| {
            worded(
                "{count} {count:file|files} in {folder}{count:!|.}",
                Language::English,
                &[("folder", "a"), ("count", count)],
            )
            .into_owned()
        };
        assert_eq!(said("1"), "{count} file in {folder}!");
        assert_eq!(said("5"), "{count} files in {folder}.");
    }

    #[test]
    fn a_text_without_a_group_is_not_copied() {
        let plain = worded("{count} s", Language::English, &[("count", "1")]);
        assert!(matches!(plain, Cow::Borrowed("{count} s")));
    }
}

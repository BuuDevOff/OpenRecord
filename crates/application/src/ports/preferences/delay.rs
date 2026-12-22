//! The Instant Delay settings kept with the preferences (`TASK.md`
//! 17.10b, 17.10c, 17.10e; ADR-0225): the target delay, the unit delays
//! are shown in, the user's own presets, each with the shortcut that
//! applies it if any, and whether a large drop in protection asks first.
//!
//! Every delay here is a [`StreamDelay`], so it is a whole number of
//! seconds from 0 to 1200 by construction; the storage adapter reads a
//! stored number through [`StreamDelay::from_seconds`] and refuses the
//! file otherwise. The settings are kept while no Instant Delay
//! controller runs yet (17.5): they say what the user chose, not what
//! the stream does.

use openrecord_domain::stream::delay::{DelayUnit, StreamDelay};

use super::is_valid_hotkey_keys;

/// The most presets the user may keep.
pub const MAX_DELAY_PRESETS: usize = 16;
/// The longest preset name, in characters.
pub const MAX_PRESET_NAME_CHARS: usize = 32;
/// The smallest lowering that may count as a large drop, in seconds: a
/// few seconds less never asks.
pub const LARGE_DROP_MIN_SECONDS: u32 = 10;
/// A lowering by this many seconds or more is a large drop whatever the
/// share of the delay it takes away.
pub const LARGE_DROP_SECONDS: u32 = 300;

/// Whether going from `from` to `to` is a large drop in protection
/// (spec § 6.3, § 12): the delay lowered by at least
/// [`LARGE_DROP_MIN_SECONDS`], and either to half of what it was or
/// less, or by [`LARGE_DROP_SECONDS`] or more. Raising the delay, or
/// keeping it, never is.
#[must_use]
pub fn is_large_drop(from: StreamDelay, to: StreamDelay) -> bool {
    let (from, to) = (from.seconds(), to.seconds());
    let Some(lowered) = from.checked_sub(to) else {
        return false;
    };
    lowered >= LARGE_DROP_MIN_SECONDS && (to * 2 <= from || lowered >= LARGE_DROP_SECONDS)
}

/// One preset the user added: a name, a delay and the shortcut that
/// applies it, if the user gave it one.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct UserDelayPreset {
    /// What the user called it, [valid](check_preset_name).
    pub name: String,
    /// The delay it applies.
    pub delay: StreamDelay,
    /// The keystroke that applies it, in GPUI syntax (`ctrl-alt-1`), as
    /// [`HotkeyOverrides`](super::HotkeyOverrides) keeps them: the
    /// interface decides which keys it binds and refuses conflicts with
    /// the other shortcuts.
    pub keys: Option<String>,
}

/// Why a preset was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PresetError {
    /// The name is empty or only spaces.
    NameEmpty,
    /// The name is longer than [`MAX_PRESET_NAME_CHARS`].
    NameTooLong,
    /// The name holds a control character (a line break, a tab).
    NameControl,
    /// Another preset already has this name, ignoring case.
    NameTaken,
    /// [`MAX_DELAY_PRESETS`] presets are kept already.
    Full,
    /// No preset at that place in the list.
    Missing,
    /// The keys are not ones a shortcut can keep.
    KeysInvalid,
    /// Another preset already has these keys.
    KeysTaken,
}

/// `name` as a preset keeps it: without the spaces around it.
///
/// # Errors
///
/// Why the name cannot be a preset's, taken alone: empty, too long or
/// with a control character.
pub fn check_preset_name(name: &str) -> Result<&str, PresetError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(PresetError::NameEmpty);
    }
    if name.chars().count() > MAX_PRESET_NAME_CHARS {
        return Err(PresetError::NameTooLong);
    }
    if name.chars().any(char::is_control) {
        return Err(PresetError::NameControl);
    }
    Ok(name)
}

/// The Instant Delay settings (ADR-0225).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DelayPreferences {
    /// The delay the user asked for.
    pub target: StreamDelay,
    /// The unit delays are shown in.
    pub unit: DelayUnit,
    /// Whether a [large drop](is_large_drop) asks before it applies.
    pub confirm_large_drop: bool,
    /// The user's own presets, in the order they were added.
    pub presets: Vec<UserDelayPreset>,
}

impl DelayPreferences {
    /// No delay, shown in seconds, a large drop asks, no preset.
    pub const DEFAULT: Self = Self {
        target: StreamDelay::OFF,
        unit: DelayUnit::Seconds,
        confirm_large_drop: true,
        presets: Vec::new(),
    };

    /// Whether the presets fit: at most [`MAX_DELAY_PRESETS`], each name
    /// [valid](check_preset_name) and kept without spaces around it, and
    /// no name twice, ignoring case; and the shortcuts are
    /// [valid](is_valid_hotkey_keys), none given twice. The delays are
    /// valid by their type.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.presets.len() <= MAX_DELAY_PRESETS
            && self.presets.iter().enumerate().all(|(index, preset)| {
                check_preset_name(&preset.name).is_ok_and(|name| name == preset.name)
                    && self.name_free(&preset.name, Some(index))
                    && preset
                        .keys
                        .as_deref()
                        .is_none_or(|keys| self.keys_problem(keys, index).is_none())
            })
    }

    /// Why the preset at `index` may not have `keys`, taken with the
    /// other presets alone.
    fn keys_problem(&self, keys: &str, index: usize) -> Option<PresetError> {
        if !is_valid_hotkey_keys(keys) {
            return Some(PresetError::KeysInvalid);
        }
        self.presets
            .iter()
            .enumerate()
            .any(|(other, preset)| other != index && preset.keys.as_deref() == Some(keys))
            .then_some(PresetError::KeysTaken)
    }

    /// Give the preset at `index` the shortcut `keys` (GPUI syntax), or
    /// take its shortcut away.
    ///
    /// # Errors
    ///
    /// Why it was refused; nothing changes then.
    pub fn set_preset_keys(&mut self, index: usize, keys: Option<&str>) -> Result<(), PresetError> {
        if index >= self.presets.len() {
            return Err(PresetError::Missing);
        }
        if let Some(problem) = keys.and_then(|keys| self.keys_problem(keys, index)) {
            return Err(problem);
        }
        self.presets[index].keys = keys.map(str::to_owned);
        Ok(())
    }

    /// Whether no preset but the one at `except` has `name`, ignoring
    /// case.
    fn name_free(&self, name: &str, except: Option<usize>) -> bool {
        let wanted = name.to_lowercase();
        self.presets
            .iter()
            .enumerate()
            .all(|(index, preset)| Some(index) == except || preset.name.to_lowercase() != wanted)
    }

    /// Add a preset named `name` (spaces around it dropped) that applies
    /// `delay`, at the end of the list.
    ///
    /// # Errors
    ///
    /// Why it was refused; nothing changes then.
    pub fn add_preset(&mut self, name: &str, delay: StreamDelay) -> Result<(), PresetError> {
        let name = check_preset_name(name)?;
        if !self.name_free(name, None) {
            return Err(PresetError::NameTaken);
        }
        if self.presets.len() >= MAX_DELAY_PRESETS {
            return Err(PresetError::Full);
        }
        self.presets.push(UserDelayPreset {
            name: name.to_owned(),
            delay,
            keys: None,
        });
        Ok(())
    }

    /// Call the preset at `index` `name` (spaces around it dropped). A
    /// preset may keep its own name in another case.
    ///
    /// # Errors
    ///
    /// Why it was refused; nothing changes then.
    pub fn rename_preset(&mut self, index: usize, name: &str) -> Result<(), PresetError> {
        if index >= self.presets.len() {
            return Err(PresetError::Missing);
        }
        let name = check_preset_name(name)?;
        if !self.name_free(name, Some(index)) {
            return Err(PresetError::NameTaken);
        }
        name.clone_into(&mut self.presets[index].name);
        Ok(())
    }

    /// Take the preset at `index` out of the list.
    ///
    /// # Errors
    ///
    /// [`PresetError::Missing`] when there is none there.
    pub fn remove_preset(&mut self, index: usize) -> Result<UserDelayPreset, PresetError> {
        if index >= self.presets.len() {
            return Err(PresetError::Missing);
        }
        Ok(self.presets.remove(index))
    }
}

impl Default for DelayPreferences {
    fn default() -> Self {
        Self::DEFAULT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn delay(seconds: u32) -> StreamDelay {
        StreamDelay::from_seconds(seconds).unwrap()
    }

    #[test]
    fn a_large_drop_halves_the_delay_or_takes_five_minutes_away() {
        // Lowered to half or less, by ten seconds or more.
        assert!(is_large_drop(delay(120), delay(60)));
        assert!(is_large_drop(delay(120), delay(0)));
        assert!(is_large_drop(delay(20), delay(10)));
        assert!(is_large_drop(delay(10), delay(0)));
        assert!(is_large_drop(delay(1200), delay(0)));
        // Five minutes or more, whatever the share.
        assert!(is_large_drop(delay(1200), delay(900)));
        assert!(is_large_drop(delay(900), delay(600)));
        // Less than half and less than five minutes.
        assert!(!is_large_drop(delay(120), delay(61)));
        assert!(!is_large_drop(delay(1200), delay(901)));
        // A few seconds never ask, even to off.
        assert!(!is_large_drop(delay(9), delay(0)));
        assert!(!is_large_drop(delay(18), delay(9)));
        // Raising or keeping the delay never asks.
        assert!(!is_large_drop(delay(0), delay(1200)));
        assert!(!is_large_drop(delay(60), delay(60)));
        assert!(!is_large_drop(StreamDelay::OFF, StreamDelay::OFF));
    }

    #[test]
    fn a_preset_name_is_trimmed_and_bounded() {
        assert_eq!(check_preset_name("  Ranked "), Ok("Ranked"));
        assert_eq!(check_preset_name(""), Err(PresetError::NameEmpty));
        assert_eq!(check_preset_name(" \u{a0} "), Err(PresetError::NameEmpty));
        assert_eq!(check_preset_name("a\nb"), Err(PresetError::NameControl));
        assert_eq!(check_preset_name("a\tb"), Err(PresetError::NameControl));
        let longest = "é".repeat(MAX_PRESET_NAME_CHARS);
        assert_eq!(check_preset_name(&longest), Ok(longest.as_str()));
        let longer = "é".repeat(MAX_PRESET_NAME_CHARS + 1);
        assert_eq!(check_preset_name(&longer), Err(PresetError::NameTooLong));
    }

    #[test]
    fn presets_are_added_renamed_and_removed_within_their_bounds() {
        let mut settings = DelayPreferences::default();
        assert!(settings.is_valid());
        settings.add_preset(" Ranked ", delay(120)).unwrap();
        settings.add_preset("Tournament", StreamDelay::MAX).unwrap();
        assert_eq!(settings.presets[0].name, "Ranked");
        assert_eq!(settings.presets[1].delay.seconds(), 1200);
        assert_eq!(
            settings.add_preset("ranked", delay(30)),
            Err(PresetError::NameTaken)
        );
        assert_eq!(
            settings.add_preset(" ", delay(30)),
            Err(PresetError::NameEmpty)
        );
        // A preset may change the case of its own name, not take another.
        settings.rename_preset(0, "RANKED").unwrap();
        assert_eq!(settings.presets[0].name, "RANKED");
        assert_eq!(
            settings.rename_preset(0, "tournament"),
            Err(PresetError::NameTaken)
        );
        assert_eq!(
            settings.rename_preset(2, "Other"),
            Err(PresetError::Missing)
        );
        assert_eq!(settings.presets[0].name, "RANKED");
        let removed = settings.remove_preset(0).unwrap();
        assert_eq!(removed.delay.seconds(), 120);
        assert_eq!(settings.presets.len(), 1);
        assert_eq!(settings.remove_preset(1), Err(PresetError::Missing));
        assert!(settings.is_valid());
    }

    #[test]
    fn the_list_holds_sixteen_presets_at_most() {
        let mut settings = DelayPreferences::default();
        for n in 0..MAX_DELAY_PRESETS {
            settings
                .add_preset(&format!("Preset {n}"), delay(u32::try_from(n).unwrap()))
                .unwrap();
        }
        assert_eq!(
            settings.add_preset("One more", delay(5)),
            Err(PresetError::Full)
        );
        assert_eq!(settings.presets.len(), MAX_DELAY_PRESETS);
        assert!(settings.is_valid());
    }

    #[test]
    fn a_preset_keeps_its_shortcut_through_a_rename_and_takes_it_along_when_removed() {
        let mut settings = DelayPreferences::default();
        settings.add_preset("Ranked", delay(120)).unwrap();
        settings.add_preset("Casual", delay(30)).unwrap();
        settings.set_preset_keys(0, Some("ctrl-alt-1")).unwrap();
        assert_eq!(
            settings.set_preset_keys(1, Some("ctrl-alt-1")),
            Err(PresetError::KeysTaken)
        );
        assert_eq!(
            settings.set_preset_keys(1, Some("ctrl alt 1")),
            Err(PresetError::KeysInvalid)
        );
        assert_eq!(settings.set_preset_keys(2, None), Err(PresetError::Missing));
        assert_eq!(settings.presets[1].keys, None, "unchanged");
        settings.rename_preset(0, "Finals").unwrap();
        assert_eq!(settings.presets[0].keys.as_deref(), Some("ctrl-alt-1"));
        // Its own keys again change nothing.
        settings.set_preset_keys(0, Some("ctrl-alt-1")).unwrap();
        assert!(settings.is_valid());
        settings.remove_preset(0).unwrap();
        settings.set_preset_keys(0, Some("ctrl-alt-1")).unwrap();
        assert_eq!(settings.presets[0].name, "Casual");
        settings.set_preset_keys(0, None).unwrap();
        assert_eq!(settings.presets[0].keys, None);
        assert!(settings.is_valid());
        settings.presets[0].keys = Some(String::new());
        assert!(!settings.is_valid(), "a shortcut of no keys");
    }

    #[test]
    fn settings_made_by_hand_are_checked() {
        let preset = |name: &str| UserDelayPreset {
            name: name.to_owned(),
            delay: delay(30),
            keys: None,
        };
        let with = |presets: Vec<UserDelayPreset>| DelayPreferences {
            presets,
            ..DelayPreferences::DEFAULT
        };
        assert!(with(vec![preset("A"), preset("B")]).is_valid());
        assert!(!with(vec![preset("A"), preset("a")]).is_valid());
        assert!(!with(vec![preset(" A")]).is_valid());
        assert!(!with(vec![preset("")]).is_valid());
        assert!(!with(vec![preset("a\u{7}")]).is_valid());
        let too_many = (0..=MAX_DELAY_PRESETS)
            .map(|n| preset(&n.to_string()))
            .collect();
        assert!(!with(too_many).is_valid());
    }
}

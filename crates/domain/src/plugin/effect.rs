//! An effect of a plugin on the graphics card (ADR-0455): its passes, and
//! what the user sets on each source it is on.

use std::collections::{BTreeMap, BTreeSet};

use super::settings::{is_setting_key, LocalText, SettingOption, SettingValues};
use super::settings::{MAX_OPTIONS, MAX_SETTINGS};

/// Most passes of one effect.
pub const MAX_PASSES: usize = 12;

/// A pass draws a picture at most this many times smaller than the source.
pub const MAX_SHRINK: u32 = 32;

/// Most transparent pixels added on each side of the source.
pub const MAX_GROW: u32 = 512;

/// Most actions of one effect.
pub const MAX_ACTIONS: usize = 8;

/// Most presets of one effect.
pub const MAX_PRESETS: usize = 16;

/// One run of a shader over the whole picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectPass {
    /// Which of the package's shaders it runs, by place.
    pub shader: usize,
    /// How many times smaller than the source its picture is, each way.
    pub shrink: u32,
    /// Left out unless the choice or the toggle of this key has this value:
    /// the next pass then reads what came before it.
    pub only_when: Option<(String, String)>,
}

/// How many transparent pixels are added on each side of the source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EffectGrow {
    /// Always as many.
    Fixed(u32),
    /// As many as the number of this key says, [`MAX_GROW`] at most.
    Setting(String),
}

impl Default for EffectGrow {
    fn default() -> Self {
        Self::Fixed(0)
    }
}

/// When an effect changes with time.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum EffectMoves {
    /// Never: it is drawn once for a picture that does not change.
    #[default]
    Never,
    /// Always.
    Always,
    /// While the number of this key is not 0, or its toggle is on.
    Setting(String),
}

/// Whether the source is hidden while the effect cannot be drawn.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum EffectHides {
    /// Never: the source is shown without the effect.
    #[default]
    Never,
    /// Always: what the effect covers must not be seen.
    Always,
    /// While the toggle of this key is on.
    Setting(String),
}

/// Something the user does to an effect, with a shortcut or a button.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectAction {
    /// What its shortcut is kept under.
    pub id: String,
    /// What the user reads.
    pub label: LocalText,
}

/// What a setting of an effect holds.
#[derive(Debug, Clone, PartialEq)]
pub enum EffectControl {
    /// A number on a slider.
    Number {
        /// The smallest.
        min: f32,
        /// The largest.
        max: f32,
        /// From one value to the next.
        step: f32,
        /// The first one.
        default: f32,
    },
    /// A color: red, green, blue and alpha.
    Color {
        /// The first one.
        default: [u8; 4],
    },
    /// On or off.
    Toggle {
        /// Whether it is on at first.
        default: bool,
    },
    /// One of these. The shader is given its place, from 0.
    Choice {
        /// The options, in order.
        options: Vec<SettingOption>,
        /// The place of the first one chosen.
        default: usize,
    },
    /// A picture of the user's, by its path; empty when none is chosen.
    Picture,
    /// A WGSL file of the user's, by its path; empty when none is chosen.
    Shader,
}

/// One thing the user can set on an effect.
#[derive(Debug, Clone, PartialEq)]
pub struct EffectSetting {
    /// What its value is kept under.
    pub key: String,
    /// What the user reads.
    pub label: LocalText,
    /// What it holds.
    pub control: EffectControl,
    /// Shown only while the setting of this key has this value.
    pub only_when: Option<(String, String)>,
}

impl EffectSetting {
    /// Its value among `values`, as text: the user's when it is one the
    /// effect takes, otherwise the first one.
    #[must_use]
    pub fn value_in(&self, values: &SettingValues) -> String {
        let chosen = values.get(&self.key).map(String::as_str);
        match &self.control {
            EffectControl::Number {
                min, max, default, ..
            } => chosen
                .and_then(|text| text.parse::<f32>().ok())
                .filter(|number| number.is_finite())
                .map_or(*default, |number| number.clamp(*min, *max))
                .to_string(),
            EffectControl::Color { default } => {
                color_text(chosen.and_then(color_of).unwrap_or(*default))
            }
            EffectControl::Toggle { default } => chosen
                .and_then(|text| text.parse::<bool>().ok())
                .unwrap_or(*default)
                .to_string(),
            EffectControl::Choice { options, default } => chosen
                .filter(|chosen| options.iter().any(|option| option.value == **chosen))
                .or_else(|| options.get(*default).map(|option| option.value.as_str()))
                .unwrap_or_default()
                .to_owned(),
            EffectControl::Picture | EffectControl::Shader => chosen.unwrap_or_default().to_owned(),
        }
    }

    /// Its value among `values`, as the shader reads it.
    #[must_use]
    pub fn numbers_in(&self, values: &SettingValues) -> [f32; 4] {
        let text = self.value_in(values);
        match &self.control {
            EffectControl::Number { default, .. } => {
                [text.parse().unwrap_or(*default), 0.0, 0.0, 0.0]
            }
            EffectControl::Color { default } => color_of(&text)
                .unwrap_or(*default)
                .map(|part| f32::from(part) / 255.0),
            EffectControl::Toggle { .. } => [f32::from(u8::from(text == "true")), 0.0, 0.0, 0.0],
            EffectControl::Choice { options, .. } => {
                let place = options.iter().position(|option| option.value == text);
                let place = place.and_then(|place| u8::try_from(place).ok());
                [f32::from(place.unwrap_or(0)), 0.0, 0.0, 0.0]
            }
            EffectControl::Picture | EffectControl::Shader => [0.0; 4],
        }
    }
}

/// Values the user can take at once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectPreset {
    /// What the user reads.
    pub label: LocalText,
    /// The values it gives. The settings it does not name go back to their
    /// first value.
    pub values: SettingValues,
}

/// An effect, as its package describes it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EffectDescription {
    /// How many shaders its passes run, those of the user included.
    pub shaders: usize,
    /// The shaders the user gives, by place: the key of the setting that
    /// says which file each is.
    pub user_shaders: BTreeMap<usize, String>,
    /// Its passes, in order. The first reads the source, the others the
    /// pass before; the last is as large as the source.
    pub passes: Vec<EffectPass>,
    /// What the user sets, each a vector of the shader, in this order.
    pub settings: Vec<EffectSetting>,
    /// Its presets.
    pub presets: Vec<EffectPreset>,
    /// When it changes with time.
    pub moves: EffectMoves,
    /// How much room it needs around the source.
    pub grow: EffectGrow,
    /// The pass whose last picture its shaders can read, by place. Such an
    /// effect is drawn at each frame.
    pub remembers: Option<usize>,
    /// What the user can do to it, in the order the shader reads.
    pub actions: Vec<EffectAction>,
    /// Whether its source is hidden while it cannot be drawn.
    pub hides: EffectHides,
}

/// The first rule an effect breaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum EffectError {
    /// No pass, too many, a shader that is not there, or a size out of
    /// range.
    #[error("the passes are missing, too many, or name a shader or a size that does not exist")]
    BadPasses,
    /// The last pass is smaller than the source.
    #[error("the last pass has to be as large as the source")]
    LastPassTooSmall,
    /// Settings break a rule.
    #[error("the settings are too many, share a key, or hold a value out of range")]
    BadSettings,
    /// A setting depends on one that is not before it.
    #[error("a setting depends on one that is not before it")]
    BadCondition,
    /// Presets break a rule.
    #[error("the presets are too many or name a setting that does not exist")]
    BadPresets,
    /// The condition of a pass.
    #[error("a pass depends on something else than a choice or a toggle, or the last one does")]
    BadPassCondition,
    /// A shader of the user's without its setting.
    #[error("a pass runs the shader of a setting that is not a shader")]
    BadUserShader,
    /// Room around the source.
    #[error("the room around the source is too large or is not given by a number")]
    BadGrow,
    /// What it moves by.
    #[error("the effect moves by a setting that is neither a number nor a toggle")]
    BadMoves,
    /// What it hides its source by.
    #[error("the effect hides its source by a setting that is not a toggle")]
    BadHides,
    /// The pass remembered.
    #[error("the pass remembered does not exist")]
    BadMemory,
    /// Actions break a rule.
    #[error("the actions are too many or share an identifier")]
    BadActions,
}

impl EffectDescription {
    /// Every rule that needs no file.
    ///
    /// # Errors
    ///
    /// The first rule broken.
    pub fn validate(&self) -> Result<(), EffectError> {
        let good_pass = |pass: &EffectPass| {
            pass.shader < self.shaders && (1..=MAX_SHRINK).contains(&pass.shrink)
        };
        if !(1..=MAX_PASSES).contains(&self.passes.len()) || !self.passes.iter().all(good_pass) {
            return Err(EffectError::BadPasses);
        }
        if self.passes.last().is_some_and(|pass| pass.shrink != 1) {
            return Err(EffectError::LastPassTooSmall);
        }
        let mut keys = BTreeSet::new();
        if self.settings.len() > MAX_SETTINGS {
            return Err(EffectError::BadSettings);
        }
        for setting in &self.settings {
            if let Some((key, _)) = &setting.only_when {
                if !keys.contains(key.as_str()) {
                    return Err(EffectError::BadCondition);
                }
            }
            let new = is_setting_key(&setting.key) && keys.insert(setting.key.as_str());
            if !new || !is_control(&setting.control) {
                return Err(EffectError::BadSettings);
            }
        }
        let known =
            |preset: &EffectPreset| preset.values.keys().all(|key| keys.contains(key.as_str()));
        if self.presets.len() > MAX_PRESETS || !self.presets.iter().all(known) {
            return Err(EffectError::BadPresets);
        }
        self.validate_references()
    }

    /// What names a setting or a pass names one that serves.
    fn validate_references(&self) -> Result<(), EffectError> {
        let pictures = self.settings.iter().map(|setting| &setting.control);
        if pictures.filter(|c| **c == EffectControl::Picture).count() > 1 {
            return Err(EffectError::BadSettings);
        }
        let holds = |(key, value): &(String, String)| match self.control(key) {
            Some(EffectControl::Choice { options, .. }) => {
                options.iter().any(|option| option.value == *value)
            }
            Some(EffectControl::Toggle { .. }) => matches!(value.as_str(), "true" | "false"),
            _ => false,
        };
        let last = self.passes.len().saturating_sub(1);
        let good = |(place, pass): (usize, &EffectPass)| {
            pass.only_when
                .as_ref()
                .is_none_or(|condition| place != last && holds(condition))
        };
        if !self.passes.iter().enumerate().all(good) {
            return Err(EffectError::BadPassCondition);
        }
        let given = |(place, key): (&usize, &String)| {
            *place < self.shaders && self.control(key) == Some(&EffectControl::Shader)
        };
        if !self.user_shaders.iter().all(given) {
            return Err(EffectError::BadUserShader);
        }
        let number = |key: &String| matches!(self.control(key), Some(EffectControl::Number { .. }));
        let toggle = |key: &String| matches!(self.control(key), Some(EffectControl::Toggle { .. }));
        match &self.grow {
            EffectGrow::Fixed(pixels) if *pixels <= MAX_GROW => {}
            EffectGrow::Setting(key) if number(key) => {}
            _ => return Err(EffectError::BadGrow),
        }
        if matches!(&self.moves, EffectMoves::Setting(key) if !number(key) && !toggle(key)) {
            return Err(EffectError::BadMoves);
        }
        if matches!(&self.hides, EffectHides::Setting(key) if !toggle(key)) {
            return Err(EffectError::BadHides);
        }
        if self.remembers.is_some_and(|pass| pass > last) {
            return Err(EffectError::BadMemory);
        }
        let ids = || self.actions.iter().map(|action| action.id.as_str());
        let different = ids().collect::<BTreeSet<_>>().len() == self.actions.len();
        if self.actions.len() > MAX_ACTIONS || !different || !ids().all(is_setting_key) {
            return Err(EffectError::BadActions);
        }
        Ok(())
    }

    fn control(&self, key: &str) -> Option<&EffectControl> {
        self.setting(key).map(|setting| &setting.control)
    }

    fn setting(&self, key: &str) -> Option<&EffectSetting> {
        self.settings.iter().find(|setting| setting.key == key)
    }

    /// The setting that holds its picture, if it takes one.
    #[must_use]
    pub fn picture(&self) -> Option<&EffectSetting> {
        let picture = |setting: &&EffectSetting| setting.control == EffectControl::Picture;
        self.settings.iter().find(picture)
    }

    /// Transparent pixels to add on each side of the source for `values`.
    #[must_use]
    pub fn grow_in(&self, values: &SettingValues) -> u32 {
        match &self.grow {
            EffectGrow::Fixed(pixels) => (*pixels).min(MAX_GROW),
            EffectGrow::Setting(key) => {
                let number = self.setting(key).map_or(0.0, |s| s.numbers_in(values)[0]);
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                // Between 0 and MAX_GROW.
                let pixels = number.round().clamp(0.0, 512.0) as u32;
                pixels
            }
        }
    }

    /// Whether it changes with time for `values`.
    #[must_use]
    pub fn moves_in(&self, values: &SettingValues) -> bool {
        match &self.moves {
            EffectMoves::Never => false,
            EffectMoves::Always => true,
            EffectMoves::Setting(key) => self
                .setting(key)
                .is_some_and(|setting| setting.numbers_in(values)[0] != 0.0),
        }
    }

    /// Whether its source is hidden for `values` while it cannot be drawn.
    #[must_use]
    pub fn hides_in(&self, values: &SettingValues) -> bool {
        match &self.hides {
            EffectHides::Never => false,
            EffectHides::Always => true,
            EffectHides::Setting(key) => self
                .setting(key)
                .is_some_and(|setting| setting.value_in(values) == "true"),
        }
    }

    /// The passes left out for `values`: bit `n` for pass `n`.
    #[must_use]
    pub fn left_out(&self, values: &SettingValues) -> u16 {
        let holds = |(key, wanted): &(String, String)| {
            self.setting(key)
                .is_some_and(|setting| setting.value_in(values) == *wanted)
        };
        let passes = self.passes.iter().take(MAX_PASSES).enumerate();
        passes
            .filter(|(_, pass)| pass.only_when.as_ref().is_some_and(|when| !holds(when)))
            .fold(0, |bits, (place, _)| bits | 1 << place)
    }

    /// Whether a pass that is not left out for `values` runs its shader
    /// number `shader`.
    #[must_use]
    pub fn runs(&self, shader: usize, values: &SettingValues) -> bool {
        let out = self.left_out(values);
        let mut passes = self.passes.iter().take(MAX_PASSES).enumerate();
        passes.any(|(place, pass)| pass.shader == shader && out & (1 << place) == 0)
    }

    /// What the shaders are given for `values`.
    #[must_use]
    pub fn params(&self, values: &SettingValues) -> [[f32; 4]; MAX_SETTINGS] {
        let mut params = [[0.0; 4]; MAX_SETTINGS];
        for (slot, setting) in params.iter_mut().zip(&self.settings) {
            *slot = setting.numbers_in(values);
        }
        params
    }

    /// The settings to show for `values`: those whose condition holds, and
    /// whose own condition is shown.
    #[must_use]
    pub fn shown(&self, values: &SettingValues) -> Vec<&EffectSetting> {
        let mut shown: Vec<&EffectSetting> = Vec::new();
        for setting in &self.settings {
            let holds = setting.only_when.as_ref().is_none_or(|(key, wanted)| {
                shown
                    .iter()
                    .any(|other| other.key == *key && other.value_in(values) == *wanted)
            });
            if holds {
                shown.push(setting);
            }
        }
        shown
    }
}

fn is_control(control: &EffectControl) -> bool {
    match control {
        EffectControl::Number {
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
        EffectControl::Color { .. }
        | EffectControl::Toggle { .. }
        | EffectControl::Picture
        | EffectControl::Shader => true,
        EffectControl::Choice { options, default } => {
            let values: BTreeSet<&str> = options.iter().map(|o| o.value.as_str()).collect();
            options.len() <= MAX_OPTIONS
                && *default < options.len()
                && values.len() == options.len()
        }
    }
}

/// `#rrggbbaa` as its four parts, or `#rrggbb`, which is opaque.
#[must_use]
pub fn color_of(text: &str) -> Option<[u8; 4]> {
    let digits = text.strip_prefix('#')?;
    if !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let part = |at: usize| u8::from_str_radix(digits.get(at..at + 2)?, 16).ok();
    match digits.len() {
        6 => Some([part(0)?, part(2)?, part(4)?, 255]),
        8 => Some([part(0)?, part(2)?, part(4)?, part(6)?]),
        _ => None,
    }
}

/// A color as `#rrggbbaa`.
#[must_use]
pub fn color_text([red, green, blue, alpha]: [u8; 4]) -> String {
    format!("#{red:02x}{green:02x}{blue:02x}{alpha:02x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(english: &str) -> LocalText {
        LocalText::new([("en".into(), english.into())].into()).unwrap()
    }

    fn setting(key: &str, control: EffectControl) -> EffectSetting {
        EffectSetting {
            key: key.into(),
            label: text(key),
            control,
            only_when: None,
        }
    }

    fn blur() -> EffectDescription {
        let option = |value: &str| SettingOption {
            value: value.into(),
            label: text(value),
        };
        let kind = EffectControl::Choice {
            options: vec![option("gaussian"), option("directional")],
            default: 0,
        };
        let number = |max: f32, default: f32| EffectControl::Number {
            min: 0.0,
            max,
            step: 0.5,
            default,
        };
        let mut angle = setting("angle", number(360.0, 90.0));
        angle.only_when = Some(("kind".into(), "directional".into()));
        EffectDescription {
            shaders: 2,
            passes: [(0, 2), (1, 1)]
                .map(|(shader, shrink)| EffectPass {
                    shader,
                    shrink,
                    only_when: None,
                })
                .into(),
            settings: vec![
                setting("kind", kind),
                setting("strength", number(100.0, 20.0)),
                angle,
                setting(
                    "tint",
                    EffectControl::Color {
                        default: [255, 0, 0, 51],
                    },
                ),
                setting("edges", EffectControl::Toggle { default: true }),
            ],
            presets: vec![EffectPreset {
                label: text("Strong"),
                values: [("strength".into(), "80".into())].into(),
            }],
            ..EffectDescription::default()
        }
    }

    #[test]
    fn the_shader_is_given_the_values_in_order() {
        let effect = blur();
        assert_eq!(effect.validate(), Ok(()));
        let first = effect.params(&SettingValues::new());
        assert_eq!(first[0], [0.0; 4]);
        assert_eq!(first[1][0].to_bits(), 20.0_f32.to_bits());
        assert_eq!(first[3], [1.0, 0.0, 0.0, 0.2]);
        assert_eq!(first[4][0].to_bits(), 1.0_f32.to_bits());
        let values: SettingValues = [
            ("kind", "directional"),
            ("strength", "900"),
            ("angle", "NaN"),
            ("tint", "#00ff00"),
            ("edges", "false"),
        ]
        .map(|(key, value)| (key.into(), value.into()))
        .into();
        let set = effect.params(&values);
        let firsts = [set[0][0], set[1][0], set[2][0], set[4][0]];
        assert_eq!(firsts, [1.0, 100.0, 90.0, 0.0], "out of range or no number");
        assert_eq!(set[3], [0.0, 1.0, 0.0, 1.0]);
    }

    #[test]
    fn a_setting_is_shown_while_its_condition_holds() {
        let effect = blur();
        let keys = |values: &SettingValues| -> Vec<String> {
            let shown = effect.shown(values);
            shown.iter().map(|setting| setting.key.clone()).collect()
        };
        let without = ["kind", "strength", "tint", "edges"];
        assert_eq!(keys(&SettingValues::new()), without);
        let directional = SettingValues::from([("kind".into(), "directional".into())]);
        assert!(keys(&directional).contains(&"angle".to_owned()));
    }

    #[test]
    fn an_effect_that_breaks_a_rule_is_refused() {
        type Break = fn(&mut EffectDescription);
        let cases: [(Break, EffectError); 9] = [
            (|e| e.passes.clear(), EffectError::BadPasses),
            (|e| e.passes[0].shader = 2, EffectError::BadPasses),
            (|e| e.passes[0].shrink = 0, EffectError::BadPasses),
            (|e| e.passes[1].shrink = 2, EffectError::LastPassTooSmall),
            (
                |e| e.settings[1].key = "kind".into(),
                EffectError::BadSettings,
            ),
            (
                |e| {
                    e.settings[1].control = EffectControl::Number {
                        min: 0.0,
                        max: f32::INFINITY,
                        step: 1.0,
                        default: 0.0,
                    }
                },
                EffectError::BadSettings,
            ),
            (|e| e.settings.swap(0, 2), EffectError::BadCondition),
            (
                |e| e.settings.extend(vec![blur().settings[0].clone(); 20]),
                EffectError::BadSettings,
            ),
            (
                |e| drop(e.presets[0].values.insert("none".into(), "1".into())),
                EffectError::BadPresets,
            ),
        ];
        for (at, (change, error)) in cases.into_iter().enumerate() {
            let mut effect = blur();
            change(&mut effect);
            assert_eq!(effect.validate(), Err(error), "case {at}");
        }
    }

    fn full() -> EffectDescription {
        let mut effect = blur();
        effect.passes[0].only_when = Some(("edges".into(), "true".into()));
        effect
            .settings
            .push(setting("mask", EffectControl::Picture));
        effect.settings.push(setting("code", EffectControl::Shader));
        effect.user_shaders = [(1, "code".into())].into();
        effect.grow = EffectGrow::Setting("strength".into());
        effect.moves = EffectMoves::Setting("edges".into());
        effect.remembers = Some(0);
        effect.actions = vec![EffectAction {
            id: "hold".into(),
            label: text("Hold"),
        }];
        effect
    }

    #[test]
    fn room_time_and_passes_follow_the_settings() {
        let effect = full();
        assert_eq!(effect.validate(), Ok(()));
        let first = SettingValues::new();
        assert_eq!((effect.grow_in(&first), effect.left_out(&first)), (20, 0));
        assert!(effect.moves_in(&first));
        let off: SettingValues = [("edges", "false"), ("strength", "70.6")]
            .map(|(key, value)| (key.into(), value.into()))
            .into();
        assert_eq!((effect.grow_in(&off), effect.left_out(&off)), (71, 1));
        assert!(effect.runs(0, &first) && effect.runs(1, &first));
        assert!(!effect.runs(0, &off) && effect.runs(1, &off));
        assert!(!effect.moves_in(&off));
        let file: SettingValues = [("mask".into(), "C:/a.png".into())].into();
        let picture = effect.picture().unwrap();
        assert_eq!(picture.value_in(&file), "C:/a.png");
        assert_eq!(picture.value_in(&first), "");
    }

    #[test]
    fn a_source_is_hidden_by_the_effect_or_by_a_toggle_of_the_user() {
        let mut effect = full();
        let first = SettingValues::new();
        assert!(!effect.hides_in(&first));
        effect.hides = EffectHides::Always;
        assert!(effect.hides_in(&first));
        effect.hides = EffectHides::Setting("edges".into());
        assert_eq!(effect.validate(), Ok(()));
        assert!(effect.hides_in(&first), "on at first");
        let off = [("edges".to_owned(), "false".to_owned())].into();
        assert!(!effect.hides_in(&off));
        for wrong in ["strength", "kind", "none"] {
            effect.hides = EffectHides::Setting(wrong.into());
            assert_eq!(effect.validate(), Err(EffectError::BadHides), "{wrong}");
        }
    }

    #[test]
    fn what_an_effect_names_has_to_serve() {
        type Break = fn(&mut EffectDescription);
        let cases: [(Break, EffectError); 11] = [
            (
                |e| e.passes[0].only_when = Some(("strength".into(), "20".into())),
                EffectError::BadPassCondition,
            ),
            (
                |e| e.passes[0].only_when = Some(("kind".into(), "none".into())),
                EffectError::BadPassCondition,
            ),
            (
                |e| e.passes[1].only_when = Some(("edges".into(), "true".into())),
                EffectError::BadPassCondition,
            ),
            (
                |e| drop(e.user_shaders.insert(0, "mask".into())),
                EffectError::BadUserShader,
            ),
            (
                |e| e.settings.push(setting("more", EffectControl::Picture)),
                EffectError::BadSettings,
            ),
            (|e| e.grow = EffectGrow::Fixed(513), EffectError::BadGrow),
            (
                |e| e.grow = EffectGrow::Setting("edges".into()),
                EffectError::BadGrow,
            ),
            (
                |e| e.moves = EffectMoves::Setting("tint".into()),
                EffectError::BadMoves,
            ),
            (|e| e.remembers = Some(2), EffectError::BadMemory),
            (
                |e| e.actions.push(e.actions[0].clone()),
                EffectError::BadActions,
            ),
            (|e| e.actions[0].id = "No".into(), EffectError::BadActions),
        ];
        for (at, (change, error)) in cases.into_iter().enumerate() {
            let mut effect = full();
            change(&mut effect);
            assert_eq!(effect.validate(), Err(error), "case {at}");
        }
    }

    #[test]
    fn a_color_is_read_as_it_is_written() {
        assert_eq!(color_of("#0a0B0c"), Some([10, 11, 12, 255]));
        assert_eq!(color_of(&color_text([1, 2, 3, 4])), Some([1, 2, 3, 4]));
        for wrong in ["", "0a0b0c", "#12345", "#12345g", "#é1234", "#+12345"] {
            assert_eq!(color_of(wrong), None, "{wrong}");
        }
    }
}

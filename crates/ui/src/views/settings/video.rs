//! The Video page: the canvases of the profile (ADR-0130, `TASK.md`
//! section 5), read from and saved to the preferences port.
//!
//! The Canvases section picks the setup: PC only, Mobile only, PC and
//! Mobile, or Custom. Each canvas shown has its shape (an aspect preset at
//! its standard size, or a custom size), its width, its height, its frame
//! rate and its colour. Custom shows every canvas, each with a switch that
//! turns it on or off and a Remove button, and Add canvas. Typed values are
//! checked
//! as they are typed, each problem under its own field, and applied with
//! Enter or Apply. The canvas set checks every change before it is shown;
//! a refused change says why and changes nothing.
//!
//! Changes are saved at once through the preferences port, on the
//! background executor; a change made while one is being saved is saved
//! after it, and a save that fails puts back what was saved. The standard
//! set is saved as no choice. Record and Go Live do not read the saved set
//! yet, and the page says so.

mod memory;
mod view;

use std::collections::HashSet;

use gpui::{App, Entity, SharedString, Subscription};
use openrecord_domain::canvas::{
    check_frame_rate, check_shape, AspectPreset, CanvasColor, CanvasError, CanvasMode,
    CanvasRateError, CanvasSet, CanvasSettings, CanvasSetup, ConfiguredCanvas, FrameRate, Size,
    MAX_CANVASES, MAX_CANVAS_PIXELS, MAX_CANVAS_SIDE, MIN_CANVAS_SIDE,
};
use openrecord_domain::ids::CanvasId;

use crate::components::TextInput;
use crate::locale::{fill, text, Key, Language};

/// Room in a field: more than any valid value, so that a long paste is
/// reported rather than cut to a value that passes.
const FIELD_BYTES: usize = 24;

/// Focus kind of the setup choice.
pub(super) const SETUP_FOCUS: &str = "video-setup";
/// Focus kind of a canvas's shape choice, numbered by canvas.
pub(super) const SHAPE_FOCUS: &str = "video-shape";
/// Focus kind of a canvas's colour choice, numbered by canvas.
pub(super) const COLOR_FOCUS: &str = "video-colour";
/// Focus kind of a canvas's switch, numbered by canvas.
pub(super) const SWITCH_FOCUS: &str = "video-enabled";
/// Focus kind of a canvas's Apply button, numbered by canvas.
pub(super) const APPLY_FOCUS: &str = "video-apply";
/// Focus kind of a canvas's Remove button, numbered by canvas.
pub(super) const REMOVE_FOCUS: &str = "video-remove";
/// Focus kind of Add canvas.
pub(super) const ADD_FOCUS: &str = "video-add";
/// Focus kind of Use defaults.
pub(super) const DEFAULTS_FOCUS: &str = "video-defaults";

/// The setups offered, in the order of the choice.
pub(super) const SETUPS: [CanvasSetup; 4] = [
    CanvasSetup::PcOnly,
    CanvasSetup::MobileOnly,
    CanvasSetup::Dual,
    CanvasSetup::Custom,
];
/// Index of Custom in [`SETUPS`].
const CUSTOM: usize = 3;
/// Index of the custom size in the shape choice: after every preset.
pub(super) const CUSTOM_SHAPE: usize = AspectPreset::ALL.len();

/// A field that holds no whole number of pixels.
pub(super) const NOT_PIXELS: Key = Key::VideoNotPixels;
/// A side under [`MIN_CANVAS_SIDE`].
pub(super) const TOO_SMALL: Key = Key::VideoTooSmall;
/// A side over [`MAX_CANVAS_SIDE`].
pub(super) const TOO_LARGE: Key = Key::VideoTooLarge;
/// An odd side.
pub(super) const ODD: Key = Key::VideoOdd;
/// More than [`MAX_CANVAS_PIXELS`] pixels.
pub(super) const TOO_MANY_PIXELS: Key = Key::VideoTooManyPixels;
/// A PC canvas that is not wider than tall.
pub(super) const NOT_WIDE: Key = Key::VideoNotWide;
/// A Mobile canvas that is not taller than wide.
pub(super) const NOT_TALL: Key = Key::VideoNotTall;
/// A square canvas that is not square.
pub(super) const NOT_SQUARE: Key = Key::VideoNotSquare;
/// A field that holds no frame rate.
pub(super) const NOT_A_RATE: Key = Key::VideoNotARate;
/// A rate outside 1 to 240 frames a second.
pub(super) const RATE_OUT_OF_RANGE: Key = Key::VideoRateOutOfRange;
/// A fraction over more than 1001.
pub(super) const RATE_DENOMINATOR: Key = Key::VideoRateDenominator;
/// Under the width and height fields.
pub(super) const SIZE_HELP: Key = Key::VideoSizeHelp;
/// Under the frame rate field.
pub(super) const RATE_HELP: Key = Key::VideoRateHelp;
/// Before the first read.
pub(super) const READING: Key = Key::VideoReading;

/// The words of `setup` in the setup choice, in `language`.
pub(super) fn setup_label(setup: CanvasSetup, language: Language) -> &'static str {
    let key = match setup {
        CanvasSetup::PcOnly => Key::VideoPcOnly,
        CanvasSetup::MobileOnly => Key::VideoMobileOnly,
        CanvasSetup::Dual => Key::VideoDual,
        CanvasSetup::Custom => Key::VideoCustom,
    };
    text(key, language)
}

/// The words of the shape at `index` in the shape choice: a preset, as
/// the domain names it, or the custom size in `language`.
fn shape_label(index: usize, language: Language) -> SharedString {
    AspectPreset::ALL.get(index).map_or_else(
        || text(Key::VideoCustomSize, language).into(),
        |preset| preset.to_string().into(),
    )
}

/// The words of `color` in the colour choice, in `language`.
pub(super) fn color_label(color: CanvasColor, language: Language) -> &'static str {
    let key = match color {
        CanvasColor::Rec709 => Key::VideoRec709,
        CanvasColor::Rec709Full => Key::VideoRec709Full,
        CanvasColor::Rec601 => Key::VideoRec601,
        CanvasColor::Rec601Full => Key::VideoRec601Full,
    };
    text(key, language)
}

/// The index in the colour choice of the colour a canvas of `settings` is
/// drawn in: Rec. 709 when the one kept is none of the choices, as the
/// program draws it then.
pub(super) fn color_index(settings: CanvasSettings) -> usize {
    CanvasColor::of(settings.color)
        .and_then(|color| CanvasColor::ALL.iter().position(|known| *known == color))
        .unwrap_or(0)
}

/// The index in the shape choice of the preset `size` has, or
/// [`CUSTOM_SHAPE`].
pub(super) fn shape_index(size: Size) -> usize {
    AspectPreset::of(size)
        .and_then(|preset| AspectPreset::ALL.iter().position(|known| *known == preset))
        .unwrap_or(CUSTOM_SHAPE)
}

/// Which field a problem is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CanvasField {
    /// The width.
    Width,
    /// The height.
    Height,
    /// The frame rate.
    Rate,
}

/// Why typed values cannot be applied, and in which field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct CanvasProblem {
    pub(super) field: CanvasField,
    pub(super) message: Key,
}

const fn problem(field: CanvasField, message: Key) -> CanvasProblem {
    CanvasProblem { field, message }
}

/// One side typed as `text`, checked against the side limits.
fn parse_side(text: &str, field: CanvasField) -> Result<u32, CanvasProblem> {
    let text = text.trim();
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(problem(field, NOT_PIXELS));
    }
    // Digits only: a parse can fail only on a number too large.
    let side = text.parse::<u32>().map_err(|_| problem(field, TOO_LARGE))?;
    if side < MIN_CANVAS_SIDE {
        return Err(problem(field, TOO_SMALL));
    }
    if side > MAX_CANVAS_SIDE {
        return Err(problem(field, TOO_LARGE));
    }
    if side % 2 != 0 {
        return Err(problem(field, ODD));
    }
    Ok(side)
}

/// The size typed as `width` and `height` for a canvas of `mode`, or the
/// first problem found.
pub(super) fn parse_size(
    width: &str,
    height: &str,
    mode: CanvasMode,
) -> Result<Size, CanvasProblem> {
    let size = Size::new(
        parse_side(width, CanvasField::Width)?,
        parse_side(height, CanvasField::Height)?,
    );
    if u64::from(size.width) * u64::from(size.height) > MAX_CANVAS_PIXELS {
        return Err(problem(CanvasField::Height, TOO_MANY_PIXELS));
    }
    check_shape(mode, size).map_err(|_| {
        problem(
            CanvasField::Width,
            match mode {
                CanvasMode::Mobile => NOT_TALL,
                CanvasMode::Square => NOT_SQUARE,
                CanvasMode::Pc | CanvasMode::Custom => NOT_WIDE,
            },
        )
    })?;
    Ok(size)
}

const fn gcd(mut a: u32, mut b: u32) -> u32 {
    while b != 0 {
        let rest = a % b;
        a = b;
        b = rest;
    }
    a
}

/// `num / den` in lowest terms; `den` is not zero.
fn reduced(num: u32, den: u32) -> FrameRate {
    let divisor = gcd(num, den).max(1);
    FrameRate {
        num: num / divisor,
        den: den / divisor,
    }
}

/// A rate typed as a decimal: an NTSC rate (n × 1000/1001) when it is
/// one to within 0.005, such as 29.97, 23.98 or 23.976, or else the
/// decimal itself, of at most three decimals.
fn parse_decimal(whole: &str, fraction: &str) -> Option<FrameRate> {
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    if !digits(whole) || !digits(fraction) || whole.len() > 4 || fraction.len() > 6 {
        return None;
    }
    let whole: u64 = whole.parse().ok()?;
    let micro = whole * 1_000_000 + format!("{fraction:0<6}").parse::<u64>().ok()?;
    if fraction.bytes().any(|byte| byte != b'0') {
        // The whole n whose n × 1000/1001 is nearest, in millionths.
        let n = (micro * 1001 + 500_000_000) / 1_000_000_000;
        let ntsc = n * 1_000_000_000 / 1001;
        if (1..=1000).contains(&n) && ntsc.abs_diff(micro) < 5_100 {
            let num = u32::try_from(n * 1000).ok()?;
            return Some(FrameRate { num, den: 1001 });
        }
    }
    if fraction.len() > 3 {
        return None;
    }
    let scale = 10_u32.pow(u32::try_from(fraction.len()).ok()?);
    let num = u32::try_from(whole).ok()? * scale + fraction.parse::<u32>().ok()?;
    Some(reduced(num, scale))
}

/// The frame rate typed as `text`: a whole number (`60`), a decimal
/// (`59.94`, `12.5`) or a fraction (`30000/1001`), with or without `fps`.
pub(super) fn parse_rate(text: &str) -> Result<FrameRate, CanvasProblem> {
    let not_a_rate = problem(CanvasField::Rate, NOT_A_RATE);
    let text = text.trim();
    let text = text
        .strip_suffix("fps")
        .or_else(|| text.strip_suffix("FPS"))
        .unwrap_or(text)
        .trim_end();
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let rate = if let Some((num, den)) = text.split_once('/') {
        let (num, den) = (num.trim(), den.trim());
        if !digits(num) || !digits(den) {
            return Err(not_a_rate);
        }
        let num = num
            .parse::<u32>()
            .map_err(|_| problem(CanvasField::Rate, RATE_OUT_OF_RANGE))?;
        let den = den
            .parse::<u32>()
            .map_err(|_| problem(CanvasField::Rate, RATE_DENOMINATOR))?;
        if den == 0 {
            return Err(not_a_rate);
        }
        reduced(num, den)
    } else if let Some((whole, fraction)) = text.split_once('.') {
        parse_decimal(whole, fraction).ok_or(not_a_rate)?
    } else {
        if !digits(text) {
            return Err(not_a_rate);
        }
        let num = text
            .parse::<u32>()
            .map_err(|_| problem(CanvasField::Rate, RATE_OUT_OF_RANGE))?;
        FrameRate { num, den: 1 }
    };
    check_frame_rate(rate).map_err(|error| match error {
        CanvasRateError::Denominator { .. } => problem(CanvasField::Rate, RATE_DENOMINATOR),
        CanvasRateError::Invalid { .. } | CanvasRateError::OutOfRange { .. } => {
            problem(CanvasField::Rate, RATE_OUT_OF_RANGE)
        }
    })?;
    Ok(rate)
}

/// `rate` as the frame rate field shows it, which [`parse_rate`] reads
/// back as `rate`: `60`, `29.97`, `12.5`, or a fraction.
pub(super) fn rate_text(rate: FrameRate) -> String {
    let FrameRate { num, den } = rate;
    if den == 1 {
        return num.to_string();
    }
    let decimal = if den == 1001 && num % 1000 == 0 {
        Some(format!("{:.3}", f64::from(num) / 1001.0))
    } else if den != 0 && 1000 % den == 0 {
        let thousandths = u64::from(num) * u64::from(1000 / den);
        Some(format!("{}.{:03}", thousandths / 1000, thousandths % 1000))
    } else {
        None
    };
    decimal
        .map(|text| text.trim_end_matches('0').trim_end_matches('.').to_owned())
        .filter(|text| parse_rate(text) == Ok(rate))
        .unwrap_or_else(|| format!("{num}/{den}"))
}

/// The size and rate typed for a canvas of `mode`, or the first problem.
pub(super) fn parse_canvas(
    width: &str,
    height: &str,
    rate: &str,
    mode: CanvasMode,
) -> Result<(Size, FrameRate), CanvasProblem> {
    let size = parse_size(width, height, mode)?;
    let rate = parse_rate(rate)?;
    Ok((size, rate))
}

/// Why the set refused a change, in a sentence of `language`; the
/// domain's own words for the other refusals.
pub(super) fn refusal(error: &CanvasError, language: Language) -> String {
    match error {
        CanvasError::TooMany => fill(
            Key::VideoTooMany,
            language,
            &[("count", &MAX_CANVASES.to_string())],
        ),
        CanvasError::NoneEnabled => text(Key::VideoNoneEnabled, language).to_owned(),
        CanvasError::Empty => text(Key::VideoEmpty, language).to_owned(),
        other => {
            let said = other.to_string();
            let mut chars = said.chars();
            chars.next().map_or_else(String::new, |first| {
                format!("{}{}.", first.to_uppercase(), chars.as_str())
            })
        }
    }
}

/// `Canvas 3` in `language`, or the next number no canvas of `set` has
/// as its name. The name is kept with the canvas, so it stays in the
/// language it was made in.
fn free_name(set: &CanvasSet, language: Language) -> String {
    let taken = |name: &str| set.canvases().iter().any(|canvas| canvas.name() == name);
    (set.canvases().len() + 1..)
        .take(MAX_CANVASES + 2)
        .map(|n| {
            fill(
                Key::VideoCanvasName,
                language,
                &[("number", &n.to_string())],
            )
        })
        .find(|name| !taken(name))
        .unwrap_or_else(|| text(Key::VideoCanvas, language).to_owned())
}

/// What a canvas is, in one line of `language`: its size, shape and
/// rate.
pub(super) fn canvas_summary(settings: CanvasSettings, language: Language) -> String {
    let width = settings.size.width.to_string();
    let height = settings.size.height.to_string();
    let rate = rate_text(settings.frame_rate);
    match AspectPreset::of(settings.size) {
        Some(preset) => fill(
            Key::VideoSummary,
            language,
            &[
                ("width", &width),
                ("height", &height),
                ("shape", &preset.to_string()),
                ("rate", &rate),
            ],
        ),
        None => fill(
            Key::VideoSummaryCustom,
            language,
            &[("width", &width), ("height", &height), ("rate", &rate)],
        ),
    }
}

/// A line under the section: what happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum CanvasNotice {
    /// The canvases were saved.
    Saved,
    /// They were not saved, for a reason the port gave; what was saved is
    /// shown again.
    NotSaved(String),
    /// The set refused a change, for this reason.
    Refused(CanvasError),
}

impl CanvasNotice {
    /// What the line says, in `language`.
    pub(super) fn text(&self, language: Language) -> String {
        match self {
            Self::Saved => text(Key::VideoSaved, language).to_owned(),
            Self::NotSaved(reason) => fill(Key::VideoNotSaved, language, &[("reason", reason)]),
            Self::Refused(error) => refusal(error, language),
        }
    }
}

/// The fields of one canvas and their subscriptions, which live and die
/// with them.
#[derive(Debug)]
struct CanvasFields {
    id: CanvasId,
    /// The settings the fields were filled from, or applied as.
    filled: CanvasSettings,
    width: Entity<TextInput>,
    height: Entity<TextInput>,
    rate: Entity<TextInput>,
    /// The language the fields were last named in.
    language: Language,
    _events: [Subscription; 3],
}

impl CanvasFields {
    fn inputs(&self) -> [&Entity<TextInput>; 3] {
        [&self.width, &self.height, &self.rate]
    }

    /// What is typed: the width, the height, the rate.
    fn typed(&self, cx: &App) -> [String; 3] {
        self.inputs().map(|input| input.read(cx).text().to_owned())
    }
}

/// Whether a save is in flight.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum SaveState {
    /// None.
    #[default]
    Idle,
    /// One is.
    Saving,
    /// One is, and a change was made since it started: save again after
    /// it.
    SavingThenAgain,
}

/// The section's state.
#[derive(Debug, Default)]
pub(super) struct CanvasSection {
    /// The set as last read or saved; `None` until the first answer.
    saved: Option<CanvasSet>,
    /// The set shown: the saved one and the changes being saved.
    shown: Option<CanvasSet>,
    /// A read is in flight.
    reading: bool,
    /// Whether a save is in flight.
    save: SaveState,
    /// Custom is picked: every canvas shows, with its switch.
    custom_open: bool,
    /// Canvases whose shape choice shows the custom size, though their
    /// size has a preset's shape.
    custom_shapes: HashSet<CanvasId>,
    /// The fields of each canvas.
    fields: Vec<CanvasFields>,
    /// The line under the section.
    notice: Option<CanvasNotice>,
    /// The computer's memory, where its processor encodes (ADR-0349).
    memory: memory::MemoryReading,
}

impl CanvasSection {
    /// Whether nothing was read and nothing asked yet.
    fn needs_read(&self) -> bool {
        self.saved.is_none() && !self.reading
    }

    /// The set was read as `set`.
    pub(super) fn finish_read(&mut self, set: CanvasSet) {
        self.reading = false;
        self.custom_open = set.setup() == CanvasSetup::Custom;
        self.saved = Some(set.clone());
        self.shown = Some(set);
    }

    /// Make `change` to the set shown. Returns whether the set changed: a
    /// refused change leaves it as it was and says why.
    pub(super) fn edit(
        &mut self,
        change: impl FnOnce(&mut CanvasSet) -> Result<(), CanvasError>,
    ) -> bool {
        let Some(shown) = self.shown.as_ref() else {
            return false;
        };
        let mut next = shown.clone();
        match change(&mut next) {
            Err(error) => {
                self.notice = Some(CanvasNotice::Refused(error));
                false
            }
            Ok(()) if Some(&next) == self.shown.as_ref() => false,
            Ok(()) => {
                if next.setup() == CanvasSetup::Custom {
                    self.custom_open = true;
                }
                self.shown = Some(next);
                self.notice = None;
                true
            }
        }
    }

    /// The set to save now, or `None` when there is nothing to save or a
    /// save is in flight, which then saves again once it ends.
    pub(super) fn begin_save(&mut self) -> Option<CanvasSet> {
        let shown = self.shown.clone()?;
        if self.save != SaveState::Idle {
            self.save = SaveState::SavingThenAgain;
            return None;
        }
        self.save = SaveState::Saving;
        Some(shown)
    }

    /// The save of `set` returned `result`. Returns whether the set shown
    /// must be saved again: it changed during the save.
    pub(super) fn finish_save(&mut self, set: CanvasSet, result: Result<(), String>) -> bool {
        let again = self.save == SaveState::SavingThenAgain;
        self.save = SaveState::Idle;
        match result {
            Ok(()) => {
                self.saved = Some(set);
                if again {
                    return true;
                }
                self.notice = Some(CanvasNotice::Saved);
                false
            }
            Err(reason) => {
                self.shown.clone_from(&self.saved);
                self.custom_open = self
                    .shown
                    .as_ref()
                    .is_some_and(|set| set.setup() == CanvasSetup::Custom)
                    || self.custom_open;
                self.notice = Some(CanvasNotice::NotSaved(reason));
                false
            }
        }
    }

    /// The index of the setup the choice shows.
    pub(super) fn setup_index(&self) -> usize {
        let setup = self
            .shown
            .as_ref()
            .map_or(CanvasSetup::Dual, CanvasSet::setup);
        if self.custom_open || setup == CanvasSetup::Custom {
            return CUSTOM;
        }
        SETUPS
            .iter()
            .position(|known| *known == setup)
            .unwrap_or(CUSTOM)
    }

    /// The canvases shown: every one with Custom picked, the enabled ones
    /// otherwise.
    fn visible(&self) -> Vec<ConfiguredCanvas> {
        self.shown.as_ref().map_or_else(Vec::new, |set| {
            set.canvases()
                .iter()
                .filter(|canvas| self.custom_open || canvas.enabled())
                .cloned()
                .collect()
        })
    }

    /// The index the shape choice of `canvas` shows.
    fn shape_of(&self, canvas: &ConfiguredCanvas) -> usize {
        if self.custom_shapes.contains(&canvas.id()) {
            CUSTOM_SHAPE
        } else {
            shape_index(canvas.settings().size)
        }
    }
}

#[cfg(test)]
impl CanvasSection {
    /// The set shown, once read.
    pub(super) fn shown(&self) -> Option<&CanvasSet> {
        self.shown.as_ref()
    }

    /// The line under the section.
    pub(super) fn notice(&self) -> Option<&CanvasNotice> {
        self.notice.as_ref()
    }

    /// Whether Custom is picked.
    pub(super) fn custom_open(&self) -> bool {
        self.custom_open
    }

    /// The width, height and rate fields of `id`, once made.
    pub(super) fn inputs(&self, id: CanvasId) -> Option<[Entity<TextInput>; 3]> {
        self.fields
            .iter()
            .find(|fields| fields.id == id)
            .map(|fields| fields.inputs().map(Entity::clone))
    }
}

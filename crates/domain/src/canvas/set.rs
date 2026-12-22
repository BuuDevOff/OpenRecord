//! The canvases of a profile and which of them are enabled (ADR-0130).
//!
//! A [`CanvasSet`] holds one to [`MAX_CANVASES`] canvases. Each has its
//! own [`CanvasSettings`] (mode, size, frame rate and output color), so a
//! PC canvas at 2560×1440 and 60 fps can sit beside a Mobile canvas at
//! 1080×1920 and 30 fps. Each is enabled or not; a disabled canvas keeps
//! its settings and scenes but nothing may run on it.
//!
//! The [`CanvasSetup`] is read from what is enabled: PC only, Mobile only,
//! Dual (one PC and one Mobile canvas) or Custom (anything else). Picking
//! PC only, Mobile only or Dual enables those canvases and disables the
//! others, adding a standard PC or Mobile canvas when the set has none.
//!
//! Rules, checked on every change, so a set is never invalid:
//!
//! - every canvas passes [`check_size`], [`check_frame_rate`] and
//!   [`check_color`], and its shape fits its mode ([`check_shape`]);
//! - names are 1 to [`MAX_CANVAS_NAME_BYTES`] bytes, without control
//!   characters, and unique;
//! - identifiers are unique;
//! - at least one canvas is enabled.

use std::fmt;

use openrecord_media_core::{ColorSpace, FrameRate};
use thiserror::Error;

use super::format::{
    check_color, check_frame_rate, check_size, AspectPreset, CanvasColorError, CanvasRateError,
    CanvasSizeError,
};
use super::{Canvas, CanvasMode, Size};
use crate::ids::CanvasId;

/// Most canvases a set holds. With the standalone preview that makes five
/// consumers of one capture, the most today's capture pool covers
/// (ADR-0061, section 2).
pub const MAX_CANVASES: usize = 4;
/// Longest canvas name, in bytes.
pub const MAX_CANVAS_NAME_BYTES: usize = 64;

/// What a canvas draws at and encodes with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CanvasSettings {
    /// Orientation mode.
    pub mode: CanvasMode,
    /// Resolution.
    pub size: Size,
    /// Frame rate the canvas paces at.
    pub frame_rate: FrameRate,
    /// Color of the encoded output.
    pub color: ColorSpace,
}

impl CanvasSettings {
    /// Settings of a canvas of `preset` at its default size, in SDR
    /// BT.709.
    #[must_use]
    pub const fn preset(preset: AspectPreset, frame_rate: FrameRate) -> Self {
        Self {
            mode: preset.mode(),
            size: preset.default_size(),
            frame_rate,
            color: ColorSpace::BT709_SDR,
        }
    }

    /// The standard PC canvas: 1920×1080 at 60 fps.
    #[must_use]
    pub const fn standard_pc() -> Self {
        Self::preset(AspectPreset::Widescreen, FrameRate::FPS_60)
    }

    /// The standard Mobile canvas: 1080×1920 at 60 fps.
    #[must_use]
    pub const fn standard_mobile() -> Self {
        Self::preset(AspectPreset::Vertical, FrameRate::FPS_60)
    }

    /// Check every rule a canvas's settings follow.
    pub fn check(&self) -> Result<(), CanvasError> {
        check_size(self.size)?;
        check_frame_rate(self.frame_rate)?;
        check_color(self.color)?;
        check_shape(self.mode, self.size)
    }
}

/// Check that `size` has the shape `mode` asks for: wider than tall for
/// PC, taller than wide for Mobile, as wide as tall for Square, anything
/// for Custom.
pub fn check_shape(mode: CanvasMode, size: Size) -> Result<(), CanvasError> {
    let fits = match mode {
        CanvasMode::Pc => size.width > size.height,
        CanvasMode::Mobile => size.height > size.width,
        CanvasMode::Square => size.width == size.height,
        CanvasMode::Custom => true,
    };
    if fits {
        Ok(())
    } else {
        Err(CanvasError::ShapeMismatch {
            mode,
            width: size.width,
            height: size.height,
        })
    }
}

/// One canvas of a set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfiguredCanvas {
    id: CanvasId,
    name: String,
    settings: CanvasSettings,
    enabled: bool,
}

impl ConfiguredCanvas {
    /// A canvas as stored; [`CanvasSet::from_canvases`] checks it.
    #[must_use]
    pub fn new(
        id: CanvasId,
        name: impl Into<String>,
        settings: CanvasSettings,
        enabled: bool,
    ) -> Self {
        Self {
            id,
            name: name.into(),
            settings,
            enabled,
        }
    }

    /// Identifier.
    #[must_use]
    pub const fn id(&self) -> CanvasId {
        self.id
    }

    /// User-visible name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Settings.
    #[must_use]
    pub const fn settings(&self) -> CanvasSettings {
        self.settings
    }

    /// Whether the canvas may run.
    #[must_use]
    pub const fn enabled(&self) -> bool {
        self.enabled
    }

    /// The canvas as the rest of the domain describes it.
    #[must_use]
    pub fn canvas(&self) -> Canvas {
        Canvas {
            id: self.id,
            name: self.name.clone(),
            mode: self.settings.mode,
            size: self.settings.size,
            frame_rate: self.settings.frame_rate,
        }
    }
}

/// Which canvases are enabled, by name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CanvasSetup {
    /// One PC canvas and nothing else.
    PcOnly,
    /// One Mobile canvas and nothing else.
    MobileOnly,
    /// One PC and one Mobile canvas and nothing else.
    Dual,
    /// Any other combination: a Square or Custom canvas, or several
    /// canvases of one mode.
    Custom,
}

impl fmt::Display for CanvasSetup {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::PcOnly => "PC only",
            Self::MobileOnly => "Mobile only",
            Self::Dual => "PC and Mobile",
            Self::Custom => "Custom",
        })
    }
}

/// Why a canvas change is refused. The set is left as it was.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CanvasError {
    /// The size breaks a limit.
    #[error(transparent)]
    Size(#[from] CanvasSizeError),
    /// The frame rate breaks a limit.
    #[error(transparent)]
    Rate(#[from] CanvasRateError),
    /// The output color is not usable.
    #[error(transparent)]
    Color(#[from] CanvasColorError),
    /// The size does not have the shape of the mode.
    #[error("a {mode:?} canvas cannot be {width}×{height}")]
    ShapeMismatch {
        /// Mode of the canvas.
        mode: CanvasMode,
        /// Requested width.
        width: u32,
        /// Requested height.
        height: u32,
    },
    /// The name is empty or blank.
    #[error("a canvas needs a name")]
    NameEmpty,
    /// The name is longer than [`MAX_CANVAS_NAME_BYTES`].
    #[error("a canvas name is at most {MAX_CANVAS_NAME_BYTES} bytes")]
    NameTooLong,
    /// The name contains a control character.
    #[error("a canvas name cannot contain control characters")]
    NameControl,
    /// Another canvas has this name.
    #[error("another canvas already has this name")]
    DuplicateName,
    /// Two canvases have one identifier.
    #[error("{0} appears twice")]
    DuplicateId(CanvasId),
    /// No canvas has this identifier.
    #[error("{0} does not exist")]
    NotFound(CanvasId),
    /// The set would hold more than [`MAX_CANVASES`] canvases.
    #[error("at most {MAX_CANVASES} canvases")]
    TooMany,
    /// The set would hold no canvas.
    #[error("at least one canvas is needed")]
    Empty,
    /// No canvas would be enabled.
    #[error("at least one canvas must stay enabled")]
    NoneEnabled,
    /// [`CanvasSetup::Custom`] is read from the canvases, never picked.
    #[error("the custom setup comes from enabling canvases one by one")]
    CustomNotPickable,
}

/// The canvases of a profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CanvasSet {
    canvases: Vec<ConfiguredCanvas>,
    next_id: u64,
}

impl Default for CanvasSet {
    fn default() -> Self {
        Self::standard()
    }
}

impl CanvasSet {
    /// The set a new profile gets: a PC and a Mobile canvas, both enabled
    /// (Dual), at their standard settings.
    #[must_use]
    pub fn standard() -> Self {
        Self {
            canvases: vec![
                ConfiguredCanvas::new(
                    CanvasId::from_raw(1),
                    "PC",
                    CanvasSettings::standard_pc(),
                    true,
                ),
                ConfiguredCanvas::new(
                    CanvasId::from_raw(2),
                    "Mobile",
                    CanvasSettings::standard_mobile(),
                    true,
                ),
            ],
            next_id: 3,
        }
    }

    /// A set from stored canvases, in their order, after checking every
    /// rule.
    pub fn from_canvases(canvases: Vec<ConfiguredCanvas>) -> Result<Self, CanvasError> {
        if canvases.is_empty() {
            return Err(CanvasError::Empty);
        }
        if canvases.len() > MAX_CANVASES {
            return Err(CanvasError::TooMany);
        }
        for (index, canvas) in canvases.iter().enumerate() {
            canvas.settings.check()?;
            check_name(&canvas.name)?;
            let earlier = &canvases[..index];
            if earlier.iter().any(|other| other.id == canvas.id) {
                return Err(CanvasError::DuplicateId(canvas.id));
            }
            if earlier.iter().any(|other| other.name == canvas.name) {
                return Err(CanvasError::DuplicateName);
            }
        }
        if !canvases.iter().any(|canvas| canvas.enabled) {
            return Err(CanvasError::NoneEnabled);
        }
        let next_id = canvases
            .iter()
            .map(|canvas| canvas.id.get())
            .max()
            .map_or(1, |max| max.saturating_add(1));
        Ok(Self { canvases, next_id })
    }

    /// A set from stored canvases, as [`Self::from_canvases`], that gives
    /// the next added canvas the identifier `next_id`, or one past the
    /// highest stored identifier when that is higher. Storing
    /// [`Self::next_id`] beside the canvases keeps an identifier from
    /// coming back after its canvas was removed and the set saved.
    pub fn from_stored(canvases: Vec<ConfiguredCanvas>, next_id: u64) -> Result<Self, CanvasError> {
        let mut set = Self::from_canvases(canvases)?;
        set.next_id = set.next_id.max(next_id);
        Ok(set)
    }

    /// The raw identifier the next added canvas gets: higher than that of
    /// every canvas the set holds or held.
    #[must_use]
    pub const fn next_id(&self) -> u64 {
        self.next_id
    }

    /// Every canvas, in order.
    #[must_use]
    pub fn canvases(&self) -> &[ConfiguredCanvas] {
        &self.canvases
    }

    /// The canvas `id`.
    #[must_use]
    pub fn get(&self, id: CanvasId) -> Option<&ConfiguredCanvas> {
        self.canvases.iter().find(|canvas| canvas.id == id)
    }

    /// The enabled canvases, in order.
    pub fn enabled(&self) -> impl Iterator<Item = &ConfiguredCanvas> {
        self.canvases.iter().filter(|canvas| canvas.enabled)
    }

    /// Whether `id` exists and is enabled.
    #[must_use]
    pub fn is_enabled(&self, id: CanvasId) -> bool {
        self.get(id).is_some_and(ConfiguredCanvas::enabled)
    }

    /// The setup the enabled canvases make.
    #[must_use]
    pub fn setup(&self) -> CanvasSetup {
        let mut pc = 0_usize;
        let mut mobile = 0_usize;
        let mut other = 0_usize;
        for canvas in self.enabled() {
            match canvas.settings.mode {
                CanvasMode::Pc => pc += 1,
                CanvasMode::Mobile => mobile += 1,
                CanvasMode::Square | CanvasMode::Custom => other += 1,
            }
        }
        match (pc, mobile, other) {
            (1, 0, 0) => CanvasSetup::PcOnly,
            (0, 1, 0) => CanvasSetup::MobileOnly,
            (1, 1, 0) => CanvasSetup::Dual,
            _ => CanvasSetup::Custom,
        }
    }

    /// Enable the canvases of `setup` and disable the others. The first
    /// PC and the first Mobile canvas are the ones used; a standard one is
    /// added when the set has none. Returns the canvases added.
    pub fn apply_setup(&mut self, setup: CanvasSetup) -> Result<Vec<CanvasId>, CanvasError> {
        let modes: &[CanvasMode] = match setup {
            CanvasSetup::PcOnly => &[CanvasMode::Pc],
            CanvasSetup::MobileOnly => &[CanvasMode::Mobile],
            CanvasSetup::Dual => &[CanvasMode::Pc, CanvasMode::Mobile],
            CanvasSetup::Custom => return Err(CanvasError::CustomNotPickable),
        };
        let mut next = self.clone();
        let mut keep = Vec::with_capacity(modes.len());
        let mut added = Vec::new();
        for &mode in modes {
            let found = next
                .canvases
                .iter()
                .find(|canvas| canvas.settings.mode == mode)
                .map(ConfiguredCanvas::id);
            let id = if let Some(id) = found {
                id
            } else {
                let (name, settings) = match mode {
                    CanvasMode::Mobile => ("Mobile", CanvasSettings::standard_mobile()),
                    _ => ("PC", CanvasSettings::standard_pc()),
                };
                let name = next.free_name(name);
                let id = next.add(&name, settings, true)?;
                added.push(id);
                id
            };
            keep.push(id);
        }
        for canvas in &mut next.canvases {
            canvas.enabled = keep.contains(&canvas.id);
        }
        *self = next;
        Ok(added)
    }

    /// Add a canvas at the end and return its identifier.
    pub fn add(
        &mut self,
        name: &str,
        settings: CanvasSettings,
        enabled: bool,
    ) -> Result<CanvasId, CanvasError> {
        if self.canvases.len() >= MAX_CANVASES {
            return Err(CanvasError::TooMany);
        }
        settings.check()?;
        let name = self.checked_name(name, None)?;
        let id = CanvasId::from_raw(self.next_id);
        self.next_id = self.next_id.saturating_add(1);
        self.canvases
            .push(ConfiguredCanvas::new(id, name, settings, enabled));
        Ok(id)
    }

    /// Remove the canvas `id`. The last canvas, and the last enabled one,
    /// cannot be removed.
    pub fn remove(&mut self, id: CanvasId) -> Result<ConfiguredCanvas, CanvasError> {
        let index = self.index(id)?;
        if self.canvases.len() == 1 {
            return Err(CanvasError::Empty);
        }
        if self.canvases[index].enabled && self.enabled().count() == 1 {
            return Err(CanvasError::NoneEnabled);
        }
        Ok(self.canvases.remove(index))
    }

    /// Enable or disable the canvas `id`. The last enabled canvas cannot
    /// be disabled.
    pub fn set_enabled(&mut self, id: CanvasId, enabled: bool) -> Result<(), CanvasError> {
        let index = self.index(id)?;
        if !enabled && self.canvases[index].enabled && self.enabled().count() == 1 {
            return Err(CanvasError::NoneEnabled);
        }
        self.canvases[index].enabled = enabled;
        Ok(())
    }

    /// Rename the canvas `id`.
    pub fn rename(&mut self, id: CanvasId, name: &str) -> Result<(), CanvasError> {
        let index = self.index(id)?;
        let name = self.checked_name(name, Some(id))?;
        self.canvases[index].name = name;
        Ok(())
    }

    /// Replace the settings of the canvas `id`.
    pub fn set_settings(
        &mut self,
        id: CanvasId,
        settings: CanvasSettings,
    ) -> Result<(), CanvasError> {
        let index = self.index(id)?;
        settings.check()?;
        self.canvases[index].settings = settings;
        Ok(())
    }

    /// Change the size of the canvas `id`, keeping its mode.
    pub fn set_size(&mut self, id: CanvasId, size: Size) -> Result<(), CanvasError> {
        let settings = CanvasSettings {
            size,
            ..self.settings_of(id)?
        };
        self.set_settings(id, settings)
    }

    /// Change the frame rate of the canvas `id`.
    pub fn set_frame_rate(
        &mut self,
        id: CanvasId,
        frame_rate: FrameRate,
    ) -> Result<(), CanvasError> {
        let settings = CanvasSettings {
            frame_rate,
            ..self.settings_of(id)?
        };
        self.set_settings(id, settings)
    }

    /// Change the output color of the canvas `id`.
    pub fn set_color(&mut self, id: CanvasId, color: ColorSpace) -> Result<(), CanvasError> {
        let settings = CanvasSettings {
            color,
            ..self.settings_of(id)?
        };
        self.set_settings(id, settings)
    }

    /// Give the canvas `id` a preset's shape at that preset's default
    /// size; its mode follows the preset.
    pub fn set_preset(&mut self, id: CanvasId, preset: AspectPreset) -> Result<(), CanvasError> {
        let settings = CanvasSettings {
            mode: preset.mode(),
            size: preset.default_size(),
            ..self.settings_of(id)?
        };
        self.set_settings(id, settings)
    }

    fn settings_of(&self, id: CanvasId) -> Result<CanvasSettings, CanvasError> {
        self.get(id)
            .map(ConfiguredCanvas::settings)
            .ok_or(CanvasError::NotFound(id))
    }

    fn index(&self, id: CanvasId) -> Result<usize, CanvasError> {
        self.canvases
            .iter()
            .position(|canvas| canvas.id == id)
            .ok_or(CanvasError::NotFound(id))
    }

    /// `name` trimmed, after checking it and that no canvas other than
    /// `except` has it.
    fn checked_name(&self, name: &str, except: Option<CanvasId>) -> Result<String, CanvasError> {
        let name = name.trim();
        check_name(name)?;
        let taken = self
            .canvases
            .iter()
            .any(|canvas| Some(canvas.id) != except && canvas.name == name);
        if taken {
            return Err(CanvasError::DuplicateName);
        }
        Ok(name.to_owned())
    }

    /// `base`, or `base 2`, `base 3`… the first no canvas has.
    fn free_name(&self, base: &str) -> String {
        let taken = |name: &str| self.canvases.iter().any(|canvas| canvas.name == name);
        if !taken(base) {
            return base.to_owned();
        }
        // A set holds at most MAX_CANVASES names, so one of the first
        // MAX_CANVASES + 1 numbers is free.
        (2..=MAX_CANVASES + 1)
            .map(|n| format!("{base} {n}"))
            .find(|name| !taken(name))
            .unwrap_or_else(|| base.to_owned())
    }
}

fn check_name(name: &str) -> Result<(), CanvasError> {
    if name.trim().is_empty() {
        return Err(CanvasError::NameEmpty);
    }
    if name.len() > MAX_CANVAS_NAME_BYTES {
        return Err(CanvasError::NameTooLong);
    }
    if name.chars().any(char::is_control) {
        return Err(CanvasError::NameControl);
    }
    Ok(())
}

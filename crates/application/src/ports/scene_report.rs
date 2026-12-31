//! What an import made of each thing of another program's file (ADR-0457).
//!
//! An adapter gives one [`ImportLine`] for every scene, group, source and
//! filter it met, whether it was brought or not, and for what it knows to
//! be there and never brings. Names are the user's own: shown, never
//! logged. No address, no path and no value of a setting is in a line.

use openrecord_domain::plugin::PluginId;

/// What became of one thing of the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ImportState {
    /// Brought as it was.
    Compatible,
    /// Brought, the same result by another way.
    Converted,
    /// Brought without something: the reasons say what.
    Partly,
    /// Not brought: a plugin of Open Record stands for it.
    PluginNeeded,
    /// Not brought.
    NotSupported,
}

impl ImportState {
    /// Every state, the best first.
    pub const ALL: [Self; 5] = [
        Self::Compatible,
        Self::Converted,
        Self::Partly,
        Self::PluginNeeded,
        Self::NotSupported,
    ];
}

/// What a line is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ImportedThing {
    /// A scene.
    Scene,
    /// A group of a scene.
    Group,
    /// A source, a device of sound among them.
    Source,
    /// A filter of a source, of a group or of a scene.
    Filter,
    /// The keyboard shortcuts of a scene or of a source.
    Shortcuts,
    /// A transition.
    Transition,
    /// A script.
    Script,
}

/// Something that was lost, or why a thing was not brought.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ImportReason {
    /// The display, the window or the camera was not found here.
    Target,
    /// Its file, its address or its text could not be used.
    Content,
    /// It captures a sound: sounds are set in the mixer.
    Sound,
    /// It changes a sound: effects are set in the mixer.
    SoundEffect,
    /// Its volume, its balance, its delay or that it was muted.
    Volume,
    /// No scene that was brought shows it.
    Unused,
    /// An item names it and the file does not hold it.
    Missing,
    /// What it was on was not brought.
    OwnerLeftOut,
    /// It was on a scene or on a group, where there are no filters here.
    NotOnSource,
    /// A blend mode, or how it is computed.
    Blend,
    /// A way to enlarge or to reduce.
    Scaling,
    /// "Never larger than the source".
    Bounds,
    /// The crop or the box of a group.
    GroupBox,
    /// The effect played when an item appears or goes.
    ItemTransition,
    /// Scenes shown inside this one, which made a circle or went too deep.
    Nested,
    /// Folders of items.
    Folders,
    /// More than Open Record holds.
    TooMany,
    /// The font of a text.
    Font,
    /// A crop that was turned off.
    CropOff,
    /// A crop that says a size and a place, not edges.
    CropBySize,
    /// A mask that adds or multiplies an image.
    MaskKind,
    /// How strongly it acts was never compared.
    Strength,
    /// Settings Open Record does not read: the line names them.
    Settings,
    /// Open Record never brings this from another program.
    NeverBrought,
}

/// One thing of the file, and what became of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportLine {
    /// Its name, as the user gave it.
    pub name: String,
    /// Its kind, as the other program calls it; empty when it has none.
    pub id: String,
    /// What it is.
    pub thing: ImportedThing,
    /// For a filter, the name of what it is on.
    pub of: Option<String>,
    /// What became of it.
    pub state: ImportState,
    /// What was lost, or why nothing was brought.
    pub reasons: Vec<ImportReason>,
    /// The settings that were not read, as the other program names them.
    pub settings: Vec<String>,
    /// The plugin of Open Record that stands for it. Whether it exists is
    /// for the registry to say.
    pub plugin: Option<PluginId>,
}

impl ImportLine {
    /// Add `reason`, once. What was brought whole is then brought in part.
    pub fn lose(&mut self, reason: ImportReason) {
        if !self.reasons.contains(&reason) {
            self.reasons.push(reason);
        }
        if matches!(self.state, ImportState::Compatible | ImportState::Converted) {
            self.state = ImportState::Partly;
        }
    }
}

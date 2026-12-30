//! The video filters of the plugins that run, for the sources of the scenes
//! (ADR-0451), and the reading of a picture that is on the graphics card.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use openrecord_domain::ids::SourceId;
use openrecord_domain::plugin::PluginId;
use openrecord_media_core::VideoFrame;

use super::plugin_sounds::PluginSoundSource;

/// Longest side of a picture handed to a filter; a larger one is made
/// smaller first.
pub const LONG_SIDE: u32 = 1920;

/// Its shortest side at most.
pub const SHORT_SIDE: u32 = 1080;

/// A picture to filter: red, green, blue and straight alpha, a byte each,
/// row after row from the top without padding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RgbaPicture {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// `width` x `height` x 4 bytes.
    pub rgba: Vec<u8>,
}

/// Why a picture was not filtered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FilterRefusal {
    /// The plugin does not run, or stopped before it answered.
    NotRunning,
    /// It did not answer in time, or filters too many sources.
    Behind,
}

/// What plugins do to the pictures of the sources.
pub trait PluginFilters: Send + Sync + fmt::Debug {
    /// The installed plugins that filter pictures. Reads files: not for the
    /// thread of the interface.
    fn filters(&self) -> Vec<PluginSoundSource>;

    /// Which process of `plugin` filters pictures now, by a number never
    /// used twice; `None` while none does. Returns at once.
    fn filtering(&self, plugin: &PluginId) -> Option<u64>;

    /// Have `plugin` filter `picture` of the source `place`, handed over at
    /// `time` on a clock that only goes forward. Waits at most `patience`:
    /// not for a thread that draws.
    ///
    /// # Errors
    ///
    /// [`FilterRefusal`] when it did not.
    fn filter(
        &self,
        plugin: &PluginId,
        place: u32,
        picture: RgbaPicture,
        time: Duration,
        patience: Duration,
    ) -> Result<RgbaPicture, FilterRefusal>;

    /// The source `place` is not filtered any more: `plugin` can forget it.
    fn end_filter(&self, plugin: &PluginId, place: u32);

    /// Count a time `plugin` was so late that a source was shown without
    /// its filter.
    fn count_late_filter(&self, plugin: &PluginId);
}

/// Reads pictures of the graphics card into memory.
pub trait CardPictures: Send + Sync + fmt::Debug {
    /// A reader for the thread that asks, with what it keeps from one
    /// picture to the next.
    fn reader(&self) -> Box<dyn CardReader>;
}

/// Reads the pictures of one source.
pub trait CardReader {
    /// `frame` in memory; `None` when it cannot be read. May wait for the
    /// card: not for a thread that draws, which it must not hold up either.
    fn read(&mut self, frame: &VideoFrame) -> Option<VideoFrame>;
}

/// How the filter of a source goes, while a view shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FilterStanding {
    /// The source is shown filtered, or is about to be.
    Filtering,
    /// No filtered picture came for a while: it is shown as it is.
    Late,
    /// Its pictures are on the graphics card and cannot be read there: it is
    /// shown as it is.
    Unreadable,
}

/// The filters plugins offer, and how they go, for the interface.
pub trait SourceFilterOffers: Send + Sync + fmt::Debug {
    /// The installed plugins that filter pictures. Reads files: not for the
    /// thread of the interface.
    fn filters(&self) -> Vec<PluginSoundSource>;

    /// How `plugin` filters `source` of the collection open now; `None`
    /// when no view shows it filtered or its plugin does not run.
    fn standing(&self, source: SourceId, plugin: &PluginId) -> Option<FilterStanding>;
}

/// No plugin filters anything: a build or a test without a plugin host.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoSourceFilters;

impl NoSourceFilters {
    /// It, shared.
    #[must_use]
    pub fn shared() -> Arc<dyn SourceFilterOffers> {
        Arc::new(Self)
    }
}

impl SourceFilterOffers for NoSourceFilters {
    fn filters(&self) -> Vec<PluginSoundSource> {
        Vec::new()
    }

    fn standing(&self, _: SourceId, _: &PluginId) -> Option<FilterStanding> {
        None
    }
}

//! The sources a view shows filtered by plugins (ADR-0451).
//!
//! A view says at each layout which of its layers have such a filter
//! ([`Inputs::frames_for`]); what comes back filtered is taken as the
//! frames of the sources are, once a round. A view without one asks for
//! nothing.

use std::collections::HashMap;

use openrecord_domain::ids::SourceId;
use openrecord_domain::plugin::PluginId;
use openrecord_domain::scene::LayerEffects;
use openrecord_media_core::VideoFrame;

use super::sized::SizedColors;
use super::{frame_size, Input, Inputs};
use crate::services::card_effects::EffectsNow;
use crate::services::filtered_sources::{FilterView, FilteredKey, FilteredSources};
use crate::services::scene_sources::layers::FrameInfo;

/// The filtered sources of one view.
#[derive(Default)]
pub(super) struct Filtered {
    /// `None` for a view without plugins.
    view: Option<FilterView>,
    /// What the view shows, and the picture of each; `None` for one shown
    /// as it is.
    shown: Vec<(FilteredKey, Option<VideoFrame>)>,
    /// The colors with an effect on the graphics card.
    colors: SizedColors,
}

impl Filtered {
    /// Whether the view shows a source with such a filter whose plugin
    /// runs. One that is off gives no picture: a view of it may rest.
    pub(super) fn any(&self) -> bool {
        let Some(view) = &self.view else {
            return false;
        };
        self.shown.iter().any(|(key, _)| view.runs(key))
    }

    /// Offer the frames of `entries` and take what came back; `true` when
    /// that changes what is shown.
    pub(super) fn poll(&mut self, entries: &HashMap<SourceId, Input>) -> bool {
        let Some(view) = &self.view else {
            return false;
        };
        let mut changed = false;
        for (key, shown) in &mut self.shown {
            let now = picture(view, key, entries);
            changed |= !same(shown.as_ref(), now.as_ref());
            *shown = now;
        }
        changed
    }

    /// Show exactly the sources of `keys` from now on.
    fn show(&mut self, keys: Vec<FilteredKey>, entries: &HashMap<SourceId, Input>) {
        let Some(view) = &self.view else {
            return;
        };
        let mut before = std::mem::take(&mut self.shown);
        self.shown = keys
            .into_iter()
            .map(|key| {
                let known = before.iter().position(|(shown, _)| *shown == key);
                known.map_or_else(
                    || {
                        let now = picture(view, &key, entries);
                        (key.clone(), now)
                    },
                    |at| before.swap_remove(at),
                )
            })
            .collect();
    }
}

/// The source of `key` filtered, when it has a picture.
fn picture(
    view: &FilterView,
    key: &FilteredKey,
    entries: &HashMap<SourceId, Input>,
) -> Option<VideoFrame> {
    let frame = entries.get(&key.source)?.frame.as_ref()?;
    view.show(key, frame)
}

/// Whether both are the same picture in the same memory.
fn same(one: Option<&VideoFrame>, other: Option<&VideoFrame>) -> bool {
    match (one, other) {
        (None, None) => true,
        (Some(VideoFrame::Cpu { data: one, .. }), Some(VideoFrame::Cpu { data: other, .. })) => {
            std::sync::Arc::ptr_eq(one, other)
        }
        _ => false,
    }
}

/// Where the frame of each layer is among those given to a renderer.
pub(crate) struct Placed {
    sources: HashMap<SourceId, FrameInfo>,
    filtered: Vec<(SourceId, Vec<PluginId>, FrameInfo)>,
    /// The colors at their own size, for the layers with an effect.
    colors: Vec<(SourceId, FrameInfo)>,
    card: EffectsNow,
}

impl Placed {
    /// The frame of `source` for a layer with `effects`: filtered when its
    /// plugins gave one, as it is otherwise; a color at its own size for an
    /// effect.
    pub(crate) fn of(&self, source: SourceId, effects: &LayerEffects) -> Option<FrameInfo> {
        let frame = self.sources.get(&source)?;
        let mut filtered = self.filtered.iter();
        let found = filtered
            .find(|(of, plugins, _)| *of == source && self.card.programs(effects).eq(plugins));
        if let Some((_, _, filtered)) = found {
            return Some(*filtered);
        }
        let mut colors = self.colors.iter();
        let color = colors.find(|(of, _)| *of == source && self.card.draws(effects));
        Some(color.map_or(*frame, |(_, color)| *color))
    }
}

impl Inputs {
    /// The same inputs, filtering sources with the plugins of `filtered`,
    /// for a view `on_air` or not (ADR-0451).
    #[must_use]
    pub(crate) fn with_filtered_sources(
        mut self,
        filtered: Option<&FilteredSources>,
        on_air: bool,
    ) -> Self {
        self.filtered.view = filtered.map(|filtered| filtered.view(on_air));
        self
    }

    /// The frames to draw `layers`, each a source and its effects, the
    /// filtered ones after those of the sources, and where each is. The
    /// plugins of `card` are effects: no program filters for them.
    pub(crate) fn frames_for<'a>(
        &mut self,
        layers: impl Iterator<Item = (SourceId, &'a LayerEffects)>,
        card: &EffectsNow,
    ) -> (Vec<VideoFrame>, Placed) {
        let mut keys: Vec<FilteredKey> = Vec::new();
        let mut drawn: Vec<SourceId> = Vec::new();
        for (source, effects) in layers {
            if card.draws(effects) && !drawn.contains(&source) {
                drawn.push(source);
            }
            let plugins: Vec<PluginId> = card.programs(effects).cloned().collect();
            if plugins.is_empty() {
                continue;
            }
            let key = FilteredKey {
                opened: self.opened,
                source,
                plugins,
            };
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
        self.filtered.show(keys, &self.entries);
        let (mut frames, sources) = self.frames();
        let mut filtered = Vec::new();
        for (key, frame) in &self.filtered.shown {
            let Some(frame) = frame else {
                continue;
            };
            let info = FrameInfo {
                index: frames.len(),
                size: frame_size(frame),
                uniform: false,
            };
            filtered.push((key.source, key.plugins.clone(), info));
            frames.push(frame.clone());
        }
        let mut colors = Vec::new();
        for (source, frame) in self.filtered.colors.show(&drawn, &self.entries) {
            let info = FrameInfo {
                index: frames.len(),
                size: frame_size(frame),
                uniform: false,
            };
            colors.push((source, info));
            frames.push(frame.clone());
        }
        let placed = Placed {
            sources,
            filtered,
            colors,
            card: card.clone(),
        };
        (frames, placed)
    }
}

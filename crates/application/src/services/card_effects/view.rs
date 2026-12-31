//! The effects as one view of the scenes draws them: whose past each reads,
//! which files it needs, and what it costs (ADR-0467).

use std::collections::{BTreeSet, HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use openrecord_domain::ids::SceneItemId;
use openrecord_domain::plugin::settings::SettingValues;
use openrecord_domain::plugin::PluginId;
use openrecord_domain::scene::{LayerEffects, PluginFilter, SourceFilter};

use super::{lock, Files, ItemEffect, Shared, State};
use crate::ports::compositor::{
    effect_to_stop, EffectCost, EffectMemory, EffectProgram, EffectRun, LayerFilter,
};

/// How often a view looks at what its effects cost.
const LOOKED_EVERY: Duration = Duration::from_secs(1);

/// How long after turning one off it looks again.
const AFTER_A_STOP: Duration = Duration::from_secs(4);

/// One view of the scenes. Dropped, the files only it needed are let go.
pub(crate) struct EffectsView {
    shared: Arc<Shared>,
    id: u64,
    opened: u64,
    moment: u64,
    /// The files of the user's shaders its layers run.
    files: BTreeSet<Files>,
    kept: Arc<Mutex<Costs>>,
    look_at: Instant,
    /// The time from one picture to the next.
    interval: Duration,
    /// Its effects that were not drawn, as last said.
    undrawn: HashSet<ItemEffect>,
}

/// What the effects of a view cost, by the owner of each.
type Costs = HashMap<u64, Cost>;

#[derive(Debug)]
struct Cost {
    of: ItemEffect,
    settings: SettingValues,
    times: Arc<EffectCost>,
    /// The last picture it was in.
    moment: u64,
    /// It was left out of it, as its picture is not there.
    without_picture: bool,
}

impl Drop for EffectsView {
    fn drop(&mut self) {
        self.shared.want(self.id, &BTreeSet::new());
        self.not_drawn(HashSet::new());
    }
}

impl EffectsView {
    pub(super) fn new(shared: Arc<Shared>, id: u64) -> Self {
        Self {
            shared,
            id,
            opened: 0,
            moment: 0,
            files: BTreeSet::new(),
            kept: Arc::default(),
            look_at: Instant::now() + LOOKED_EVERY,
            interval: Duration::from_millis(16),
            undrawn: HashSet::new(),
        }
    }

    /// The scenes are those of the collection `opened`: an item of another
    /// with the same number has no past of its own here.
    pub(crate) const fn follow_collection(&mut self, opened: u64) {
        self.opened = opened;
    }

    /// One picture comes each `interval` from now on.
    pub(crate) const fn paced_at(&mut self, interval: Duration) {
        self.interval = interval;
    }

    /// The effects for one picture made of layers with `effects`, those of
    /// both scenes of a transition.
    pub(crate) fn begin<'a>(
        &mut self,
        effects: impl Iterator<Item = &'a LayerEffects>,
    ) -> EffectsNow {
        let at = Instant::now();
        if at >= self.look_at {
            self.look_at = at + LOOKED_EVERY;
            self.look(at);
        }
        self.moment += 1;
        let state = self.shared.state();
        let files: BTreeSet<Files> = effects
            .flat_map(|effects| &effects.filters)
            .filter_map(|filter| match filter {
                SourceFilter::Plugin(made) => state.files(made),
                _ => None,
            })
            .collect();
        if files != self.files {
            self.shared.want(self.id, &files);
            self.files = files;
        }
        EffectsNow {
            state,
            at,
            view: self.id,
            opened: self.opened,
            moment: self.moment,
            kept: Arc::clone(&self.kept),
        }
    }

    /// The filters of the last picture were run, or `failed`. Its effects are
    /// then said not to be drawn.
    pub(crate) fn ran(&mut self, failed: bool) {
        let undrawn = lock(&self.kept)
            .values()
            .filter(|cost| cost.moment == self.moment && (failed || cost.without_picture))
            .map(|cost| cost.of.clone())
            .collect();
        self.not_drawn(undrawn);
    }

    fn not_drawn(&mut self, undrawn: HashSet<ItemEffect>) {
        if undrawn == self.undrawn {
            return;
        }
        self.undrawn.clone_from(&undrawn);
        self.shared.change(|state| {
            if undrawn.is_empty() {
                state.undrawn.remove(&self.id);
            } else {
                state.undrawn.insert(self.id, undrawn);
            }
            true
        });
    }

    /// Turn the slowest effect of the last picture off when it leaves the
    /// view no time for its frames.
    fn look(&mut self, at: Instant) {
        let mut kept = lock(&self.kept);
        kept.retain(|_, cost| cost.moment == self.moment);
        let drawn: Vec<(&u64, &Cost)> = kept.iter().collect();
        let costs = drawn.iter().map(|(_, cost)| &*cost.times);
        let Some(place) = effect_to_stop(costs, self.interval) else {
            return;
        };
        let owner = *drawn[place].0;
        if let Some(cost) = kept.remove(&owner) {
            drop(kept);
            self.shared.stop(cost.of, cost.settings);
            self.look_at = at + AFTER_A_STOP;
        }
    }
}

/// The effects at one moment, for one picture of one view.
#[derive(Debug, Clone)]
pub(crate) struct EffectsNow {
    state: Arc<State>,
    at: Instant,
    view: u64,
    opened: u64,
    moment: u64,
    kept: Arc<Mutex<Costs>>,
}

impl EffectsNow {
    /// None, for a view without them.
    #[cfg(test)]
    pub(crate) fn none() -> Self {
        Self {
            state: Arc::default(),
            at: Instant::now(),
            view: 0,
            opened: 0,
            moment: 0,
            kept: Arc::default(),
        }
    }

    /// The plugins of `effects` that are programs (ADR-0451), in order.
    pub(crate) fn programs<'a>(
        &'a self,
        effects: &'a LayerEffects,
    ) -> impl Iterator<Item = &'a PluginId> {
        let effect = |plugin: &&PluginId| self.state.table.contains_key(*plugin);
        effects.plugins().filter(move |plugin| !effect(plugin))
    }

    /// Whether a layer with `effects` has an effect that is ready.
    pub(crate) fn draws(&self, effects: &LayerEffects) -> bool {
        effects.filters.iter().any(|filter| {
            matches!(filter, SourceFilter::Plugin(made) if self.state.program(made).is_some())
        })
    }

    /// The path of the picture `filter` reads, if the user chose one.
    pub(crate) fn picture_of<'a>(&self, filter: &'a PluginFilter) -> Option<&'a String> {
        let on = self.state.table.get(&filter.plugin)?.on.as_ref()?;
        let key = &on.description.picture()?.key;
        filter.settings.get(key).filter(|path| !path.is_empty())
    }

    /// The filters to draw for the layer of the item at the end of `path`,
    /// which has `effects`. `picture_at` finds a picture among the sources
    /// by its file. A mask without its picture is left out, and so is an
    /// effect that is not ready or was turned off. `None` when such an effect
    /// hides its source: the layer is not drawn.
    pub(crate) fn chain(
        &self,
        path: &[SceneItemId],
        effects: &LayerEffects,
        picture_at: &dyn Fn(&str) -> Option<usize>,
    ) -> Option<Vec<LayerFilter>> {
        let mut chain = Vec::with_capacity(effects.filters.len());
        for (at, filter) in effects.filters.iter().enumerate() {
            chain.extend(match filter {
                SourceFilter::Plugin(made) => {
                    let before = effects.filters[..at].iter();
                    let same = |other: &&SourceFilter| {
                        matches!(other, SourceFilter::Plugin(other) if other.plugin == made.plugin)
                    };
                    let place = before.filter(same).count();
                    let effect = self.effect(path, made, place, picture_at);
                    if effect.is_none() && self.state.hides(made) {
                        return None;
                    }
                    effect
                }
                SourceFilter::ImageMask(mask) => {
                    LayerFilter::from_scene(filter, mask.file.as_deref().and_then(picture_at))
                }
                _ => LayerFilter::from_scene(filter, None),
            });
        }
        Some(chain)
    }

    /// What `filter`, number `place` of its plugin on the item, draws now.
    fn effect(
        &self,
        path: &[SceneItemId],
        filter: &PluginFilter,
        place: usize,
        picture_at: &dyn Fn(&str) -> Option<usize>,
    ) -> Option<LayerFilter> {
        let on = self.state.table.get(&filter.plugin)?.on.as_ref()?;
        let program = self.state.program(filter)?;
        let of = ItemEffect {
            opened: self.opened,
            item: *path.last()?,
            plugin: filter.plugin.clone(),
            place,
        };
        if self.state.stopped.get(&of) == Some(&filter.settings) {
            return None;
        }
        let owner = self.owner(path, &of);
        let mut run = EffectRun::of(Arc::clone(program), &on.description, &filter.settings);
        if run.moves {
            run.time = self.at.saturating_duration_since(on.since).as_secs_f32();
        }
        let picture = self.picture_of(filter);
        run.picture = picture.and_then(|path| picture_at(path));
        // It hides by its picture perhaps: without it, nothing would be.
        let without_picture = run.hides && picture.is_some() && run.picture.is_none();
        run.actions = on.presses.at(self.at);
        run.memory = memory(program, owner, self.moment);
        run.cost = self.cost(owner, of, filter, without_picture);
        (!without_picture).then(|| LayerFilter::Effect(Box::new(run)))
    }

    /// Names one effect of one item in this view.
    fn owner(&self, path: &[SceneItemId], of: &ItemEffect) -> u64 {
        let mut hasher = DefaultHasher::new();
        (self.view, path, of).hash(&mut hasher);
        hasher.finish()
    }

    fn cost(
        &self,
        owner: u64,
        of: ItemEffect,
        filter: &PluginFilter,
        without_picture: bool,
    ) -> Arc<EffectCost> {
        let mut kept = lock(&self.kept);
        let entry = kept.entry(owner).or_insert_with(|| Cost {
            of,
            settings: SettingValues::new(),
            times: Arc::default(),
            moment: 0,
            without_picture,
        });
        entry.without_picture = without_picture;
        if entry.settings != filter.settings {
            // Other values take another time.
            entry.settings.clone_from(&filter.settings);
            entry.times = Arc::default();
        }
        entry.moment = self.moment;
        Arc::clone(&entry.times)
    }
}

/// Whose past `program` reads, if it reads one.
fn memory(program: &EffectProgram, owner: u64, moment: u64) -> Option<EffectMemory> {
    program
        .remembers
        .is_some()
        .then_some(EffectMemory { owner, moment })
}

/// Whether a layer of `chains` has to be drawn again though nothing else
/// changed.
pub(crate) fn any_moves(chains: &[Vec<LayerFilter>]) -> bool {
    let moving = |filter: &LayerFilter| match filter {
        LayerFilter::Effect(run) => run.restless(),
        _ => false,
    };
    chains.iter().flatten().any(moving)
}

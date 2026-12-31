//! The effects of plugins on the graphics card, ready to draw (ADR-0467).
//!
//! Every view of the scenes shares one [`CardEffects`]. It reads the
//! installed effects again at each [`refresh`](CardEffects::refresh), which
//! the plugin host asks for when a plugin is turned on, off, changed or
//! removed, and has the shaders of those turned on compiled. Both take a
//! thread of their own, which ends when there is nothing left to do: a view
//! never waits, it draws the source without an effect that is not ready.
//!
//! A view takes one [`EffectsNow`] per picture, so that every layer of it,
//! and both scenes of a transition, have the same moment. An effect that
//! does not move for the values of its item is always given the time 0: its
//! picture is then the same as the last one, and is not composed again
//! (ADR-0429).
//!
//! The program of an effect stays the same one while its files do: what
//! draws keeps its shaders by it.

use std::collections::BTreeMap;
use std::fmt;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};
use std::task::{Context, Poll};
use std::time::Instant;

use futures::channel::mpsc;
use futures::Stream;
use openrecord_domain::plugin::effect::EffectDescription;
use openrecord_domain::plugin::settings::SettingValues;
use openrecord_domain::plugin::PluginId;
use openrecord_domain::scene::{LayerEffects, PluginFilter, SourceFilter};
use tracing::warn;

use crate::ports::card_effects::{CardEffectPlugins, EffectSource, InstalledEffect};
use crate::ports::compositor::{EffectCompiler, EffectProgram, EffectRun, LayerFilter};

#[cfg(test)]
mod tests;

/// Where an effect stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EffectStanding {
    /// It is drawn.
    Ready,
    /// Its shaders are being made ready.
    Preparing,
    /// The plugin is turned off.
    Off,
    /// A shader does not run: why, for the plugin's author.
    Failed(String),
    /// This system draws no effect of a plugin.
    NotHere,
}

/// An installed effect, for the interface.
#[derive(Debug, Clone, PartialEq)]
pub struct OfferedEffect {
    /// The plugin.
    pub plugin: PluginId,
    /// Its name.
    pub name: String,
    /// Where it stands.
    pub standing: EffectStanding,
    /// What the user sets on it, while the plugin is turned on.
    pub description: Option<Arc<EffectDescription>>,
}

/// An effect turned on.
#[derive(Debug, Clone)]
struct Loaded {
    source: Arc<EffectSource>,
    description: Arc<EffectDescription>,
    /// `None` while it is compiled.
    program: Option<Result<Arc<EffectProgram>, String>>,
    /// When it was turned on: its time counts from there.
    since: Instant,
}

#[derive(Debug, Clone)]
struct Entry {
    name: String,
    on: Option<Loaded>,
}

/// The installed effects.
type Table = BTreeMap<PluginId, Entry>;

/// The effects of the app's plugins. Cheap to clone: every clone is the
/// same.
#[derive(Clone)]
pub struct CardEffects {
    shared: Arc<Shared>,
}

struct Shared {
    plugins: Arc<dyn CardEffectPlugins>,
    /// `None` on a system that draws no effect.
    compiler: Option<Arc<dyn EffectCompiler>>,
    table: RwLock<Arc<Table>>,
    /// Grows with each change of the table.
    generation: AtomicU64,
    work: Mutex<Work>,
    watchers: Mutex<Vec<mpsc::Sender<()>>>,
}

#[derive(Debug, Default)]
struct Work {
    /// The plugins changed since they were read.
    asked: bool,
    /// The thread runs.
    working: bool,
}

impl fmt::Debug for CardEffects {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CardEffects").finish_non_exhaustive()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// No plugin at all.
#[derive(Debug)]
struct NoPlugins;

impl CardEffectPlugins for NoPlugins {
    fn card_effects(&self) -> Vec<InstalledEffect> {
        Vec::new()
    }
}

impl Default for CardEffects {
    /// Without a plugin: a build or a test without a plugin host.
    fn default() -> Self {
        Self::new(Arc::new(NoPlugins), None)
    }
}

impl CardEffects {
    /// The effects of `plugins`, whose shaders `compiler` makes ready;
    /// without one, this system draws none. Reads nothing until
    /// [`refresh`](Self::refresh).
    #[must_use]
    pub fn new(
        plugins: Arc<dyn CardEffectPlugins>,
        compiler: Option<Arc<dyn EffectCompiler>>,
    ) -> Self {
        Self {
            shared: Arc::new(Shared {
                plugins,
                compiler,
                table: RwLock::default(),
                generation: AtomicU64::new(0),
                work: Mutex::default(),
                watchers: Mutex::default(),
            }),
        }
    }

    /// The plugins changed: read them again and make ready what is new, on
    /// a thread of its own. Returns at once.
    pub fn refresh(&self) {
        let mut work = lock(&self.shared.work);
        work.asked = true;
        if work.working {
            return;
        }
        let shared = Arc::clone(&self.shared);
        let started = std::thread::Builder::new()
            .name("effect-compile".into())
            .spawn(move || shared.work());
        match started {
            Ok(_) => work.working = true,
            Err(error) => warn!(%error, "the effects of plugins are not read: no thread"),
        }
    }

    /// The effects as they are now, for one picture.
    #[must_use]
    pub fn now(&self) -> EffectsNow {
        EffectsNow {
            table: self.shared.table(),
            at: Instant::now(),
        }
    }

    /// A number that grows when an effect is ready, fails, or goes.
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.shared.generation.load(Ordering::Acquire)
    }

    /// Be told of each growth of [`generation`](Self::generation).
    #[must_use]
    pub fn changes(&self) -> EffectChanges {
        // No buffer: the one sender has one slot, where wakes merge.
        let (sender, receiver) = mpsc::channel(0);
        lock(&self.shared.watchers).push(sender);
        EffectChanges { receiver }
    }

    /// The installed effects, by name.
    #[must_use]
    pub fn offered(&self) -> Vec<OfferedEffect> {
        let here = self.shared.compiler.is_some();
        let table = self.shared.table();
        let mut offered: Vec<OfferedEffect> = table
            .iter()
            .map(|(plugin, entry)| OfferedEffect {
                plugin: plugin.clone(),
                name: entry.name.clone(),
                standing: entry.standing(here),
                description: entry.on.as_ref().map(|on| Arc::clone(&on.description)),
            })
            .collect();
        offered.sort_by(|a, b| (&a.name, &a.plugin).cmp(&(&b.name, &b.plugin)));
        offered
    }
}

impl Entry {
    fn standing(&self, here: bool) -> EffectStanding {
        match &self.on {
            _ if !here => EffectStanding::NotHere,
            None => EffectStanding::Off,
            Some(on) => match &on.program {
                None => EffectStanding::Preparing,
                Some(Ok(_)) => EffectStanding::Ready,
                Some(Err(why)) => EffectStanding::Failed(why.clone()),
            },
        }
    }
}

impl Shared {
    fn table(&self) -> Arc<Table> {
        Arc::clone(&self.table.read().unwrap_or_else(PoisonError::into_inner))
    }

    fn put(&self, table: Table) {
        *self.table.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(table);
        self.generation.fetch_add(1, Ordering::Release);
        lock(&self.watchers).retain_mut(|watcher| match watcher.try_send(()) {
            Ok(()) => true,
            Err(error) => !error.is_disconnected(),
        });
    }

    /// The thread: read and compile until nothing more was asked.
    fn work(self: Arc<Self>) {
        loop {
            {
                let mut work = lock(&self.work);
                if !work.asked {
                    work.working = false;
                    return;
                }
                work.asked = false;
            }
            self.read();
            while let Some(plugin) = self.next_to_compile() {
                self.compile(&plugin);
                if lock(&self.work).asked {
                    // It may be off already.
                    break;
                }
            }
        }
    }

    /// The table of the plugins as they are now. An effect whose files did
    /// not change keeps its program and its time.
    fn read(&self) {
        let before = self.table();
        let mut changed = false;
        let mut table = Table::new();
        for InstalledEffect { plugin, name, on } in self.plugins.card_effects() {
            let known = before.get(&plugin);
            let on = on.map(|source| {
                let kept = known.and_then(|entry| entry.on.as_ref());
                match kept.filter(|kept| *kept.source == source) {
                    Some(kept) => kept.clone(),
                    None => {
                        changed = true;
                        Loaded {
                            description: Arc::new(source.description.clone()),
                            source: Arc::new(source),
                            program: None,
                            since: Instant::now(),
                        }
                    }
                }
            });
            changed |= known.is_none_or(|k| k.name != name || k.on.is_some() != on.is_some());
            table.insert(plugin, Entry { name, on });
        }
        if changed || table.len() != before.len() {
            self.put(table);
        }
    }

    fn next_to_compile(&self) -> Option<PluginId> {
        self.compiler.as_ref()?;
        let table = self.table();
        let waits = |entry: &Entry| entry.on.as_ref().is_some_and(|on| on.program.is_none());
        let found = table.iter().find(|(_, entry)| waits(entry));
        found.map(|(plugin, _)| plugin.clone())
    }

    fn compile(&self, plugin: &PluginId) {
        let Some(compiler) = &self.compiler else {
            return;
        };
        let mut table = Table::clone(&self.table());
        let Some(on) = table.get_mut(plugin).and_then(|entry| entry.on.as_mut()) else {
            return;
        };
        let code: Result<Vec<_>, String> = on
            .source
            .shaders
            .iter()
            .map(|shader| compiler.compile(shader))
            .collect();
        if let Err(why) = &code {
            warn!(plugin = %plugin, %why, "an effect does not run");
        }
        on.program = Some(code.map(|code| {
            Arc::new(EffectProgram {
                passes: on.description.passes.clone(),
                moves: on.description.moves,
                code,
            })
        }));
        // Only this thread changes the table.
        self.put(table);
    }
}

/// The effects at one moment.
#[derive(Debug, Clone)]
pub struct EffectsNow {
    table: Arc<Table>,
    at: Instant,
}

impl EffectsNow {
    /// None, for a view without them.
    #[must_use]
    pub fn none() -> Self {
        Self {
            table: Arc::default(),
            at: Instant::now(),
        }
    }

    /// Whether `plugin` is an effect, turned on or not. The other plugins
    /// that filter are programs (ADR-0451).
    #[must_use]
    pub fn has(&self, plugin: &PluginId) -> bool {
        self.table.contains_key(plugin)
    }

    /// The plugins of `effects` that are programs, in order.
    pub(crate) fn programs<'a>(
        &'a self,
        effects: &'a LayerEffects,
    ) -> impl Iterator<Item = &'a PluginId> {
        effects.plugins().filter(|plugin| !self.has(plugin))
    }

    /// What `filter` draws now; `None` while it is not ready, and for a
    /// plugin that is not an effect.
    #[must_use]
    pub fn layer(&self, filter: &PluginFilter) -> Option<LayerFilter> {
        let on = self.table.get(&filter.plugin)?.on.as_ref()?;
        let program = on.program.as_ref()?.as_ref().ok()?;
        let time = if moves(&on.description, &filter.settings) {
            self.at.saturating_duration_since(on.since).as_secs_f32()
        } else {
            0.0
        };
        Some(LayerFilter::Effect(Box::new(EffectRun {
            program: Arc::clone(program),
            params: on.description.params(&filter.settings),
            time,
        })))
    }

    /// The filter to draw for `filter` of an item, `mask` being the place
    /// of its mask image, if it has one.
    pub(crate) fn filter(&self, filter: &SourceFilter, mask: Option<usize>) -> Option<LayerFilter> {
        match filter {
            SourceFilter::Plugin(made) => self.layer(made),
            _ => LayerFilter::from_scene(filter, mask),
        }
    }
}

/// Whether the effect described moves for an item with these `values`.
const fn moves(description: &EffectDescription, _values: &SettingValues) -> bool {
    description.moves
}

/// Whether a layer of `chains` changes with time.
pub(crate) fn any_moves(chains: &[Vec<LayerFilter>]) -> bool {
    let moving = |filter: &LayerFilter| match filter {
        LayerFilter::Effect(run) => run.program.moves,
        _ => false,
    };
    chains.iter().flatten().any(moving)
}

/// Tells of changes, from [`CardEffects::changes`]. It ends when the
/// effects are gone.
#[derive(Debug)]
pub struct EffectChanges {
    receiver: mpsc::Receiver<()>,
}

impl Stream for EffectChanges {
    type Item = ();

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<()>> {
        Pin::new(&mut self.receiver).poll_next(cx)
    }
}

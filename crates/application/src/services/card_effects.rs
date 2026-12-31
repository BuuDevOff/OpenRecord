//! The effects of plugins on the graphics card, ready to draw (ADR-0467).
//!
//! Every view of the scenes shares one [`CardEffects`]. It reads the
//! installed effects again at each [`refresh`](CardEffects::refresh), which
//! the plugin host asks for when a plugin is turned on, off, changed or
//! removed, and has the shaders of those turned on compiled, with those of
//! the files the user chose. Both take a thread of their own: a view never
//! waits, it draws the source without an effect that is not ready. The
//! thread ends when nothing is left to do; while a view runs a file of the
//! user's it looks every [`FILES_LOOKED_EVERY`] whether the file changed.
//!
//! A view takes one [`EffectsNow`] per picture, so that every layer of it,
//! and both scenes of a transition, have the same moment. An effect that
//! does not move for the values of its item is always given the time 0: its
//! picture is then the same as the last one, and is not composed again
//! (ADR-0429).
//!
//! The program of an effect stays the same one while its files do: what
//! draws keeps its shaders by it.
//!
//! An effect may hide its source while it cannot be drawn, whatever the
//! reason: a blur over an address must not show it. The item is then in no
//! view.
//!
//! An effect too slow for a view on one item is turned off there, in every
//! view, until the user changes its values or asks to try again.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError, RwLock};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use futures::channel::mpsc;
use futures::{Stream, StreamExt as _};
use openrecord_domain::ids::SceneItemId;
use openrecord_domain::plugin::effect::EffectDescription;
use openrecord_domain::plugin::settings::SettingValues;
use openrecord_domain::plugin::PluginId;
use openrecord_domain::scene::PluginFilter;
use tracing::warn;

pub(crate) use self::hiding::{filtered, hides};
use self::presses::Presses;
pub(crate) use self::view::{any_moves, EffectsNow, EffectsView};
use crate::ports::card_effects::{CardEffectPlugins, EffectSource, FileStamp, InstalledEffect};
use crate::ports::compositor::{EffectCompiler, EffectProgram};
use crate::services::plugin_actions::{NewAction, Offering, PluginActions};

mod hiding;
mod presses;
#[cfg(test)]
mod tests;
mod view;

/// How often the files of the user's shaders are looked at while a view
/// runs them.
const FILES_LOOKED_EVERY: Duration = Duration::from_secs(1);

/// Where an effect stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EffectStanding {
    /// It is drawn.
    Ready,
    /// Its shaders are being made ready.
    Preparing,
    /// The plugin is turned off.
    Off,
    /// A shader does not run: why, for who wrote it.
    Failed(String),
    /// The user has not chosen the file of its shader.
    NoFile,
    /// The file of its shader is not there, is no text or is too long.
    FileUnreadable,
    /// It took the graphics card too long on this item, and was turned off.
    TooSlow,
    /// A view failed to draw it, or could not read its picture.
    NotDrawn,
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
    /// What the user sets on it, while the plugin is turned on.
    pub description: Option<Arc<EffectDescription>>,
    /// How it describes itself, turned on or not.
    pub known: Option<Arc<EffectDescription>>,
}

/// One effect of one item of a scene.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ItemEffect {
    /// The collection the item is of, by the scene service's `opened()`.
    pub opened: u64,
    /// The item.
    pub item: SceneItemId,
    /// The plugin.
    pub plugin: PluginId,
    /// How many effects of the same plugin come before it on the item.
    pub place: usize,
}

/// A shader made ready.
type Code = Arc<[u8]>;

/// An effect turned on.
#[derive(Debug, Clone)]
struct Loaded {
    source: Arc<EffectSource>,
    description: Arc<EffectDescription>,
    /// The shaders of its package, by place, `None` for those of the user;
    /// `None` while they are compiled.
    code: Option<Result<Vec<Option<Code>>, String>>,
    /// What runs when no pass needs a file of the user's.
    program: Option<Arc<EffectProgram>>,
    /// When it was turned on: its time counts from there.
    since: Instant,
    presses: Arc<Presses>,
    /// Keeps its actions offered.
    _offering: Option<Arc<Offering>>,
}

#[derive(Debug, Clone)]
struct Entry {
    name: String,
    /// How it describes itself, turned on or not.
    described: Option<Arc<EffectDescription>>,
    on: Option<Loaded>,
}

/// What an effect needs of the user to run, for the values of one item.
#[derive(Debug)]
enum Needs {
    /// Nothing: the passes that are not left out run its own shaders.
    Nothing,
    /// These files.
    Files(Files),
    /// A file that is not chosen.
    AFile,
}

/// An effect with the files its shaders come from, by the place of each. The
/// path is empty for a shader that only passes left out run.
type Files = (PluginId, Vec<String>);

/// An effect that runs files of the user's.
#[derive(Debug, Clone)]
struct UserProgram {
    /// The effect it was made for.
    source: Arc<EffectSource>,
    stamps: Vec<Option<FileStamp>>,
    made: Result<Arc<EffectProgram>, EffectStanding>,
}

/// What the views read. Replaced whole at each change.
#[derive(Debug, Clone, Default)]
struct State {
    /// The installed effects.
    table: BTreeMap<PluginId, Entry>,
    /// Those that run files of the user's.
    users: BTreeMap<Files, UserProgram>,
    /// Those too slow, with the values they had.
    stopped: HashMap<ItemEffect, SettingValues>,
    /// Those each view failed to draw.
    undrawn: HashMap<u64, HashSet<ItemEffect>>,
}

impl State {
    /// What `filter` needs of the user; `None` unless the effect is on.
    fn needs(&self, filter: &PluginFilter) -> Option<Needs> {
        let on = self.table.get(&filter.plugin)?.on.as_ref()?;
        let mut files = Vec::new();
        for (shader, key) in &on.description.user_shaders {
            if !on.description.runs(*shader, &filter.settings) {
                files.push(String::new());
                continue;
            }
            match filter.settings.get(key).filter(|file| !file.is_empty()) {
                Some(file) => files.push(file.clone()),
                None => return Some(Needs::AFile),
            }
        }
        Some(if files.iter().all(String::is_empty) {
            Needs::Nothing
        } else {
            Needs::Files((filter.plugin.clone(), files))
        })
    }

    /// Whether the source of `filter` is hidden while it cannot run: as its
    /// plugin says, or last said when it is not known any more.
    fn hides(&self, filter: &PluginFilter) -> bool {
        let entry = self.table.get(&filter.plugin);
        let described = entry.and_then(|entry| entry.described.as_ref());
        described.map_or(filter.hides, |described| {
            described.hides_in(&filter.settings)
        })
    }

    /// The files `filter` runs; `None` without one, or before they are all
    /// chosen.
    fn files(&self, filter: &PluginFilter) -> Option<Files> {
        match self.needs(filter)? {
            Needs::Files(files) => Some(files),
            Needs::Nothing | Needs::AFile => None,
        }
    }

    /// What `filter` runs, when it is ready.
    fn program(&self, filter: &PluginFilter) -> Option<&Arc<EffectProgram>> {
        match self.needs(filter)? {
            Needs::Nothing => self
                .table
                .get(&filter.plugin)?
                .on
                .as_ref()?
                .program
                .as_ref(),
            Needs::Files(files) => self.users.get(&files)?.made.as_ref().ok(),
            Needs::AFile => None,
        }
    }
}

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
    /// Where the actions of effects are offered, once given.
    actions: OnceLock<Arc<PluginActions>>,
    state: RwLock<Arc<State>>,
    /// Grows with each change a view has to draw.
    generation: AtomicU64,
    views: AtomicU64,
    /// The files each view runs.
    wants: Mutex<HashMap<u64, BTreeSet<Files>>>,
    work: Mutex<Work>,
    asked: Condvar,
    watchers: Mutex<Vec<mpsc::Sender<()>>>,
}

#[derive(Debug, Default)]
struct Work {
    /// Something changed since the thread looked.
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

    fn stamp(&self, _: &str) -> Option<FileStamp> {
        None
    }

    fn shader(&self, _: &str) -> Option<Arc<str>> {
        None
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
                actions: OnceLock::new(),
                state: RwLock::default(),
                generation: AtomicU64::new(0),
                views: AtomicU64::new(0),
                wants: Mutex::default(),
                work: Mutex::default(),
                asked: Condvar::new(),
                watchers: Mutex::default(),
            }),
        }
    }

    /// Offer the actions of the effects in `actions` from the next
    /// [`refresh`](Self::refresh) on. The first call counts.
    pub fn offer_actions(&self, actions: Arc<PluginActions>) {
        let _ = self.shared.actions.set(actions);
    }

    /// The plugins changed: read them again and make ready what is new, on
    /// a thread of its own. Returns at once.
    pub fn refresh(&self) {
        self.shared.ask();
    }

    /// A view that draws them.
    pub(crate) fn view(&self) -> EffectsView {
        let id = self.shared.views.fetch_add(1, Ordering::Relaxed);
        EffectsView::new(Arc::clone(&self.shared), id)
    }

    /// A number that grows when a view has to draw again: an effect is
    /// ready, fails, goes, or was asked for an action.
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
        let state = self.shared.state();
        let mut offered: Vec<OfferedEffect> = state
            .table
            .iter()
            .map(|(plugin, entry)| OfferedEffect {
                plugin: plugin.clone(),
                name: entry.name.clone(),
                description: entry.on.as_ref().map(|on| Arc::clone(&on.description)),
                known: entry.described.clone(),
            })
            .collect();
        offered.sort_by(|a, b| (&a.name, &a.plugin).cmp(&(&b.name, &b.plugin)));
        offered
    }

    /// Where the effect `of`, with these `settings`, stands; `None` for a
    /// plugin that is not an effect.
    #[must_use]
    pub fn standing(&self, of: &ItemEffect, settings: &SettingValues) -> Option<EffectStanding> {
        let state = self.shared.state();
        let entry = state.table.get(&of.plugin)?;
        if self.shared.compiler.is_none() {
            return Some(EffectStanding::NotHere);
        }
        let Some(on) = &entry.on else {
            return Some(EffectStanding::Off);
        };
        match &on.code {
            None => return Some(EffectStanding::Preparing),
            Some(Err(why)) => return Some(EffectStanding::Failed(why.clone())),
            Some(Ok(_)) => {}
        }
        if state.stopped.get(of) == Some(settings) {
            return Some(EffectStanding::TooSlow);
        }
        let filter = PluginFilter {
            settings: settings.clone(),
            ..PluginFilter::new(of.plugin.clone())
        };
        let ready = || {
            if state.undrawn.values().any(|undrawn| undrawn.contains(of)) {
                EffectStanding::NotDrawn
            } else {
                EffectStanding::Ready
            }
        };
        let files = match state.needs(&filter)? {
            Needs::Nothing => return Some(ready()),
            Needs::AFile => return Some(EffectStanding::NoFile),
            Needs::Files(files) => files,
        };
        let made = state.users.get(&files).map(|user| &user.made);
        Some(match made {
            None => EffectStanding::Preparing,
            Some(Ok(_)) => ready(),
            Some(Err(why)) => why.clone(),
        })
    }

    /// Whether no view draws the source of `filter` while it cannot run.
    #[must_use]
    pub fn hides(&self, filter: &PluginFilter) -> bool {
        self.shared.state().hides(filter)
    }

    /// Draw the effect `of` again, whatever stopped it: too slow, a shader
    /// that did not run, or a plugin that was not there.
    pub fn try_again(&self, of: &ItemEffect) {
        self.shared.change(|state| {
            state.stopped.remove(of);
            let failed = |user: &UserProgram| user.made.is_err();
            state
                .users
                .retain(|(plugin, _), user| *plugin != of.plugin || !failed(user));
            let on = state.table.get_mut(&of.plugin).and_then(|e| e.on.as_mut());
            if let Some(on) = on.filter(|on| matches!(on.code, Some(Err(_)))) {
                on.code = None;
            }
            true
        });
        self.shared.ask();
    }
}

impl Shared {
    fn state(&self) -> Arc<State> {
        Arc::clone(&self.state.read().unwrap_or_else(PoisonError::into_inner))
    }

    /// Change the state, and tell the views when `change` says it did.
    fn change(&self, change: impl FnOnce(&mut State) -> bool) {
        let before;
        {
            let mut state = self.state.write().unwrap_or_else(PoisonError::into_inner);
            let mut next = State::clone(&state);
            if !change(&mut next) {
                return;
            }
            before = std::mem::replace(&mut *state, Arc::new(next));
        }
        // What goes with it may withdraw its actions: not under the lock.
        drop(before);
        self.tell();
    }

    /// Have every view draw again.
    fn tell(&self) {
        self.generation.fetch_add(1, Ordering::Release);
        lock(&self.watchers).retain_mut(|watcher| match watcher.try_send(()) {
            Ok(()) => true,
            Err(error) => !error.is_disconnected(),
        });
    }

    /// Have the thread look again, starting it when it does not run.
    fn ask(self: &Arc<Self>) {
        let mut work = lock(&self.work);
        work.asked = true;
        if work.working {
            self.asked.notify_one();
            return;
        }
        let shared = Arc::clone(self);
        let started = std::thread::Builder::new()
            .name("effect-compile".into())
            .spawn(move || shared.work());
        match started {
            Ok(_) => work.working = true,
            Err(error) => warn!(%error, "the effects of plugins are not read: no thread"),
        }
    }

    /// The view `id` runs `files` from now on.
    fn want(self: &Arc<Self>, id: u64, files: &BTreeSet<Files>) {
        {
            let mut wants = lock(&self.wants);
            let before = if files.is_empty() {
                wants.remove(&id).unwrap_or_default()
            } else {
                wants.insert(id, files.clone()).unwrap_or_default()
            };
            if before == *files {
                return;
            }
        }
        self.ask();
    }

    /// The effect `of` is too slow with these `settings`.
    fn stop(&self, of: ItemEffect, settings: SettingValues) {
        warn!(plugin = %of.plugin, "an effect takes the graphics card too long: it is turned off on one source");
        self.change(move |state| {
            // Those of another collection are not shown any more.
            state.stopped.retain(|other, _| other.opened == of.opened);
            state.stopped.insert(of, settings);
            true
        });
    }

    /// The thread: read and compile until nothing more is asked and no view
    /// runs a file of the user's.
    fn work(self: Arc<Self>) {
        let mut idle = false;
        loop {
            {
                let mut work = lock(&self.work);
                if !work.asked && idle {
                    let waited = self.asked.wait_timeout(work, FILES_LOOKED_EVERY);
                    work = waited.unwrap_or_else(PoisonError::into_inner).0;
                }
                let files = !lock(&self.wants).is_empty();
                if !work.asked && !files {
                    work.working = false;
                    return;
                }
                let asked = std::mem::take(&mut work.asked);
                drop(work);
                if asked {
                    self.read();
                }
            }
            while let Some(plugin) = self.next_to_compile() {
                self.compile(&plugin);
            }
            self.follow_files();
            idle = true;
        }
    }

    /// Read the plugins as they are now. An effect whose files did not
    /// change keeps its program, its time and what was asked of it.
    fn read(self: &Arc<Self>) {
        let installed = self.plugins.card_effects();
        self.change(|state| {
            let mut before = std::mem::take(&mut state.table);
            let count = before.len();
            let mut changed = false;
            for one in installed {
                let InstalledEffect {
                    plugin,
                    name,
                    described,
                    on,
                } = one;
                let known = before.remove(&plugin);
                let same_name = known.as_ref().is_some_and(|known| known.name == name);
                let was_on = known.as_ref().is_some_and(|known| known.on.is_some());
                changed |= !same_name || was_on != on.is_some();
                let described = described.map(Arc::new);
                match known.as_ref().map(|known| &known.described) {
                    Some(before) if *before == described => {}
                    _ => changed = true,
                }
                let mut kept = known.and_then(|known| known.on);
                let on = on.map(|source| match kept.take() {
                    Some(kept) if *kept.source == source => kept,
                    _ => {
                        changed = true;
                        self.loaded(&plugin, &name, source)
                    }
                });
                if on.is_none() {
                    state.stopped.retain(|of, _| of.plugin != plugin);
                }
                let entry = Entry {
                    name,
                    described,
                    on,
                };
                state.table.insert(plugin, entry);
            }
            changed || state.table.len() != count
        });
    }

    fn loaded(self: &Arc<Self>, plugin: &PluginId, name: &str, source: EffectSource) -> Loaded {
        let actions = &source.description.actions;
        let presses = Arc::new(Presses::new(actions, Arc::downgrade(self)));
        let offered: Vec<NewAction> = actions
            .iter()
            .map(|action| NewAction {
                action: action.id.clone(),
                label: action.label.clone(),
            })
            .collect();
        let table = self.actions.get().filter(|_| !offered.is_empty());
        let offering = table.filter(|_| self.compiler.is_some()).and_then(|table| {
            let target = Arc::clone(&presses);
            table.offer(plugin, name, offered, target)
        });
        Loaded {
            description: Arc::new(source.description.clone()),
            source: Arc::new(source),
            code: None,
            program: None,
            since: Instant::now(),
            presses,
            _offering: offering.map(Arc::new),
        }
    }

    fn next_to_compile(&self) -> Option<PluginId> {
        self.compiler.as_ref()?;
        let state = self.state();
        let waits = |entry: &Entry| entry.on.as_ref().is_some_and(|on| on.code.is_none());
        let found = state.table.iter().find(|(_, entry)| waits(entry));
        found.map(|(plugin, _)| plugin.clone())
    }

    /// Compile the shaders of the package of `plugin`.
    fn compile(&self, plugin: &PluginId) {
        let state = self.state();
        let on = state.table.get(plugin).and_then(|entry| entry.on.as_ref());
        let (Some(compiler), Some(on)) = (&self.compiler, on) else {
            return;
        };
        let shaders = on.source.shaders.iter().enumerate();
        let code: Result<Vec<_>, String> = shaders
            .map(|(place, shader)| {
                let users = on.description.user_shaders.contains_key(&place);
                (!users).then(|| compiler.compile(shader)).transpose()
            })
            .collect();
        if let Err(why) = &code {
            warn!(plugin = %plugin, %why, "an effect does not run");
        }
        // Without the shaders of the user, for when no pass runs one.
        let whole = code.as_ref().ok().map(|code| {
            let code = code.iter().map(|code| code.clone().unwrap_or_default());
            Arc::new(program(&on.description, code.collect()))
        });
        self.change(|state| {
            // Only this thread changes the table.
            let Some(on) = state.table.get_mut(plugin).and_then(|e| e.on.as_mut()) else {
                return false;
            };
            (on.code, on.program) = (Some(code), whole);
            true
        });
    }

    /// Compile the files the views run that are new or changed, and forget
    /// the others.
    fn follow_files(&self) {
        let wanted: BTreeSet<Files> = lock(&self.wants).values().flatten().cloned().collect();
        let state = self.state();
        if state.users.keys().any(|files| !wanted.contains(files)) {
            self.change(|state| {
                state.users.retain(|files, _| wanted.contains(files));
                true
            });
        }
        for files in wanted {
            let on = state
                .table
                .get(&files.0)
                .and_then(|entry| entry.on.as_ref());
            let Some(on) = on else { continue };
            let Some(Ok(code)) = &on.code else { continue };
            let stamps: Vec<_> = files.1.iter().map(|f| self.plugins.stamp(f)).collect();
            let same =
                |user: &UserProgram| Arc::ptr_eq(&user.source, &on.source) && user.stamps == stamps;
            if state.users.get(&files).is_some_and(same) {
                continue;
            }
            let made = self.compile_files(on, code, &files.1);
            let user = UserProgram {
                source: Arc::clone(&on.source),
                stamps,
                made,
            };
            self.change(|state| {
                state.users.insert(files, user);
                true
            });
        }
    }

    /// `on` with the shaders of `files` in the places of the user's.
    fn compile_files(
        &self,
        on: &Loaded,
        code: &[Option<Code>],
        files: &[String],
    ) -> Result<Arc<EffectProgram>, EffectStanding> {
        let compiler = self.compiler.as_ref().ok_or(EffectStanding::NotHere)?;
        let mut files = files.iter();
        let code: Result<Vec<_>, EffectStanding> = code
            .iter()
            .map(|ready| {
                if let Some(ready) = ready {
                    return Ok(Arc::clone(ready));
                }
                let file = files.next().ok_or(EffectStanding::FileUnreadable)?;
                if file.is_empty() {
                    return Ok(Code::default());
                }
                let text = self.plugins.shader(file);
                let text = text.ok_or(EffectStanding::FileUnreadable)?;
                compiler.compile(&text).map_err(EffectStanding::Failed)
            })
            .collect();
        Ok(Arc::new(program(&on.description, code?)))
    }
}

fn program(description: &EffectDescription, code: Vec<Code>) -> EffectProgram {
    EffectProgram {
        passes: description.passes.clone(),
        remembers: description.remembers,
        code,
    }
}

/// Tells of changes, from [`CardEffects::changes`]. It ends when the
/// effects are gone.
#[derive(Debug)]
pub struct EffectChanges {
    receiver: mpsc::Receiver<()>,
}

impl EffectChanges {
    /// Wait until something changed since the last call. `false` once the
    /// effects are gone.
    pub async fn changed(&mut self) -> bool {
        self.receiver.next().await.is_some()
    }
}

impl Stream for EffectChanges {
    type Item = ();

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<()>> {
        Pin::new(&mut self.receiver).poll_next(cx)
    }
}

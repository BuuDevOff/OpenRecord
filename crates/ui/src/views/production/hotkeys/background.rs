//! Shortcuts of the Production tab that work while Open Record is in the
//! background (ADR-0248, on top of ADR-0065 and ADR-0160).
//!
//! The Hotkeys page has a switch for each shortcut the tab can run with
//! its window behind others: Record, Save clip, the studio commands, the Instant
//! Delay shortcuts (TASK.md 17.10d) and those that show a scene. A shortcut
//! switched on is registered with the system through the
//! [`GlobalHotkeys`] port, on its current keys, and its presses reach the
//! Production view as [`BackgroundPress`] events. When the keys cannot
//! work in the background, or another program holds them, the page says
//! so in words.
//!
//! The shortcuts the user gives the actions of plugins are registered as
//! soon as they have keys (ADR-0462).
//!
//! One registration holds every shortcut switched on (the port takes one
//! at a time). A change of a switch or of the keys drops it and registers
//! the new set on the background executor, under a lock that makes
//! changes in a row take their turns; a change that a newer one overtook
//! registers nothing. A press wakes the one that reads the registration's
//! queue; without a press nothing runs (ADR-0431).

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use gpui::{Action, App, AppContext, Context, Entity, EventEmitter, Global, SharedString};
use openrecord_application::ports::global_hotkeys::{
    Chord, ChordKey, GlobalHotkeys, HotkeyBinding, HotkeyError, HotkeyId, HotkeyRegistration,
    HotkeyState, Modifiers, PressWake,
};
use openrecord_application::ports::preferences::ClipLength;
use openrecord_application::ports::preferences::{BackgroundHotkeys, PreferencesStore};

use super::custom::parse;
use super::keymap::{on_change, table};
use super::parts::Part;
use super::plugins;
use super::shortcut_label;
use super::sources;
use crate::locale::{say_with, Key, Sentence};
use crate::services::UiServices;
use crate::views::input_sign;
use crate::views::production::actions::{
    DelayDecrease, DelayEmergency, DelayIncrease, DelayOff, DelayOn, DelayPresetNext,
    DelayReturnToLive, HideInputs, SaveClip, SaveClip1, SaveClip2, SaveClip3, StudioCanvas,
    StudioSwap, StudioTransition, ToggleRecord, ToggleStudioMode,
};
use crate::views::production::delay_control::DelayShortcut;
use crate::views::production::studio::StudioBar;
use crate::views::production::{layer_shortcuts, scene_shortcuts, ProductionView};
use crate::views::settings::telemetry_consent::access_closed;

/// How soon the presses are read again when the registration was at work.
const RETRY: Duration = Duration::from_millis(40);

/// What became of a read of the presses.
enum Read {
    /// Every press queued was handed on.
    Done,
    /// The registration is being replaced: read again.
    Busy,
    /// The registration read is gone.
    Over,
}

/// The shortcuts the tab can run in the background: they act without
/// the window (Record, Save clip, the studio commands, the Instant Delay shortcuts
/// the scenes and the layers over them). The panels and the preview-only layout change the window,
/// which is behind.
pub fn offered(id: &str) -> bool {
    [
        ToggleRecord::name_for_type(),
        SaveClip::name_for_type(),
        SaveClip1::name_for_type(),
        SaveClip2::name_for_type(),
        SaveClip3::name_for_type(),
        ToggleStudioMode::name_for_type(),
        StudioTransition::name_for_type(),
        StudioSwap::name_for_type(),
        StudioCanvas::name_for_type(),
        HideInputs::name_for_type(),
    ]
    .contains(&id)
        || delay_shortcut(id).is_some()
        || scene_shortcuts::place(id).is_some()
        || layer_shortcuts::place(id).is_some()
}

/// The Instant Delay shortcut of the action `id`, if it is one.
fn delay_shortcut(id: &str) -> Option<DelayShortcut> {
    [
        (DelayOn::name_for_type(), DelayShortcut::On),
        (DelayOff::name_for_type(), DelayShortcut::Off),
        (DelayIncrease::name_for_type(), DelayShortcut::Increase),
        (DelayDecrease::name_for_type(), DelayShortcut::Decrease),
        (DelayPresetNext::name_for_type(), DelayShortcut::Preset),
        (DelayEmergency::name_for_type(), DelayShortcut::Emergency),
        (
            DelayReturnToLive::name_for_type(),
            DelayShortcut::ReturnToLive,
        ),
    ]
    .into_iter()
    .find_map(|(name, shortcut)| (name == id).then_some(shortcut))
}

/// Let the Production view run the shortcuts pressed while Open Record is
/// in the background, as their key bindings do in the window. The view
/// calls it as it is made.
pub fn attach(cx: &mut Context<'_, ProductionView>) {
    let shortcuts = BackgroundShortcuts::get(cx);
    cx.subscribe(&shortcuts, |view, _, press, cx| run(view, &press.0, cx))
        .detach();
}

/// Which clip the action `id` saves, if it saves one.
fn clip_length(id: &str) -> Option<ClipLength> {
    [
        (SaveClip::name_for_type(), ClipLength::Whole),
        (SaveClip1::name_for_type(), ClipLength::Short(0)),
        (SaveClip2::name_for_type(), ClipLength::Short(1)),
        (SaveClip3::name_for_type(), ClipLength::Short(2)),
    ]
    .into_iter()
    .find_map(|(name, length)| (name == id).then_some(length))
}

/// Run the action `id`, pressed in the background.
fn run(view: &mut ProductionView, id: &str, cx: &mut Context<'_, ProductionView>) {
    if id == HideInputs::name_for_type() {
        // Before anything else: it works whatever the window shows.
        return input_sign::toggle(cx);
    }
    if access_closed(cx) {
        return;
    }
    if id == ToggleRecord::name_for_type() {
        toggle_record(view, cx);
    } else if let Some(length) = clip_length(id) {
        view.run_clip(length, cx);
    } else if id == ToggleStudioMode::name_for_type() {
        view.studio.update(cx, StudioBar::toggle_mode);
    } else if id == StudioTransition::name_for_type() {
        view.studio.update(cx, StudioBar::transition);
    } else if id == StudioSwap::name_for_type() {
        view.studio.update(cx, StudioBar::swap);
    } else if id == StudioCanvas::name_for_type() {
        view.studio.update(cx, StudioBar::cycle_target);
    } else if let Some(shortcut) = delay_shortcut(id) {
        view.delay
            .update(cx, |control, cx| control.background_shortcut(shortcut, cx));
    } else if let Some(recording) = sources::at(&table(cx), id) {
        sources::toggle(recording, cx);
    } else if let Some(place) = scene_shortcuts::place(id) {
        scene_shortcuts::show(&view.scenes, place, cx);
    } else if let Some(place) = layer_shortcuts::place(id) {
        layer_shortcuts::toggle(place, cx);
    } else {
        // One that is gone, or that its plugin could not take, does nothing.
        let _ = plugins::ask(id, cx);
    }
}

/// Start or stop recording from the recorder's status read now: the
/// window behind others may not have read it for a while.
fn toggle_record(view: &ProductionView, cx: &mut Context<'_, ProductionView>) {
    let recorder = Arc::clone(&cx.global::<UiServices>().recorder);
    let actions = view.record.actions;
    cx.spawn(async move |this, cx| {
        let status = cx
            .background_executor()
            .spawn(async move { recorder.status() })
            .await;
        let _ = this.update(cx, |view, cx| {
            if view.record.apply_refresh(actions, status) {
                view.request_redraw(cx);
            }
            if let Some(action) = view.record.shortcut_action() {
                view.run_record(action, cx);
            }
        });
    })
    .detach();
}

/// Why keys cannot work in the background.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unfit {
    /// Not a letter, a digit or F1 to F24, or with no Ctrl or Alt.
    Keys,
    /// With the Windows key, which Windows keeps. The keys of a Mac and of
    /// Linux with Command or Super work in the background.
    WindowsKey,
    /// F12, which Windows keeps for its debugger.
    F12,
}

/// `keys` (GPUI syntax) as the system registers them, or why it cannot.
///
/// # Errors
///
/// Why the keys cannot work in the background.
pub fn chord(keys: &str) -> Result<Chord, Unfit> {
    let keystroke = parse(keys).ok_or(Unfit::Keys)?;
    let held = keystroke.modifiers;
    if held.function {
        return Err(Unfit::Keys);
    }
    let modifiers = Modifiers {
        control: held.control,
        alt: held.alt,
        shift: held.shift,
        platform: held.platform,
    };
    let key = keystroke.key.as_str();
    let key = match key.as_bytes() {
        [letter] if letter.is_ascii_lowercase() => ChordKey::Letter(letter.to_ascii_uppercase()),
        [digit] if digit.is_ascii_digit() => ChordKey::Digit(digit - b'0'),
        _ => match key.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()) {
            Some(number) if (1..=24).contains(&number) && !key.starts_with("f0") => {
                ChordKey::Function(number)
            }
            _ => return Err(Unfit::Keys),
        },
    };
    let chord = Chord { modifiers, key };
    if cfg!(windows) && modifiers.platform {
        Err(Unfit::WindowsKey)
    } else if cfg!(windows) && key == ChordKey::Function(12) {
        Err(Unfit::F12)
    } else if chord.is_allowed() {
        Ok(chord)
    } else {
        Err(Unfit::Keys)
    }
}

/// Where a shortcut switched on stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Standing {
    /// Being registered.
    Waiting,
    /// Works in the background.
    Active,
    /// Its keys cannot work in the background.
    Unfit(Unfit),
    /// Another program holds its keys.
    Taken,
    /// The system refused its keys.
    Refused,
    /// Nothing could be registered.
    Failed(HotkeyError),
}

impl Standing {
    /// What the Hotkeys page says under the shortcut, on `keys` (GPUI
    /// syntax); `None` once it works in the background.
    #[must_use]
    pub fn sentence(&self, keys: &str) -> Option<String> {
        let key = match self {
            Self::Active => return None,
            Self::Waiting => Key::HotkeysRegistering,
            Self::Unfit(Unfit::Keys) => Key::HotkeysUnfit,
            Self::Unfit(Unfit::WindowsKey) => Key::HotkeysWindowsKey,
            Self::Unfit(Unfit::F12) => Key::HotkeysF12,
            Self::Taken => Key::HotkeysHeldByOther,
            Self::Refused => Key::HotkeysRefused,
            Self::Failed(HotkeyError::Unavailable) => Key::HotkeysUnavailable,
            Self::Failed(HotkeyError::NeedsPermission) => Key::HotkeysNeedsPermission,
            Self::Failed(HotkeyError::Busy) => Key::HotkeysBusy,
            Self::Failed(HotkeyError::Failed) => Key::HotkeysNotRegistered,
        };
        Some(say_with(
            key,
            &[("keys", &shortcut_label(keys)), ("key", "Windows")],
        ))
    }
}

/// A shortcut pressed while it works in the background: the identifier
/// of its action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackgroundPress(pub SharedString);

/// The shortcuts switched on, their standing and the live registration.
pub struct BackgroundShortcuts {
    hotkeys: Arc<dyn GlobalHotkeys>,
    preferences: Arc<dyn PreferencesStore>,
    /// The actions switched on.
    on: BTreeSet<&'static str>,
    /// The one that hides the inputs works in the background whatever its
    /// switch says: a plugin sees them.
    hide_inputs: bool,
    /// Where each one switched on stands.
    standing: HashMap<SharedString, Standing>,
    /// What was asked of the system last: the action of each identifier,
    /// with its chord.
    asked: Vec<(SharedString, Chord)>,
    /// The registration, shared with the background executor, which
    /// replaces it one change at a time.
    held: Arc<Mutex<Held>>,
    /// Counts the registrations asked for; a result for an older one is
    /// dropped.
    generation: u64,
    /// A switch being saved.
    saving: bool,
    /// Why the last switch could not be saved.
    save_error: Option<Sentence>,
    /// The Hotkeys page is recording keys: nothing is registered, so that
    /// the keys pressed reach the window.
    held_back: bool,
}

/// The registration alive, if any, and the change that asked for it.
/// The background executor holds the lock while it drops the old one
/// and registers the new one, so the port never sees two at once and
/// changes made in a row take their turns.
#[derive(Default)]
pub(super) struct Held {
    generation: u64,
    registration: Option<HotkeyRegistration>,
}

/// What became of a change's registration.
enum Outcome {
    /// A newer change came first; this one asked nothing.
    Overtaken,
    /// Registered: what became of each chord, and what wakes the reader of
    /// their presses.
    Registered(Vec<(HotkeyId, HotkeyState)>, Option<PressWake>),
    /// Nothing could be registered.
    Failed(HotkeyError),
}

impl EventEmitter<BackgroundPress> for BackgroundShortcuts {}

/// The app's one [`BackgroundShortcuts`].
struct Shared(Entity<BackgroundShortcuts>);

impl Global for Shared {}

impl BackgroundShortcuts {
    /// The app's background shortcuts, made the first time over the
    /// ports of [`UiServices`]: the switches saved in the preferences are
    /// read and registered.
    pub fn get(cx: &mut App) -> Entity<Self> {
        if let Some(shared) = cx.try_global::<Shared>() {
            return shared.0.clone();
        }
        plugins::follow(cx);
        let (hotkeys, preferences) = cx.try_global::<UiServices>().map_or_else(
            || {
                let services = UiServices::in_memory();
                (services.global_hotkeys, services.preferences)
            },
            |services| {
                (
                    Arc::clone(&services.global_hotkeys),
                    Arc::clone(&services.preferences),
                )
            },
        );
        let saved = preferences.background_hotkeys().unwrap_or_default();
        let entity = cx.new(|cx| {
            on_change(cx, Self::refresh).detach();
            let mut shortcuts = Self {
                hotkeys,
                preferences,
                on: BTreeSet::new(),
                hide_inputs: false,
                standing: HashMap::new(),
                asked: Vec::new(),
                held: Arc::default(),
                generation: 0,
                saving: false,
                save_error: None,
                held_back: false,
            };
            shortcuts.on = table(cx)
                .rows_of(Part::Tab)
                .map(|(_, row)| row.id)
                .filter(|id| offered(id) && saved.contains(id))
                .collect();
            shortcuts.refresh(cx);
            shortcuts
        });
        cx.set_global(Shared(entity.clone()));
        entity
    }

    /// Whether `id` is switched on.
    #[must_use]
    pub fn is_on(&self, id: &str) -> bool {
        self.on.contains(id)
    }

    /// Whether `id` works in the background, or tries to.
    fn wanted(&self) -> BTreeSet<&'static str> {
        let mut wanted = self.on.clone();
        if self.hide_inputs {
            wanted.insert(HideInputs::name_for_type());
        }
        wanted
    }

    /// Have the shortcut that hides the inputs work in the background while
    /// `needed`, whatever its switch says (ADR-0461).
    pub(crate) fn keep_hide_inputs(&mut self, needed: bool, cx: &mut Context<'_, Self>) {
        if std::mem::replace(&mut self.hide_inputs, needed) != needed {
            self.refresh(cx);
        }
    }

    /// Where `id` stands, while it is switched on.
    #[must_use]
    pub fn standing(&self, id: &str) -> Option<&Standing> {
        self.standing.get(id)
    }

    /// A switch is being saved.
    #[must_use]
    pub fn is_saving(&self) -> bool {
        self.saving
    }

    /// Why the last switch could not be saved, if it could not.
    #[must_use]
    pub(crate) fn save_error(&self) -> Option<&Sentence> {
        self.save_error.as_ref()
    }

    /// Switch `id` on or off: saved first, off the UI thread, then
    /// registered. A failed save changes nothing and says why.
    pub fn set(&mut self, id: &'static str, on: bool, cx: &mut Context<'_, Self>) {
        self.set_all(&[id], on, cx);
    }

    /// The shortcuts of clips in the background: turned on with the clips,
    /// as their keys are pressed with a game in front.
    pub fn set_clips(&mut self, cx: &mut Context<'_, Self>) {
        self.set_all(
            &[
                SaveClip::name_for_type(),
                SaveClip1::name_for_type(),
                SaveClip2::name_for_type(),
                SaveClip3::name_for_type(),
            ],
            true,
            cx,
        );
    }

    /// [`Self::set`] for each of `ids`, saved once.
    fn set_all(&mut self, ids: &[&'static str], on: bool, cx: &mut Context<'_, Self>) {
        let mut next = self.on.clone();
        for id in ids.iter().copied().filter(|id| offered(id)) {
            if on {
                next.insert(id);
            } else {
                next.remove(id);
            }
        }
        if self.saving || next == self.on {
            return;
        }
        let mut saved = BackgroundHotkeys::new();
        for id in &next {
            saved.insert(id);
        }
        self.saving = true;
        self.save_error = None;
        cx.notify();
        let store = Arc::clone(&self.preferences);
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { store.save_background_hotkeys(&saved) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.saving = false;
                match result {
                    Ok(()) => {
                        this.on = next;
                        this.refresh(cx);
                    }
                    Err(error) => {
                        this.save_error = Some(
                            Sentence::new(Key::HotkeysSwitchNotSaved).with_reason("error", error),
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The registration, for a test to hold as a change at work does.
    #[cfg(test)]
    pub(super) fn held(&self) -> Arc<Mutex<Held>> {
        Arc::clone(&self.held)
    }

    /// While `hold` is true, give every key back to the window: the system
    /// hands a registered chord to its registration alone, so the Hotkeys
    /// page would never see it, and its shortcut would run instead. The
    /// shortcuts are registered again once `hold` is false.
    pub fn hold_back(&mut self, hold: bool, cx: &mut Context<'_, Self>) {
        if self.held_back == hold {
            return;
        }
        self.held_back = hold;
        if !hold {
            self.refresh(cx);
        } else if !self.asked.is_empty() {
            // The rows keep what they say meanwhile.
            self.asked.clear();
            self.register(cx);
        }
    }

    /// Register the shortcuts switched on, on their keys now, unless the
    /// system already holds exactly those or they are held back.
    fn refresh(&mut self, cx: &mut Context<'_, Self>) {
        if self.held_back {
            return;
        }
        let keys = table(cx);
        let mut standing = HashMap::new();
        let mut asked = Vec::new();
        let wanted = self.wanted();
        let own = wanted.iter().filter_map(|id| {
            let keys = keys.keys(id)?;
            Some((SharedString::new_static(id), keys))
        });
        // Those of the plugins work everywhere without a switch (ADR-0462).
        let theirs = keys.plugins().iter();
        let theirs = theirs.map(|one| (one.id.clone(), one.keys.as_str()));
        for (id, keys) in own.chain(theirs) {
            match chord(keys) {
                Ok(chord) => asked.push((id, chord)),
                Err(unfit) => {
                    standing.insert(id, Standing::Unfit(unfit));
                }
            }
        }
        // Those of the recordings of sources have no switch: one was given
        // keys to be started from anywhere (ADR-0465).
        for (place, source) in sources::PLACES.iter().zip(&keys.sources) {
            if let Ok(chord) = chord(&source.keys) {
                asked.push(((*place).into(), chord));
            }
        }
        if asked == self.asked {
            // Only the unfit ones may have changed.
            self.standing
                .retain(|_, state| !matches!(state, Standing::Unfit(_)));
            self.standing.extend(standing);
            cx.notify();
            return;
        }
        for (id, _) in &asked {
            standing.insert(id.clone(), Standing::Waiting);
        }
        self.standing = standing;
        self.asked = asked;
        cx.notify();
        self.register(cx);
    }

    /// Replace what the system holds by what is asked now, on the
    /// background executor.
    fn register(&mut self, cx: &mut Context<'_, Self>) {
        self.generation += 1;
        let generation = self.generation;
        let bindings: Vec<HotkeyBinding> = self
            .asked
            .iter()
            .enumerate()
            .filter_map(|(index, (id, chord))| {
                Some(HotkeyBinding {
                    id: HotkeyId(u16::try_from(index).ok()?),
                    description: id.to_string(),
                    chord: *chord,
                })
            })
            .collect();
        let hotkeys = Arc::clone(&self.hotkeys);
        let held = Arc::clone(&self.held);
        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move { replace(&held, generation, &*hotkeys, &bindings) })
                .await;
            let _ = this.update(cx, |this, cx| this.registered(generation, outcome, cx));
        })
        .detach();
    }

    /// What became of the registration numbered `generation`.
    fn registered(&mut self, generation: u64, outcome: Outcome, cx: &mut Context<'_, Self>) {
        if generation != self.generation {
            // A newer change asked for another set; its own result says
            // where things stand.
            return;
        }
        let (states, wake) = match outcome {
            Outcome::Overtaken => return,
            Outcome::Registered(states, wake) => (states, wake),
            Outcome::Failed(error) => {
                for (id, _) in &self.asked {
                    self.standing.insert(id.clone(), Standing::Failed(error));
                }
                // Nothing holds the chords: ask again at the next change.
                self.asked.clear();
                cx.notify();
                return;
            }
        };
        for (hotkey, state) in &states {
            let Some((id, _)) = self.asked.get(usize::from(hotkey.0)) else {
                continue;
            };
            let standing = match state {
                HotkeyState::Active { .. } => Standing::Active,
                HotkeyState::Taken => Standing::Taken,
                HotkeyState::Refused => Standing::Refused,
            };
            self.standing.insert(id.clone(), standing);
        }
        let any_active = states
            .iter()
            .any(|(_, state)| matches!(state, HotkeyState::Active { .. }));
        if let Some(mut wake) = wake.filter(|_| any_active) {
            // Reads the presses until a newer change replaces the
            // registration, first those that came before this.
            cx.spawn(async move |this, cx| loop {
                match this.update(cx, |this, cx| this.read_presses(generation, cx)) {
                    Ok(Read::Done) => {
                        if !wake.next().await {
                            break;
                        }
                    }
                    Ok(Read::Busy) => cx.background_executor().timer(RETRY).await,
                    Ok(Read::Over) | Err(_) => break,
                }
            })
            .detach();
        }
        cx.notify();
    }

    /// Hand every press queued since the last read to the Production view.
    /// While the background executor replaces the registration, the
    /// presses wait for the next read. Over once the registration of
    /// change `generation` is replaced: nothing more to read.
    fn read_presses(&mut self, generation: u64, cx: &mut Context<'_, Self>) -> Read {
        if generation != self.generation {
            return Read::Over;
        }
        let Ok(held) = self.held.try_lock() else {
            return Read::Busy;
        };
        let Some(registration) = held
            .registration
            .as_ref()
            .filter(|_| held.generation == generation)
        else {
            return Read::Busy;
        };
        let pressed: Vec<SharedString> = registration
            .pressed
            .try_iter()
            .filter_map(|hotkey| {
                self.asked
                    .get(usize::from(hotkey.0))
                    .map(|(id, _)| id.clone())
            })
            .collect();
        drop(held);
        for id in pressed {
            cx.emit(BackgroundPress(id));
        }
        Read::Done
    }
}

/// On the background executor: drop the registration held, then
/// register `bindings` for the change numbered `generation`, unless a
/// newer change came first. Nothing is registered for no binding.
fn replace(
    held: &Mutex<Held>,
    generation: u64,
    hotkeys: &dyn GlobalHotkeys,
    bindings: &[HotkeyBinding],
) -> Outcome {
    let mut held = held.lock().unwrap_or_else(PoisonError::into_inner);
    if held.generation > generation {
        return Outcome::Overtaken;
    }
    held.generation = generation;
    // The port takes one registration at a time: the old one goes first.
    held.registration = None;
    if bindings.is_empty() {
        return Outcome::Registered(Vec::new(), None);
    }
    match hotkeys.register(bindings) {
        Ok(mut registration) => {
            let states = registration.states.clone();
            let wake = registration.pressed.take_wake();
            held.registration = Some(registration);
            Outcome::Registered(states, wake)
        }
        Err(error) => Outcome::Failed(error),
    }
}

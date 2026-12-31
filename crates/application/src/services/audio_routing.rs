//! The audio routing service: edits, undo and redo, presets, persistence
//! and the engine plan (ADR-0021).
//!
//! The service keeps two documents:
//!
//! - the **applied** one, which is valid and what the engine runs. It is
//!   stored too, unless the last write failed
//!   ([`AudioRoutingService::unsaved`]);
//! - the **draft**, which every edit changes. After each edit the draft
//!   is validated: if it is valid it is stored first, then becomes the
//!   applied document and its plan is sent to the engine; if not, the
//!   issues are returned and the engine keeps the applied routing. An
//!   invalid routing therefore never reaches the engine or the disk. An
//!   edit that cannot be written, as on a full disk, reaches the engine
//!   all the same: a microphone muted while live must be silent, saved or
//!   not. The next edit writes it.
//!
//! Effect chains (ADR-0071) are edited through the same path: adding,
//! removing, moving and bypassing an effect, and changing its mix or
//! settings, are undoable edits of the draft. Values out of range are
//! refused before anything changes ([`AudioRoutingError::Effect`]).
//! Effect presets save a node's chain under a name and apply it to any
//! node as one such edit (`effect_presets.rs`).
//!
//! Undo and redo walk the draft's history (at most [`MAX_HISTORY`]
//! steps). The strip edits of one gesture, such as a fader drag or a held
//! key ([`EditGesture`]), make one undo step together
//! ([`AudioRoutingService::set_strip`]), and so do the trim edits of an
//! input ([`AudioRoutingService::set_input_trim`], ADR-0110) and the gain
//! edits of one connection
//! ([`AudioRoutingService::set_connection_gain`], the routing matrix's
//! crosspoints). Removing a destination's mix (the destination was deleted)
//! applies to both documents at once and clears the history, so an undo
//! cannot bring back the mix of a destination that no longer exists.
//!
//! Views that show the routing watch its changes
//! ([`AudioRoutingService::watch`], `changes.rs`) to follow edits made
//! elsewhere, and take their gesture numbers from the service
//! ([`AudioRoutingService::new_gesture`]) so that the gestures of two
//! views never merge.
//!
//! Every method may write the disk: call the service from a background
//! executor, never from the UI thread; `watch`, `revision` and
//! `new_gesture` are the exceptions.

use std::sync::{Arc, Mutex, PoisonError};

use openrecord_domain::audio_routing::limits::{
    is_valid_gain, is_valid_name, MAX_EFFECT_CHAINS, MAX_PRESETS,
};
use openrecord_domain::audio_routing::node_editor::camera::sanitize;
use openrecord_domain::audio_routing::{
    single_track_document, validate, AudioRoutingState, CommandError, Connection, ConnectionId,
    DestinationMix, Effect, EffectChain, EffectError, EffectPresetId, EffectSlot, Input, InputId,
    MonitorError, NodeRef, PresetId, RoutingCommand, RoutingDocument, RoutingIssue, RoutingPreset,
    Strip, ValidatedRouting, Viewport,
};
use openrecord_domain::ids::DestinationId;
use thiserror::Error;
use tracing::{error, info, warn};

use crate::errors::ApplicationError;
use crate::ports::audio_engine::{
    AudioEngineError, AudioEnginePort, AudioFileSource, MixPlan, TapId,
};
use crate::ports::audio_routing::{AudioPresetCodec, AudioRoutingRepository};
use crate::services::audio_plan::live_split::KeptByDestination;
use crate::services::audio_plan::{audio_files, build_plan, destination_tap};

mod audio_files;
mod by_rule;
mod changes;
mod effect_presets;
mod heard;
mod inputs;
mod kept_live;
mod listening;
mod monitoring;
mod plan_guard;
mod scene_files;
mod scene_sound;
mod sync_offset;

pub use changes::{Changed, RoutingWatch};
pub use inputs::same_capture;
pub use listening::{can_stop_listening, is_listened};
pub use plan_guard::PlanGuard;

/// Undo steps kept.
pub const MAX_HISTORY: usize = 100;

/// One gesture of the user, such as a fader drag or a key held down: the
/// strip edits made under it make one undo step
/// ([`AudioRoutingService::set_strip`]). The caller numbers its gestures;
/// a new number starts a new step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EditGesture(pub u64);

/// What a gesture edits: a node, or one connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Gestured {
    Node(NodeRef),
    Connection(ConnectionId),
    /// Whatever the edits of the gesture change
    /// ([`AudioRoutingService::edit_with_gesture`]).
    Edit,
}

/// What an edit led to.
#[derive(Debug, Clone, PartialEq)]
pub enum EditOutcome {
    /// The draft is valid: it was stored and sent to the engine. When it
    /// could not be stored, [`AudioRoutingService::unsaved`] says why.
    Applied,
    /// The draft is valid and equal to the applied routing.
    Unchanged,
    /// The draft does not validate; the engine keeps the applied routing.
    Pending(Vec<RoutingIssue>),
}

/// Errors of the audio routing service.
#[derive(Debug, Error)]
pub enum AudioRoutingError {
    /// The command does not apply to the draft; nothing changed.
    #[error(transparent)]
    Command(#[from] CommandError),
    /// An effect edit was refused (a value out of range, no such effect,
    /// a full chain); nothing changed.
    #[error(transparent)]
    Effect(#[from] EffectError),
    /// The presets, the editor's view or the routing without a deleted
    /// destination could not be stored, or the routing could not be read;
    /// nothing changed. An edit of the routing is applied all the same
    /// ([`AudioRoutingService::unsaved`]).
    #[error("cannot store the audio routing: {0}")]
    Storage(#[source] ApplicationError),
    /// The routing was stored but the engine refused its plan and keeps
    /// the previous one.
    #[error("the audio engine refused the routing: {0}")]
    Engine(#[from] AudioEngineError),
    /// No preset has this identifier.
    #[error("{0} does not exist")]
    UnknownPreset(PresetId),
    /// The preset list is full.
    #[error("at most {0} presets are allowed")]
    TooManyPresets(usize),
    /// A preset name is empty, too long or has control characters.
    #[error("invalid preset name")]
    InvalidName,
    /// The imported bytes are not a preset.
    #[error("cannot read the preset: {0}")]
    Import(#[source] ApplicationError),
    /// The preset's routing does not validate.
    #[error("the preset is not a valid routing ({} issues)", .0.len())]
    InvalidPreset(Vec<RoutingIssue>),
    /// No effect preset has this identifier.
    #[error("{0} does not exist")]
    UnknownEffectPreset(EffectPresetId),
    /// An imported effect preset has no effect, too many, or a value out
    /// of range.
    #[error("the effect preset has no effect, too many, or a value out of range")]
    InvalidEffectPreset,
    /// The routing cannot hold another input, output or monitoring
    /// device; nothing changed.
    #[error("the routing has no room for another input or output")]
    NoRoom(Vec<RoutingIssue>),
    /// Another input captures this already; nothing changed.
    #[error("{0} captures this already")]
    AlreadyCaptured(String),
    /// No factory effect preset has this index.
    #[error("factory effect preset {0} does not exist")]
    UnknownFactoryPreset(usize),
    /// The effect preset list is full.
    #[error("at most {0} effect presets are allowed")]
    TooManyEffectPresets(usize),
    /// The node has no effect to save as a preset.
    #[error("{0} has no effect to save")]
    NoEffects(NodeRef),
    /// An input trim is not a gain from silence to +24 dB; nothing
    /// changed.
    #[error("the trim of {0} must be a gain from silence to +24 dB")]
    InvalidTrim(NodeRef),
    /// An input's sync offset is longer than one second; nothing changed.
    #[error("the sync offset of {0} must be from 0 to 1000 ms")]
    InvalidSyncOffset(NodeRef),
    /// A connection's gain is not a gain from silence to +24 dB; nothing
    /// changed.
    #[error("the gain of the connection from {0} to {1} must be from silence to +24 dB")]
    InvalidConnectionGain(NodeRef, NodeRef),
    /// No direct connection joins the two nodes; nothing changed.
    #[error("no connection from {0} to {1}")]
    NoConnection(NodeRef, NodeRef),
    /// A monitoring mode was refused: no such input, or monitoring it
    /// would feed back (ADR-0154); nothing changed.
    #[error(transparent)]
    Monitor(#[from] MonitorError),
    /// The undo history is empty.
    #[error("nothing to undo")]
    NothingToUndo,
    /// The redo history is empty.
    #[error("nothing to redo")]
    NothingToRedo,
}

struct Inner {
    applied: AudioRoutingState,
    /// Why the applied routing is not the stored one.
    unsaved: Option<String>,
    draft: RoutingDocument,
    issues: Vec<RoutingIssue>,
    undo: Vec<RoutingCommand>,
    redo: Vec<RoutingCommand>,
    /// The gesture whose step is on top of the undo history, and what it
    /// edits; any other change ends it.
    gesture: Option<(EditGesture, Gestured)>,
    engine: Option<Arc<dyn AudioEnginePort>>,
    /// Runs on every plan before the engine gets it (`plan_guard.rs`).
    guard: Option<Arc<dyn PlanGuard>>,
    /// The audio file sources of the scenes (`scene_files.rs`).
    scene_files: scene_files::SceneFiles,
    /// The mixes split for sources kept live past Instant Delay
    /// (`kept_live.rs`).
    kept_live: Vec<KeptByDestination>,
}

/// The audio routing of one profile.
pub struct AudioRoutingService {
    repository: Arc<dyn AudioRoutingRepository>,
    codec: Arc<dyn AudioPresetCodec>,
    inner: Mutex<Inner>,
    /// The revision views watch, and the gesture numbers (`changes.rs`).
    changes: Arc<changes::Changes>,
}

impl std::fmt::Debug for AudioRoutingService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioRoutingService")
            .finish_non_exhaustive()
    }
}

impl AudioRoutingService {
    /// Load the stored routing. A stored document that does not validate
    /// is replaced in memory by the routing a profile starts with, one
    /// track (ADR-0471); nothing is written until the next edit.
    pub fn open(
        repository: Arc<dyn AudioRoutingRepository>,
        codec: Arc<dyn AudioPresetCodec>,
    ) -> Result<Self, AudioRoutingError> {
        let mut state = repository.load().map_err(AudioRoutingError::Storage)?;
        if let Err(issues) = validate(&state.document) {
            error!(
                issues = issues.len(),
                "stored audio routing does not validate: starting routing used"
            );
            state.document = single_track_document();
        }
        Ok(Self {
            repository,
            codec,
            inner: Mutex::new(Inner {
                draft: state.document.clone(),
                applied: state,
                unsaved: None,
                issues: Vec::new(),
                undo: Vec::new(),
                redo: Vec::new(),
                gesture: None,
                engine: None,
                guard: None,
                scene_files: scene_files::SceneFiles::default(),
                kept_live: Vec::new(),
            }),
            changes: Arc::default(),
        })
    }

    fn lock(&self) -> changes::Locked<'_> {
        // Every change is made on clones and committed at the end, so a
        // panic while the lock was held left the state consistent.
        let guard = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        // A mutable borrow moves the revision on at unlock.
        changes::Locked::new(guard, &self.changes)
    }

    /// Send the applied routing to `engine` and keep it updated from now
    /// on.
    pub fn attach_engine(&self, engine: Arc<dyn AudioEnginePort>) -> Result<(), AudioRoutingError> {
        let mut inner = self.lock();
        let valid = applied(&inner);
        engine.set_audio_files(files_of(&inner, &valid));
        engine.set_followed_sounds(inner.scene_files.followed_sounds(valid.document()));
        engine.apply(guarded_plan(&inner, &valid))?;
        inner.engine = Some(engine);
        Ok(())
    }

    /// The applied routing.
    pub fn document(&self) -> RoutingDocument {
        self.lock().applied.document.clone()
    }

    /// The draft (equal to the applied routing unless the last edits left
    /// it invalid).
    pub fn draft(&self) -> RoutingDocument {
        self.lock().draft.clone()
    }

    /// Issues of the draft; empty when it is valid.
    pub fn issues(&self) -> Vec<RoutingIssue> {
        self.lock().issues.clone()
    }

    /// Why the applied routing is not in its file: its last write failed,
    /// and the next edit tries again. The engine runs it. `None` when it
    /// is stored.
    pub fn unsaved(&self) -> Option<String> {
        self.lock().unsaved.clone()
    }

    /// The saved presets.
    pub fn presets(&self) -> Vec<RoutingPreset> {
        self.lock().applied.presets.clone()
    }

    /// Whether an undo step exists.
    pub fn can_undo(&self) -> bool {
        !self.lock().undo.is_empty()
    }

    /// Whether a redo step exists.
    pub fn can_redo(&self) -> bool {
        !self.lock().redo.is_empty()
    }

    /// The engine plan of the applied routing, before the plan guard
    /// (`plan_guard.rs`) changes what the engine gets.
    pub fn plan(&self) -> MixPlan {
        build_plan(&applied(&self.lock()))
    }

    /// The tap a streaming destination encodes ([`destination_tap`]).
    pub fn destination_tap(&self, destination: DestinationId) -> Option<TapId> {
        destination_tap(&self.lock().applied.document, destination)
    }

    /// Apply `command` to the draft.
    pub fn edit(&self, command: &RoutingCommand) -> Result<EditOutcome, AudioRoutingError> {
        self.edit_with(|_| Some(command.clone()))
    }

    /// Build a command from the draft (which may allocate identifiers in
    /// it) and apply it. `None` changes nothing.
    pub fn edit_with(
        &self,
        build: impl FnOnce(&mut RoutingDocument) -> Option<RoutingCommand>,
    ) -> Result<EditOutcome, AudioRoutingError> {
        self.edit_in(None, build)
    }

    /// [`edit_with`](Self::edit_with) under `gesture`, a gesture on one
    /// node or connection: an edit that continues the gesture on top of the undo
    /// history adds no step, so the step it began goes back to before
    /// the gesture. `None` always adds a step and ends any gesture.
    fn edit_in(
        &self,
        gesture: Option<(EditGesture, Gestured)>,
        build: impl FnOnce(&mut RoutingDocument) -> Option<RoutingCommand>,
    ) -> Result<EditOutcome, AudioRoutingError> {
        let mut inner = self.lock();
        let mut draft = inner.draft.clone();
        let Some(command) = build(&mut draft) else {
            return Ok(EditOutcome::Unchanged);
        };
        let inverse = command.apply(&mut draft)?;
        inner.draft = draft;
        let continues = gesture.is_some() && inner.gesture == gesture && !inner.undo.is_empty();
        if !continues {
            push_bounded(&mut inner.undo, inverse);
        }
        inner.redo.clear();
        inner.gesture = gesture;
        self.commit(&mut inner)
    }

    /// Set the fader, mute and solo of `node`. Edits under the same
    /// `gesture` on the same node, one after the other, make one undo step
    /// that goes back to the strip before the gesture; `None`, another
    /// gesture, another node or any other change in between starts a new
    /// step.
    pub fn set_strip(
        &self,
        node: NodeRef,
        strip: Strip,
        gesture: Option<EditGesture>,
    ) -> Result<EditOutcome, AudioRoutingError> {
        let mut inner = self.lock();
        let mut draft = inner.draft.clone();
        let command = RoutingCommand::SetStrip { node, strip };
        let inverse = command.apply(&mut draft)?;
        inner.draft = draft;
        let continues = gesture.is_some()
            && inner.gesture == gesture.map(|g| (g, Gestured::Node(node)))
            && !inner.undo.is_empty();
        if !continues {
            push_bounded(&mut inner.undo, inverse);
        }
        inner.redo.clear();
        inner.gesture = gesture.map(|g| (g, Gestured::Node(node)));
        self.commit(&mut inner)
    }

    /// Set the gain trim of `input` (linear, 1.0 = unity), which the
    /// engine applies to the device's signal before anything else of the
    /// input (ADR-0110). Edits under the same `gesture` on the same input,
    /// one after the other, make one undo step, as
    /// [`set_strip`](Self::set_strip) does. A trim outside
    /// `0..=MAX_GAIN`, or an input the draft does not have, is refused
    /// before anything changes; the same trim again changes nothing.
    pub fn set_input_trim(
        &self,
        input: InputId,
        trim: f32,
        gesture: Option<EditGesture>,
    ) -> Result<EditOutcome, AudioRoutingError> {
        let node = NodeRef::Input(input);
        if !is_valid_gain(trim) {
            return Err(AudioRoutingError::InvalidTrim(node));
        }
        let mut unknown = false;
        let outcome = self.edit_in(gesture.map(|g| (g, Gestured::Node(node))), |draft| {
            let Some(current) = draft.inputs.iter().find(|i| i.id == input) else {
                unknown = true;
                return None;
            };
            if current.trim.to_bits() == trim.to_bits() {
                return None;
            }
            Some(RoutingCommand::UpdateInput(Box::new(Input {
                trim,
                ..current.clone()
            })))
        })?;
        if unknown {
            return Err(CommandError::UnknownNode(node).into());
        }
        Ok(outcome)
    }

    /// Set the linear gain (1.0 = unity) of the direct connection from
    /// `from` to `to`, such as a crosspoint of the routing matrix. Edits
    /// under the same `gesture` on the same connection, one after the
    /// other, make one undo step, as [`set_strip`](Self::set_strip) does.
    /// A gain outside `0..=MAX_GAIN`, or no such connection in the draft,
    /// is refused before anything changes; the same gain again changes
    /// nothing. Of several connections that read `from` at different
    /// points, it is the first one's; [`set_link_gain`](Self::set_link_gain)
    /// names one.
    pub fn set_connection_gain(
        &self,
        from: NodeRef,
        to: NodeRef,
        gain: f32,
        gesture: Option<EditGesture>,
    ) -> Result<EditOutcome, AudioRoutingError> {
        if !is_valid_gain(gain) {
            return Err(AudioRoutingError::InvalidConnectionGain(from, to));
        }
        let Some(connection) = self
            .lock()
            .draft
            .connections
            .iter()
            .find(|c| c.from == from && c.to == to)
            .map(|c| c.id)
        else {
            return Err(AudioRoutingError::NoConnection(from, to));
        };
        self.set_link_gain(connection, gain, gesture)
    }

    /// Set the linear gain of `connection`, as
    /// [`set_connection_gain`](Self::set_connection_gain) does of the one
    /// between two nodes.
    pub fn set_link_gain(
        &self,
        connection: ConnectionId,
        gain: f32,
        gesture: Option<EditGesture>,
    ) -> Result<EditOutcome, AudioRoutingError> {
        if !is_valid_gain(gain) {
            let ends = self
                .lock()
                .draft
                .connection(connection)
                .map(|c| (c.from, c.to));
            return Err(ends.map_or(
                CommandError::UnknownConnection(connection).into(),
                |(from, to)| AudioRoutingError::InvalidConnectionGain(from, to),
            ));
        }
        let target = gesture.map(|g| (g, Gestured::Connection(connection)));
        let mut missing = false;
        let outcome = self.edit_in(target, |draft| {
            let Some(current) = draft.connection(connection) else {
                missing = true;
                return None;
            };
            if current.gain.to_bits() == gain.to_bits() {
                return None;
            }
            Some(RoutingCommand::UpdateConnection(Box::new(Connection {
                gain,
                ..current.clone()
            })))
        })?;
        if missing {
            return Err(CommandError::UnknownConnection(connection).into());
        }
        Ok(outcome)
    }

    /// Undo the last edit of the draft.
    pub fn undo(&self) -> Result<EditOutcome, AudioRoutingError> {
        let mut inner = self.lock();
        let step = inner.undo.pop().ok_or(AudioRoutingError::NothingToUndo)?;
        inner.gesture = None;
        let mut draft = inner.draft.clone();
        let redo = step.apply(&mut draft)?;
        inner.draft = draft;
        inner.redo.push(redo);
        self.commit(&mut inner)
    }

    /// Redo the last undone edit.
    pub fn redo(&self) -> Result<EditOutcome, AudioRoutingError> {
        let mut inner = self.lock();
        let step = inner.redo.pop().ok_or(AudioRoutingError::NothingToRedo)?;
        inner.gesture = None;
        let mut draft = inner.draft.clone();
        let undo = step.apply(&mut draft)?;
        inner.draft = draft;
        push_bounded(&mut inner.undo, undo);
        self.commit(&mut inner)
    }

    /// Drop the draft's changes and go back to the applied routing. The
    /// history is cleared.
    pub fn discard_draft(&self) {
        let mut inner = self.lock();
        inner.draft = inner.applied.document.clone();
        inner.issues.clear();
        inner.undo.clear();
        inner.redo.clear();
        inner.gesture = None;
    }

    /// Keep the node editor's viewport (ADR-0135, ADR-0151): stored with
    /// the applied routing and set in the draft, outside the undo history
    /// and without a new engine plan, since a pan or a zoom changes no
    /// sound. A zoom out of the editor's range is clamped and a centre
    /// that is not finite goes to the origin. Returns whether it was
    /// written: `false` when both documents already had it.
    pub fn set_viewport(&self, viewport: Viewport) -> Result<bool, AudioRoutingError> {
        let viewport = sanitize(viewport);
        let mut inner = self.lock();
        if inner.applied.document.editor.viewport == viewport
            && inner.draft.editor.viewport == viewport
        {
            return Ok(false);
        }
        let mut state = inner.applied.clone();
        state.document.editor.viewport = viewport;
        self.store(&mut inner, state)?;
        inner.draft.editor.viewport = viewport;
        Ok(true)
    }

    /// Validate the draft; if it is valid and differs from the applied
    /// routing, store it, then make it the applied one and send its plan,
    /// even when it could not be stored.
    fn commit(&self, inner: &mut Inner) -> Result<EditOutcome, AudioRoutingError> {
        let valid = match validate(&inner.draft) {
            Ok(valid) => valid,
            Err(issues) => {
                inner.issues.clone_from(&issues);
                return Ok(EditOutcome::Pending(issues));
            }
        };
        inner.issues.clear();
        // Identifiers allocated by edits that were undone only moved the
        // counter: that alone is not worth a write or a new plan.
        let applied = &inner.applied.document;
        let counter = valid.document().next_id().max(applied.next_id());
        if valid.document().clone().with_next_id(counter) == applied.clone().with_next_id(counter) {
            return Ok(EditOutcome::Unchanged);
        }
        let state = AudioRoutingState {
            document: valid.document().clone(),
            presets: inner.applied.presets.clone(),
            effect_presets: inner.applied.effect_presets.clone(),
        };
        if let Err(error) = self.repository.save(&state) {
            if inner.unsaved.is_none() {
                warn!("the audio routing could not be stored: it runs until the next start");
            }
            inner.unsaved = Some(error.to_string());
        } else {
            inner.unsaved = None;
        }
        inner.applied = state;
        send(inner, &valid)?;
        Ok(EditOutcome::Applied)
    }

    fn store(&self, inner: &mut Inner, state: AudioRoutingState) -> Result<(), AudioRoutingError> {
        self.repository
            .save(&state)
            .map_err(AudioRoutingError::Storage)?;
        inner.applied = state;
        inner.unsaved = None;
        Ok(())
    }

    // -- destinations -----------------------------------------------------

    /// Remove the mix of a destination that was deleted, from the applied
    /// routing and the draft. Returns whether it had one. A destination
    /// later created with the same identifier starts without a mix.
    pub fn remove_destination_mix(
        &self,
        destination: DestinationId,
    ) -> Result<bool, AudioRoutingError> {
        self.remove_destination_mixes(|d| d == destination)
            .map(|n| n > 0)
    }

    /// Remove the mixes of every destination not in `known` (at startup,
    /// to catch deletions that happened while the routing could not be
    /// updated). Writes only if something was removed; returns how many
    /// mixes were removed.
    pub fn reconcile_destinations(
        &self,
        known: &[DestinationId],
    ) -> Result<usize, AudioRoutingError> {
        self.remove_destination_mixes(|d| !known.contains(&d))
    }

    fn remove_destination_mixes(
        &self,
        remove: impl Fn(DestinationId) -> bool,
    ) -> Result<usize, AudioRoutingError> {
        let mut inner = self.lock();
        let strip = |document: &mut RoutingDocument| {
            let before = document.routes.destination_mixes.len();
            document
                .routes
                .destination_mixes
                .retain(|(d, _)| !remove(*d));
            before - document.routes.destination_mixes.len()
        };
        let mut state = inner.applied.clone();
        let removed = strip(&mut state.document);
        let mut draft = inner.draft.clone();
        let removed_from_draft = strip(&mut draft);
        if removed == 0 && removed_from_draft == 0 {
            return Ok(0);
        }
        if removed > 0 {
            self.store(&mut inner, state)?;
        }
        inner.draft = draft;
        inner.undo.clear();
        inner.redo.clear();
        inner.gesture = None;
        inner.issues = validate(&inner.draft).err().unwrap_or_default();
        info!(
            removed = removed.max(removed_from_draft),
            "audio mixes of deleted destinations removed"
        );
        if removed > 0 {
            send(&inner, &applied(&inner))?;
        }
        Ok(removed.max(removed_from_draft))
    }

    /// Give `destination` its own mix, or remove it (`None`), as an
    /// undoable edit.
    pub fn set_destination_mix(
        &self,
        destination: DestinationId,
        mix: Option<DestinationMix>,
    ) -> Result<EditOutcome, AudioRoutingError> {
        self.edit(&RoutingCommand::SetDestinationMix { destination, mix })
    }

    // -- effect chains ----------------------------------------------------

    /// Change the draft's chain on `node` with `change`, as one undoable
    /// edit. Refused, with nothing changed, when the node does not exist,
    /// `change` fails, or a new chain would exceed [`MAX_EFFECT_CHAINS`].
    fn edit_effects(
        &self,
        node: NodeRef,
        change: impl FnOnce(&mut EffectChain) -> Result<(), EffectError>,
    ) -> Result<EditOutcome, AudioRoutingError> {
        self.edit_effects_in(node, None, change)
    }

    /// [`edit_effects`](Self::edit_effects) under `gesture`
    /// ([`edit_in`](Self::edit_in)).
    fn edit_effects_in(
        &self,
        node: NodeRef,
        gesture: Option<EditGesture>,
        change: impl FnOnce(&mut EffectChain) -> Result<(), EffectError>,
    ) -> Result<EditOutcome, AudioRoutingError> {
        let mut refused = None;
        let outcome = self.edit_in(gesture.map(|g| (g, Gestured::Node(node))), |draft| {
            if !draft.contains(node) {
                refused = Some(CommandError::UnknownNode(node).into());
                return None;
            }
            let current = draft.effect_chain(node);
            let mut chain = current.cloned().unwrap_or_default();
            if let Err(error) = change(&mut chain) {
                refused = Some(error.into());
                return None;
            }
            if current.is_none() && !chain.is_empty() && draft.effects.len() >= MAX_EFFECT_CHAINS {
                refused = Some(
                    EffectError::TooManyChains {
                        max: MAX_EFFECT_CHAINS,
                    }
                    .into(),
                );
                return None;
            }
            if current.map_or(chain.is_empty(), |c| *c == chain) {
                return None;
            }
            Some(RoutingCommand::SetEffectChain { node, chain })
        })?;
        refused.map_or(Ok(outcome), Err)
    }

    /// Insert `slot` into the chain of `node` at `index` (the end when
    /// `None`).
    pub fn add_effect(
        &self,
        node: NodeRef,
        index: Option<usize>,
        slot: EffectSlot,
    ) -> Result<EditOutcome, AudioRoutingError> {
        self.edit_effects(node, |chain| chain.insert(index, slot))
    }

    /// Remove effect `index` from the chain of `node`.
    pub fn remove_effect(
        &self,
        node: NodeRef,
        index: usize,
    ) -> Result<EditOutcome, AudioRoutingError> {
        self.edit_effects(node, |chain| chain.remove(index).map(|_| ()))
    }

    /// Move effect `from` of the chain of `node` to position `to`.
    pub fn move_effect(
        &self,
        node: NodeRef,
        from: usize,
        to: usize,
    ) -> Result<EditOutcome, AudioRoutingError> {
        self.edit_effects(node, |chain| chain.move_effect(from, to))
    }

    /// Bypass effect `index` of the chain of `node`, or bring it back.
    pub fn set_effect_bypass(
        &self,
        node: NodeRef,
        index: usize,
        bypass: bool,
    ) -> Result<EditOutcome, AudioRoutingError> {
        self.edit_effects(node, |chain| chain.set_bypass(index, bypass))
    }

    /// Set the wet share (`0..=1`) of effect `index` of the chain of
    /// `node`.
    pub fn set_effect_mix(
        &self,
        node: NodeRef,
        index: usize,
        mix: f32,
    ) -> Result<EditOutcome, AudioRoutingError> {
        self.set_effect_mix_in(node, index, mix, None)
    }

    /// [`set_effect_mix`](Self::set_effect_mix) under `gesture`: the mix
    /// changes of one drag or held key on one node make one undo step, as
    /// for [`set_strip`](Self::set_strip).
    pub fn set_effect_mix_in(
        &self,
        node: NodeRef,
        index: usize,
        mix: f32,
        gesture: Option<EditGesture>,
    ) -> Result<EditOutcome, AudioRoutingError> {
        self.edit_effects_in(node, gesture, |chain| chain.set_mix(index, mix))
    }

    /// Replace the settings of effect `index` of the chain of `node` with
    /// `effect`, of the same kind: how a parameter is set. Every value is
    /// checked against its range first.
    pub fn set_effect(
        &self,
        node: NodeRef,
        index: usize,
        effect: Effect,
    ) -> Result<EditOutcome, AudioRoutingError> {
        self.set_effect_in(node, index, effect, None)
    }

    /// [`set_effect`](Self::set_effect) under `gesture`: the parameter
    /// changes of one drag or held key on one node make one undo step, as
    /// for [`set_strip`](Self::set_strip). A refused value ends nothing:
    /// the gesture's step stays as it was.
    pub fn set_effect_in(
        &self,
        node: NodeRef,
        index: usize,
        effect: Effect,
        gesture: Option<EditGesture>,
    ) -> Result<EditOutcome, AudioRoutingError> {
        self.edit_effects_in(node, gesture, |chain| chain.set_effect(index, effect))
    }

    // -- presets ----------------------------------------------------------

    fn store_presets(
        &self,
        inner: &mut Inner,
        presets: Vec<RoutingPreset>,
    ) -> Result<(), AudioRoutingError> {
        let state = AudioRoutingState {
            document: inner.applied.document.clone(),
            presets,
            effect_presets: inner.applied.effect_presets.clone(),
        };
        self.store(inner, state)
    }

    /// Save the applied routing as a preset named `name`.
    pub fn save_preset(&self, name: &str) -> Result<PresetId, AudioRoutingError> {
        if !is_valid_name(name) {
            return Err(AudioRoutingError::InvalidName);
        }
        let mut inner = self.lock();
        let mut presets = inner.applied.presets.clone();
        if presets.len() >= MAX_PRESETS {
            return Err(AudioRoutingError::TooManyPresets(MAX_PRESETS));
        }
        let id = next_preset_id(&presets);
        presets.push(RoutingPreset::capture(id, name, &inner.applied.document));
        self.store_presets(&mut inner, presets)?;
        Ok(id)
    }

    /// Rename a preset.
    pub fn rename_preset(&self, id: PresetId, name: &str) -> Result<(), AudioRoutingError> {
        if !is_valid_name(name) {
            return Err(AudioRoutingError::InvalidName);
        }
        let mut inner = self.lock();
        let mut presets = inner.applied.presets.clone();
        let preset = presets
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or(AudioRoutingError::UnknownPreset(id))?;
        name.clone_into(&mut preset.name);
        self.store_presets(&mut inner, presets)
    }

    /// Delete a preset.
    pub fn delete_preset(&self, id: PresetId) -> Result<(), AudioRoutingError> {
        let mut inner = self.lock();
        let mut presets = inner.applied.presets.clone();
        let before = presets.len();
        presets.retain(|p| p.id != id);
        if presets.len() == before {
            return Err(AudioRoutingError::UnknownPreset(id));
        }
        self.store_presets(&mut inner, presets)
    }

    /// Replace the draft with a preset, as an undoable edit. The current
    /// destination mixes that still validate are kept
    /// ([`RoutingPreset::instantiate`]).
    pub fn apply_preset(&self, id: PresetId) -> Result<EditOutcome, AudioRoutingError> {
        let preset = self
            .lock()
            .applied
            .presets
            .iter()
            .find(|p| p.id == id)
            .cloned()
            .ok_or(AudioRoutingError::UnknownPreset(id))?;
        self.edit_with(|draft| Some(RoutingCommand::Restore(Box::new(preset.instantiate(draft)))))
    }

    /// The bytes of a preset, for export.
    pub fn export_preset(&self, id: PresetId) -> Result<Vec<u8>, AudioRoutingError> {
        let inner = self.lock();
        let preset = inner
            .applied
            .presets
            .iter()
            .find(|p| p.id == id)
            .ok_or(AudioRoutingError::UnknownPreset(id))?;
        self.codec
            .encode(preset)
            .map_err(AudioRoutingError::Storage)
    }

    /// Import a preset. Its routing must validate; destination mixes are
    /// dropped (destinations belong to a profile). If its identifier is
    /// taken it gets a new one; the name is kept.
    pub fn import_preset(&self, bytes: &[u8]) -> Result<PresetId, AudioRoutingError> {
        let mut preset = self
            .codec
            .decode(bytes)
            .map_err(AudioRoutingError::Import)?;
        if !is_valid_name(&preset.name) {
            return Err(AudioRoutingError::InvalidName);
        }
        preset.document.routes.destination_mixes.clear();
        validate(&preset.document).map_err(AudioRoutingError::InvalidPreset)?;
        let mut inner = self.lock();
        let mut presets = inner.applied.presets.clone();
        if presets.len() >= MAX_PRESETS {
            return Err(AudioRoutingError::TooManyPresets(MAX_PRESETS));
        }
        if preset.id.get() == 0 || presets.iter().any(|p| p.id == preset.id) {
            preset.id = next_preset_id(&presets);
        }
        let id = preset.id;
        presets.push(preset);
        self.store_presets(&mut inner, presets)?;
        Ok(id)
    }
}

/// The applied routing, validated. It always is: it is only ever replaced
/// by a document that validated, and removing a destination mix cannot
/// make a document invalid.
fn applied(inner: &Inner) -> ValidatedRouting {
    validate(&inner.applied.document).expect("the applied audio routing is always valid")
}

fn send(inner: &Inner, valid: &ValidatedRouting) -> Result<(), AudioRoutingError> {
    if let Some(engine) = &inner.engine {
        // The files first: the plan's file sources resolve to them.
        engine.set_audio_files(files_of(inner, valid));
        engine.set_followed_sounds(inner.scene_files.followed_sounds(valid.document()));
        engine.apply(guarded_plan(inner, valid))?;
    }
    Ok(())
}

/// The files of `valid`'s media file inputs and of its inputs linked to
/// the scenes' audio file sources.
fn files_of(inner: &Inner, valid: &ValidatedRouting) -> Vec<AudioFileSource> {
    let mut files = audio_files(valid.document());
    files.extend(inner.scene_files.audio_files(valid.document()));
    files
}

/// The plan of `valid`, with the sources of the scenes' audio files,
/// through the plan guard when one is set.
fn guarded_plan(inner: &Inner, valid: &ValidatedRouting) -> MixPlan {
    let mut plan = build_plan(valid);
    inner.scene_files.add_sources(valid.document(), &mut plan);
    plan = kept_live::with_split(plan, &inner.kept_live);
    if let Some(guard) = &inner.guard {
        guard.guard(valid.document(), &mut plan);
    }
    plan
}

fn push_bounded(stack: &mut Vec<RoutingCommand>, command: RoutingCommand) {
    if stack.len() == MAX_HISTORY {
        stack.remove(0);
    }
    stack.push(command);
}

fn next_preset_id(presets: &[RoutingPreset]) -> PresetId {
    PresetId::from_raw(presets.iter().map(|p| p.id.get()).max().unwrap_or(0) + 1)
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Mutex;

    use openrecord_domain::audio_routing::{
        BusId, BusKind, CompressorSettings, CustomMixEntry, DelaySettings, EffectKind,
        GateSettings, InputKind, MixRef, Point, TapPoint,
    };
    use openrecord_media_core::ChannelLayout;

    use super::*;
    use crate::in_memory::InMemoryAudioRoutingRepository;
    use crate::ports::audio::{AudioDeviceError, AudioEndpointInfo};
    use crate::ports::audio_engine::{
        AudioEngineMetrics, AudioMeterSource, AudioTapStream, MeterReading, NodeKey, TapConfig,
    };

    /// An engine that records the plans it receives.
    #[derive(Debug, Default)]
    pub(crate) struct RecordingEngine {
        pub plans: Mutex<Vec<MixPlan>>,
    }

    #[derive(Debug)]
    struct NoMeters;

    impl AudioMeterSource for NoMeters {
        fn read(&self, out: &mut Vec<MeterReading>) {
            out.clear();
        }
    }

    impl RecordingEngine {
        pub(crate) fn count(&self) -> usize {
            self.plans.lock().unwrap().len()
        }

        pub(crate) fn last(&self) -> MixPlan {
            self.plans.lock().unwrap().last().cloned().unwrap()
        }
    }

    impl AudioEnginePort for RecordingEngine {
        fn apply(&self, plan: MixPlan) -> Result<(), AudioEngineError> {
            plan.validate()?;
            self.plans.lock().unwrap().push(plan);
            Ok(())
        }

        fn open_tap(
            &self,
            _tap: TapId,
            _config: TapConfig,
        ) -> Result<AudioTapStream, AudioEngineError> {
            Err(AudioEngineError::Stopped)
        }

        fn meters(&self) -> Arc<dyn AudioMeterSource> {
            Arc::new(NoMeters)
        }

        fn metrics(&self) -> AudioEngineMetrics {
            AudioEngineMetrics::default()
        }

        fn endpoints(&self) -> Result<Vec<AudioEndpointInfo>, AudioDeviceError> {
            Ok(Vec::new())
        }
    }

    /// A codec that keeps presets in memory and hands out their index.
    #[derive(Debug, Default)]
    pub(crate) struct MemoryCodec {
        presets: Mutex<Vec<RoutingPreset>>,
    }

    impl AudioPresetCodec for MemoryCodec {
        fn encode(&self, preset: &RoutingPreset) -> Result<Vec<u8>, ApplicationError> {
            let mut presets = self.presets.lock().unwrap();
            presets.push(preset.clone());
            Ok(vec![u8::try_from(presets.len() - 1).unwrap()])
        }

        fn decode(&self, bytes: &[u8]) -> Result<RoutingPreset, ApplicationError> {
            bytes
                .first()
                .and_then(|i| self.presets.lock().unwrap().get(usize::from(*i)).cloned())
                .ok_or_else(|| ApplicationError::Adapter("not a preset".into()))
        }
    }

    pub(crate) struct Rig {
        pub repository: Arc<InMemoryAudioRoutingRepository>,
        pub codec: Arc<MemoryCodec>,
        pub engine: Arc<RecordingEngine>,
        pub service: Arc<AudioRoutingService>,
    }

    pub(crate) fn rig() -> Rig {
        let repository = Arc::new(InMemoryAudioRoutingRepository::default());
        let codec = Arc::new(MemoryCodec::default());
        let engine = Arc::new(RecordingEngine::default());
        let service =
            Arc::new(AudioRoutingService::open(repository.clone(), codec.clone()).unwrap());
        service.attach_engine(engine.clone()).unwrap();
        Rig {
            repository,
            codec,
            engine,
            service,
        }
    }

    #[test]
    fn a_stored_routing_that_does_not_validate_opens_as_the_one_track_routing() {
        let mut state = AudioRoutingState::default();
        // No recorded track at all: the routing is refused.
        state.document.routes.recording.clear();
        assert!(validate(&state.document).is_err());
        let repository = Arc::new(InMemoryAudioRoutingRepository::with(state));
        let service =
            AudioRoutingService::open(repository.clone(), Arc::new(MemoryCodec::default()))
                .unwrap();
        assert_eq!(service.draft(), single_track_document());
        assert_eq!(service.document().tracks.len(), 1);
        assert_eq!(repository.saves(), 0, "nothing is written until an edit");
    }

    #[test]
    fn every_source_added_to_the_one_track_routing_lands_on_its_track() {
        let repository = Arc::new(InMemoryAudioRoutingRepository::with(
            AudioRoutingState::first_run(),
        ));
        let service =
            AudioRoutingService::open(repository, Arc::new(MemoryCodec::default())).unwrap();
        service
            .add_input("Microphone", InputKind::DefaultCapture)
            .unwrap();
        let headset = InputKind::Loopback(openrecord_domain::audio_routing::DeviceRef {
            endpoint_id: "headset".into(),
            name_hint: Some("Headset".into()),
            stable_id: None,
        });
        service.add_input("Headset", headset).unwrap();
        let document = service.document();
        assert_eq!(document.tracks.len(), 1);
        assert_eq!(document.inputs.len(), 3);
        let track = document.tracks[0].id;
        let matrix = document.matrix();
        for input in &document.inputs {
            let cell = matrix.cell(input.id, track).unwrap();
            assert!(cell.reaches(), "{} is on the track", input.name);
        }
        assert_eq!(document.routes.recording.len(), 1);
    }

    #[test]
    fn attaching_the_engine_sends_the_default_routing_without_writing() {
        let rig = rig();
        assert_eq!(rig.engine.count(), 1);
        assert_eq!(rig.repository.saves(), 0);
        assert_eq!(rig.engine.last().sources.len(), 1);
    }

    #[test]
    fn an_invalid_edit_never_reaches_the_engine_or_the_disk() {
        let rig = rig();
        let service = &rig.service;
        let document = service.document();
        let master = NodeRef::Bus(document.master().unwrap().id);
        let track = NodeRef::Track(document.tracks[0].id);
        // Track 1 back into the Master bus: a feedback loop.
        let outcome = service
            .edit_with(|draft| Some(draft.connect_command(track, master, TapPoint::PreFader)))
            .unwrap();
        let EditOutcome::Pending(issues) = outcome else {
            panic!("a loop must not apply: {outcome:?}");
        };
        assert!(matches!(issues[0], RoutingIssue::Cycle { .. }));
        assert_eq!(service.issues(), issues);
        assert_eq!(rig.engine.count(), 1);
        assert_eq!(rig.repository.saves(), 0);
        assert_eq!(service.document(), document);

        // Undo removes the loop: the draft is the applied routing again.
        assert_eq!(service.undo().unwrap(), EditOutcome::Unchanged);
        assert_eq!(service.issues().len(), 0);
        assert_eq!(rig.engine.count(), 1);
    }

    #[test]
    fn valid_edits_are_stored_then_sent_and_can_be_undone() {
        let rig = rig();
        let service = &rig.service;
        let before = service.document();
        let outcome = service
            .edit_with(|draft| Some(draft.add_input_command("Mic", InputKind::DefaultCapture)))
            .unwrap();
        assert_eq!(outcome, EditOutcome::Applied);
        assert_eq!(rig.repository.saves(), 1);
        assert_eq!(rig.engine.count(), 2);
        assert_eq!(rig.engine.last().sources.len(), 2);
        assert_eq!(
            rig.repository.stored().unwrap().document,
            service.document()
        );

        assert_eq!(service.undo().unwrap(), EditOutcome::Applied);
        assert_eq!(rig.engine.last().sources.len(), 1);
        assert_eq!(service.document().inputs, before.inputs);
        assert!(service.can_redo());
        assert_eq!(service.redo().unwrap(), EditOutcome::Applied);
        assert_eq!(rig.engine.last().sources.len(), 2);
        assert!(matches!(
            service.redo(),
            Err(AudioRoutingError::NothingToRedo)
        ));
    }

    #[test]
    fn the_viewport_is_stored_outside_the_history_and_survives_a_restart() {
        let rig = rig();
        let service = &rig.service;
        let input = NodeRef::Input(service.document().inputs[0].id);
        service
            .edit(&RoutingCommand::MoveNode {
                node: input,
                position: Point { x: 96.0, y: 32.0 },
            })
            .unwrap();
        let (saves, plans) = (rig.repository.saves(), rig.engine.count());
        let viewport = Viewport {
            center: Point {
                x: 400.0,
                y: -120.0,
            },
            zoom: 1.5,
        };
        assert!(service.set_viewport(viewport).unwrap());
        assert_eq!(rig.repository.saves(), saves + 1);
        assert_eq!(rig.engine.count(), plans, "no new plan for a pan");
        assert_eq!(service.draft().editor.viewport, viewport);
        assert_eq!(service.document().editor.viewport, viewport);
        // The same viewport again writes nothing.
        assert!(!service.set_viewport(viewport).unwrap());
        assert_eq!(rig.repository.saves(), saves + 1);
        // Not an undo step: the undo takes back the move only.
        service.undo().unwrap();
        let draft = service.draft();
        assert_eq!(draft.editor.viewport, viewport);
        assert!(draft
            .editor
            .positions
            .iter()
            .all(|(n, p)| *n != input || *p == Point { x: 0.0, y: 0.0 }));
        service.redo().unwrap();
        // A zoom out of range is clamped, a centre that is not finite
        // goes to the origin.
        service
            .set_viewport(Viewport {
                center: Point {
                    x: f32::NAN,
                    y: 0.0,
                },
                zoom: 100.0,
            })
            .unwrap();
        let stored = service.document().editor.viewport;
        assert_eq!(stored.center, Point { x: 0.0, y: 0.0 });
        assert!(stored.zoom <= 8.0);
        service.set_viewport(viewport).unwrap();
        // Opened again from what was stored: the moved node and the view.
        let reopened =
            AudioRoutingService::open(rig.repository.clone(), rig.codec.clone()).unwrap();
        let document = reopened.document();
        assert_eq!(document.editor.viewport, viewport);
        assert!(document
            .editor
            .positions
            .contains(&(input, Point { x: 96.0, y: 32.0 })));
    }

    #[test]
    fn a_viewport_that_cannot_be_written_changes_nothing() {
        let rig = rig();
        rig.repository.fail_saves(true);
        let before = rig.service.draft().editor.viewport;
        let error = rig
            .service
            .set_viewport(Viewport {
                center: Point { x: 10.0, y: 10.0 },
                zoom: 2.0,
            })
            .unwrap_err();
        assert!(matches!(error, AudioRoutingError::Storage(_)));
        assert_eq!(rig.service.draft().editor.viewport, before);
        assert_eq!(rig.service.document().editor.viewport, before);
    }

    #[test]
    fn an_edit_that_cannot_be_written_reaches_the_engine_and_is_written_later() {
        let rig = rig();
        let service = &rig.service;
        assert_eq!(service.unsaved(), None);
        rig.repository.fail_saves(true);
        let outcome = service
            .edit_with(|draft| Some(draft.add_input_command("Mic", InputKind::DefaultCapture)))
            .unwrap();
        assert_eq!(outcome, EditOutcome::Applied);
        assert_eq!(service.document().inputs.len(), 2);
        assert_eq!(service.draft(), service.document());
        assert_eq!(rig.engine.count(), 2, "the engine runs it");
        assert!(service.unsaved().is_some());
        assert_eq!(rig.repository.load().unwrap().document.inputs.len(), 1);
        // The next edit writes both changes.
        rig.repository.fail_saves(false);
        let id = service.document().tracks[1].id;
        let mut track = service.draft().track(id).unwrap().clone();
        track.name = "Voice".into();
        let outcome = service
            .edit(&RoutingCommand::UpdateTrack(Box::new(track)))
            .unwrap();
        assert_eq!(outcome, EditOutcome::Applied);
        assert_eq!(service.unsaved(), None);
        assert_eq!(rig.repository.load().unwrap().document, service.document());
        assert_eq!(service.document().inputs.len(), 2);
    }

    #[test]
    fn removing_a_destination_drops_its_mix_and_a_new_one_starts_clean() {
        let rig = rig();
        let service = &rig.service;
        let destination = DestinationId::from_raw(7);
        let track = service.document().tracks[2].id;
        service
            .set_destination_mix(
                destination,
                Some(DestinationMix::Follow(MixRef::Track(track))),
            )
            .unwrap();
        assert_eq!(
            service.destination_tap(destination),
            Some(TapId::Destination(destination))
        );
        assert!(rig
            .engine
            .last()
            .graph
            .unwrap()
            .node(NodeKey::Destination(destination))
            .is_some());

        assert!(service.remove_destination_mix(destination).unwrap());
        assert!(!service.can_undo());
        assert!(rig
            .engine
            .last()
            .graph
            .unwrap()
            .node(NodeKey::Destination(destination))
            .is_none());
        assert_eq!(
            rig.repository.stored().unwrap().document,
            service.document()
        );
        // A destination created later with the same identifier follows
        // the streaming mix.
        assert_eq!(
            service.destination_tap(destination),
            Some(TapId::Bus(service.document().master().unwrap().id))
        );
        assert!(!service.remove_destination_mix(destination).unwrap());
    }

    #[test]
    fn reconciling_writes_only_when_a_mix_belongs_to_a_missing_destination() {
        let rig = rig();
        let service = &rig.service;
        let desktop = service.document().inputs[0].id;
        for id in [1, 2] {
            service
                .set_destination_mix(
                    DestinationId::from_raw(id),
                    Some(DestinationMix::Custom(vec![CustomMixEntry {
                        input: desktop,
                        gain: 1.0,
                        muted: false,
                        tap: TapPoint::PostFader,
                    }])),
                )
                .unwrap();
        }
        let saves = rig.repository.saves();
        let known = [DestinationId::from_raw(1), DestinationId::from_raw(2)];
        assert_eq!(service.reconcile_destinations(&known).unwrap(), 0);
        assert_eq!(rig.repository.saves(), saves);
        assert_eq!(
            service
                .reconcile_destinations(&[DestinationId::from_raw(2)])
                .unwrap(),
            1
        );
        assert_eq!(rig.repository.saves(), saves + 1);
        assert_eq!(service.document().routes.destination_mixes.len(), 1);
    }

    fn compressor(ratio: f32) -> Effect {
        Effect::Compressor(CompressorSettings {
            ratio,
            ..CompressorSettings::default()
        })
    }

    fn master_chain(engine: &RecordingEngine) -> Option<EffectChain> {
        let plan = engine.last();
        let master = plan.graph.unwrap().tap_node(TapId::Master).unwrap().key;
        plan.effects
            .unwrap()
            .into_iter()
            .find(|c| c.key == master)
            .map(|c| c.chain)
    }

    #[test]
    fn effect_edits_are_stored_sent_and_undone() {
        let rig = rig();
        let service = &rig.service;
        let master = NodeRef::Bus(service.document().master().unwrap().id);
        assert_eq!(rig.engine.last().effects, Some(Vec::new()));

        let eq = Effect::default_of(EffectKind::Eq);
        let gate = Effect::Gate(GateSettings::default());
        for (index, effect) in [(None, compressor(3.0)), (Some(0), eq), (None, gate)] {
            let outcome = service
                .add_effect(master, index, EffectSlot::new(effect))
                .unwrap();
            assert_eq!(outcome, EditOutcome::Applied);
        }
        let added = EffectChain::of(&[eq, compressor(3.0), gate]);
        assert_eq!(service.document().effect_chain(master), Some(&added));
        assert_eq!(master_chain(&rig.engine), Some(added.clone()));
        assert_eq!(rig.repository.saves(), 3);
        assert_eq!(
            rig.repository
                .stored()
                .unwrap()
                .document
                .effect_chain(master),
            Some(&added)
        );

        service.set_effect(master, 1, compressor(8.0)).unwrap();
        service.set_effect_bypass(master, 2, true).unwrap();
        service.set_effect_mix(master, 0, 0.25).unwrap();
        service.move_effect(master, 2, 0).unwrap();
        let mut edited = EffectChain::of(&[gate, eq, compressor(8.0)]);
        edited.slots[0].bypass = true;
        edited.slots[1].mix = 0.25;
        assert_eq!(master_chain(&rig.engine), Some(edited.clone()));
        // Setting what is already there changes nothing and adds no step.
        let plans = rig.engine.count();
        assert_eq!(
            service.set_effect_bypass(master, 0, true).unwrap(),
            EditOutcome::Unchanged
        );
        assert_eq!(rig.engine.count(), plans);

        // Each edit is one undo step, down to no chain at all.
        for _ in 0..4 {
            service.undo().unwrap();
        }
        assert_eq!(master_chain(&rig.engine), Some(added.clone()));
        for _ in 0..3 {
            service.undo().unwrap();
        }
        assert_eq!(service.document().effect_chain(master), None);
        assert_eq!(rig.engine.last().effects, Some(Vec::new()));
        for _ in 0..7 {
            service.redo().unwrap();
        }
        assert_eq!(master_chain(&rig.engine), Some(edited));

        for _ in 0..3 {
            service.remove_effect(master, 0).unwrap();
        }
        assert_eq!(service.document().effect_chain(master), None);
        assert_eq!(rig.engine.last().effects, Some(Vec::new()));
    }

    #[test]
    fn out_of_range_effect_values_are_refused_with_nothing_changed() {
        let rig = rig();
        let service = &rig.service;
        let master = NodeRef::Bus(service.document().master().unwrap().id);
        service
            .add_effect(master, None, EffectSlot::new(compressor(4.0)))
            .unwrap();
        let (saves, plans) = (rig.repository.saves(), rig.engine.count());
        let document = service.document();

        let error = service
            .set_effect(master, 0, compressor(150.0))
            .unwrap_err();
        assert_eq!(error.to_string(), "compressor ratio 150 is outside 1..=100");
        let error = service.set_effect_mix(master, 0, -0.5).unwrap_err();
        assert_eq!(
            error.to_string(),
            "compressor wet/dry mix -0.5 is outside 0..=1"
        );
        let delay = Effect::Delay(DelaySettings {
            max_time_ms: 200.0,
            time_ms: 300.0,
            ..DelaySettings::default()
        });
        let error = service
            .add_effect(master, None, EffectSlot::new(delay))
            .unwrap_err();
        assert_eq!(error.to_string(), "delay time (ms) 300 is outside 0..=200");
        assert!(matches!(
            service.set_effect(master, 0, Effect::default_of(EffectKind::Gate)),
            Err(AudioRoutingError::Effect(EffectError::WrongKind { .. }))
        ));
        assert!(matches!(
            service.set_effect_bypass(master, 3, true),
            Err(AudioRoutingError::Effect(EffectError::NoSuchEffect {
                index: 3,
                len: 1
            }))
        ));
        let missing = NodeRef::Bus(BusId::from_raw(999));
        assert!(matches!(
            service.add_effect(missing, None, EffectSlot::new(compressor(2.0))),
            Err(AudioRoutingError::Command(CommandError::UnknownNode(_)))
        ));

        assert_eq!(service.document(), document);
        assert_eq!(service.draft(), document);
        assert_eq!(rig.repository.saves(), saves);
        assert_eq!(rig.engine.count(), plans);
        // The only undo step is still the addition.
        service.undo().unwrap();
        assert!(!service.can_undo());
    }

    #[test]
    fn no_more_chains_than_the_engine_runs() {
        let rig = rig();
        let service = &rig.service;
        let slot = EffectSlot::new(compressor(2.0));
        let tracks: Vec<NodeRef> = service
            .document()
            .tracks
            .iter()
            .map(|t| NodeRef::Track(t.id))
            .collect();
        let mut nodes = tracks.clone();
        while nodes.len() < MAX_EFFECT_CHAINS + 1 {
            service
                .edit_with(|draft| {
                    Some(draft.add_bus_command("Aux", BusKind::Aux, ChannelLayout::Stereo))
                })
                .unwrap();
            nodes.push(NodeRef::Bus(service.document().buses.last().unwrap().id));
        }
        for node in &nodes[..MAX_EFFECT_CHAINS] {
            service.add_effect(*node, None, slot).unwrap();
        }
        assert!(matches!(
            service.add_effect(nodes[MAX_EFFECT_CHAINS], None, slot),
            Err(AudioRoutingError::Effect(EffectError::TooManyChains { .. }))
        ));
        // A node that has a chain can still take more effects.
        service.add_effect(nodes[0], None, slot).unwrap();
        assert_eq!(rig.engine.last().effects.unwrap().len(), MAX_EFFECT_CHAINS);
    }

    #[test]
    fn presets_save_apply_export_and_import() {
        let rig = rig();
        let service = &rig.service;
        let first = service.save_preset("Default").unwrap();
        assert_eq!(first, PresetId::from_raw(1));
        service
            .edit_with(|draft| {
                Some(draft.add_bus_command("Music", BusKind::Submix, ChannelLayout::Stereo))
            })
            .unwrap();
        assert_eq!(service.document().buses.len(), 2);

        assert_eq!(service.apply_preset(first).unwrap(), EditOutcome::Applied);
        assert_eq!(service.document().buses.len(), 1);
        assert!(service.document().next_id() > 11);
        // Undo of a preset brings the bus back.
        service.undo().unwrap();
        assert_eq!(service.document().buses.len(), 2);

        let bytes = service.export_preset(first).unwrap();
        let imported = service.import_preset(&bytes).unwrap();
        assert_eq!(imported, PresetId::from_raw(2), "the taken id is replaced");
        assert_eq!(service.presets().len(), 2);
        service.rename_preset(imported, "Imported").unwrap();
        assert!(matches!(
            service.rename_preset(imported, " "),
            Err(AudioRoutingError::InvalidName)
        ));
        service.delete_preset(first).unwrap();
        assert_eq!(service.presets()[0].name, "Imported");
        assert!(matches!(
            service.import_preset(&[200]),
            Err(AudioRoutingError::Import(_))
        ));

        // A preset whose routing does not validate is refused.
        let mut broken = service.presets()[0].clone();
        broken.document.tracks.clear();
        let bytes = rig.codec.encode(&broken).unwrap();
        assert!(matches!(
            service.import_preset(&bytes),
            Err(AudioRoutingError::InvalidPreset(_))
        ));
        assert_eq!(service.presets().len(), 1);
    }

    fn gain_of(service: &AudioRoutingService, node: NodeRef) -> f32 {
        service.document().strip(node).unwrap().gain
    }

    #[test]
    fn the_strip_edits_of_one_gesture_are_one_undo_step() {
        let rig = rig();
        let service = &rig.service;
        let document = service.document();
        let master = NodeRef::Bus(document.master().unwrap().id);
        let track = NodeRef::Track(document.tracks[0].id);
        let drag = Some(EditGesture(1));
        for gain in [0.9, 0.8, 0.7] {
            let strip = Strip {
                gain,
                ..Strip::default()
            };
            assert_eq!(
                service.set_strip(master, strip, drag).unwrap(),
                EditOutcome::Applied
            );
        }
        // Every edit was stored and sent as it came.
        assert_eq!(rig.repository.saves(), 3);
        assert_eq!(rig.engine.count(), 4);
        assert!((gain_of(service, master) - 0.7).abs() < f32::EPSILON);
        // One undo goes back to before the drag; one redo to its end.
        service.undo().unwrap();
        assert!((gain_of(service, master) - 1.0).abs() < f32::EPSILON);
        assert!(!service.can_undo());
        service.redo().unwrap();
        assert!((gain_of(service, master) - 0.7).abs() < f32::EPSILON);
        assert!(!service.can_redo());

        // The same gesture after an undo, on another node, or with no
        // gesture starts a new step.
        service.undo().unwrap();
        let half = Strip {
            gain: 0.5,
            ..Strip::default()
        };
        service.set_strip(master, half, drag).unwrap();
        service.set_strip(track, half, drag).unwrap();
        service.set_strip(track, Strip::default(), None).unwrap();
        service
            .set_strip(
                track,
                Strip {
                    muted: true,
                    ..Strip::default()
                },
                None,
            )
            .unwrap();
        let mut steps = 0;
        while service.can_undo() {
            service.undo().unwrap();
            steps += 1;
        }
        assert_eq!(steps, 4);
        assert_eq!(service.document(), document);
    }

    #[test]
    fn connection_gains_of_one_gesture_are_one_undo_step_and_reach_the_engine() {
        let rig = rig();
        let service = &rig.service;
        let document = service.document();
        let desktop = NodeRef::Input(document.inputs[0].id);
        let track = NodeRef::Track(document.tracks[1].id);
        service
            .edit_with(|draft| {
                draft.matrix_cell_command(document.inputs[0].id, document.tracks[1].id, true)
            })
            .unwrap();
        let connected = service.document();
        let gain_of = |service: &AudioRoutingService| {
            service
                .document()
                .connections
                .iter()
                .find(|c| c.from == desktop && c.to == track)
                .map(|c| c.gain)
        };
        assert_eq!(gain_of(service), Some(1.0));
        let plans = rig.engine.count();
        let held = Some(EditGesture(3));
        for gain in [0.9, 0.8, 0.5] {
            assert_eq!(
                service
                    .set_connection_gain(desktop, track, gain, held)
                    .unwrap(),
                EditOutcome::Applied
            );
        }
        assert_eq!(gain_of(service), Some(0.5));
        assert_eq!(
            rig.engine.count(),
            plans + 3,
            "each edit reached the engine"
        );
        assert_eq!(
            service
                .set_connection_gain(desktop, track, 0.5, held)
                .unwrap(),
            EditOutcome::Unchanged
        );
        // One undo goes back to before the key was held.
        service.undo().unwrap();
        assert_eq!(service.document(), connected);
        // A strip gesture with the same number on the track is its own
        // step.
        service
            .set_connection_gain(desktop, track, 0.25, Some(EditGesture(4)))
            .unwrap();
        service
            .set_strip(
                track,
                Strip {
                    gain: 0.5,
                    ..Strip::default()
                },
                Some(EditGesture(4)),
            )
            .unwrap();
        service.undo().unwrap();
        assert_eq!(gain_of(service), Some(0.25));
        service.undo().unwrap();
        assert_eq!(service.document(), connected);

        // Out of range, or no connection: refused, nothing changes.
        let saves = rig.repository.saves();
        for gain in [-0.5, 16.0, f32::NAN] {
            assert!(matches!(
                service.set_connection_gain(desktop, track, gain, None),
                Err(AudioRoutingError::InvalidConnectionGain(..))
            ));
        }
        let other = NodeRef::Track(document.tracks[2].id);
        assert!(matches!(
            service.set_connection_gain(desktop, other, 0.5, None),
            Err(AudioRoutingError::NoConnection(from, to)) if from == desktop && to == other
        ));
        assert_eq!(rig.repository.saves(), saves);
        assert_eq!(service.document(), connected);
    }

    #[test]
    fn input_trims_of_one_gesture_are_one_undo_step_and_reach_the_engine() {
        let rig = rig();
        let service = &rig.service;
        let document = service.document();
        let input = document.inputs[0].id;
        let trim_of = |service: &AudioRoutingService| service.document().inputs[0].trim;
        let drag = Some(EditGesture(9));
        for trim in [1.5, 2.0, 2.5] {
            assert_eq!(
                service.set_input_trim(input, trim, drag).unwrap(),
                EditOutcome::Applied
            );
        }
        assert_eq!(trim_of(service).to_bits(), 2.5_f32.to_bits());
        // The engine's source carries the trim.
        assert_eq!(
            rig.engine.last().sources[0].gain.to_bits(),
            2.5_f32.to_bits()
        );
        // The same trim again changes nothing.
        assert_eq!(
            service.set_input_trim(input, 2.5, drag).unwrap(),
            EditOutcome::Unchanged
        );
        service.undo().unwrap();
        assert_eq!(trim_of(service).to_bits(), 1.0_f32.to_bits());
        assert!(!service.can_undo(), "the drag was one step");
        assert_eq!(
            rig.engine.last().sources[0].gain.to_bits(),
            1.0_f32.to_bits()
        );

        // Out of range or an unknown input: refused, nothing changes.
        let saves = rig.repository.saves();
        for trim in [-0.5, 16.0, f32::NAN] {
            assert!(matches!(
                service.set_input_trim(input, trim, None),
                Err(AudioRoutingError::InvalidTrim(NodeRef::Input(id))) if id == input
            ));
        }
        let missing = InputId::from_raw(999);
        assert!(matches!(
            service.set_input_trim(missing, 2.0, None),
            Err(AudioRoutingError::Command(CommandError::UnknownNode(_)))
        ));
        assert_eq!(rig.repository.saves(), saves);
        assert_eq!(service.document(), document);
        assert!(service.can_redo(), "a refused edit keeps the redo");

        // A fader gesture and a trim gesture on the same input with
        // different numbers are two steps.
        service
            .set_input_trim(input, 2.0, Some(EditGesture(10)))
            .unwrap();
        let strip = Strip {
            gain: 0.5,
            ..Strip::default()
        };
        service
            .set_strip(NodeRef::Input(input), strip, Some(EditGesture(11)))
            .unwrap();
        service.undo().unwrap();
        assert_eq!(trim_of(service).to_bits(), 2.0_f32.to_bits());
        service.undo().unwrap();
        assert_eq!(service.document(), document);
    }

    #[test]
    fn a_gesture_ends_at_any_other_edit() {
        let rig = rig();
        let service = &rig.service;
        let master = NodeRef::Bus(service.document().master().unwrap().id);
        let gesture = Some(EditGesture(7));
        let quiet = |gain| Strip {
            gain,
            ..Strip::default()
        };
        service.set_strip(master, quiet(0.5), gesture).unwrap();
        service
            .edit_with(|draft| {
                Some(draft.add_bus_command("Music", BusKind::Submix, ChannelLayout::Stereo))
            })
            .unwrap();
        // Same gesture and node, but the bus was added in between.
        service.set_strip(master, quiet(0.25), gesture).unwrap();
        service.undo().unwrap();
        assert!((gain_of(service, master) - 0.5).abs() < f32::EPSILON);
        assert_eq!(service.document().buses.len(), 2);
        service.undo().unwrap();
        assert_eq!(service.document().buses.len(), 1);
        service.undo().unwrap();
        assert!((gain_of(service, master) - 1.0).abs() < f32::EPSILON);
        assert!(!service.can_undo());
    }

    #[test]
    fn the_effect_edits_of_one_gesture_are_one_undo_step() {
        let rig = rig();
        let service = &rig.service;
        let master = NodeRef::Bus(service.document().master().unwrap().id);
        service
            .add_effect(master, None, EffectSlot::new(compressor(2.0)))
            .unwrap();
        let drag = Some(EditGesture(3));
        for ratio in [3.0, 4.0, 5.0] {
            assert_eq!(
                service
                    .set_effect_in(master, 0, compressor(ratio), drag)
                    .unwrap(),
                EditOutcome::Applied
            );
        }
        // A value out of range is refused and leaves the gesture going.
        assert!(service
            .set_effect_in(master, 0, compressor(500.0), drag)
            .is_err());
        service
            .set_effect_in(master, 0, compressor(6.0), drag)
            .unwrap();
        assert_eq!(
            master_chain(&rig.engine),
            Some(EffectChain::of(&[compressor(6.0)]))
        );
        // A mix drag is a gesture of its own.
        let mix = Some(EditGesture(4));
        for share in [0.75, 0.5] {
            service.set_effect_mix_in(master, 0, share, mix).unwrap();
        }

        // Two undos: the mix drag, then the ratio drag, back to the chain
        // as it was added; the third removes the compressor.
        service.undo().unwrap();
        let mut ratio_six = EffectChain::of(&[compressor(6.0)]);
        assert_eq!(master_chain(&rig.engine), Some(ratio_six.clone()));
        service.undo().unwrap();
        assert_eq!(
            master_chain(&rig.engine),
            Some(EffectChain::of(&[compressor(2.0)]))
        );
        service.undo().unwrap();
        assert_eq!(service.document().effect_chain(master), None);
        assert!(!service.can_undo());
        for _ in 0..3 {
            service.redo().unwrap();
        }
        ratio_six.slots[0].mix = 0.5;
        assert_eq!(master_chain(&rig.engine), Some(ratio_six));
    }

    #[test]
    fn a_strip_edit_of_a_node_that_does_not_exist_changes_nothing() {
        let rig = rig();
        let service = &rig.service;
        let missing = NodeRef::Bus(BusId::from_raw(999));
        assert!(matches!(
            service.set_strip(missing, Strip::default(), Some(EditGesture(1))),
            Err(AudioRoutingError::Command(CommandError::UnknownNode(_)))
        ));
        assert!(!service.can_undo());
        assert_eq!(rig.repository.saves(), 0);
    }
}

//! The audio routing service: edits, undo and redo, presets, persistence
//! and the engine plan (ADR-0021).
//!
//! The service keeps two documents:
//!
//! - the **applied** one, which is valid, stored, and what the engine
//!   runs;
//! - the **draft**, which every edit changes. After each edit the draft
//!   is validated: if it is valid it is stored first, then becomes the
//!   applied document and its plan is sent to the engine; if not, the
//!   issues are returned and the engine keeps the applied routing. An
//!   invalid routing therefore never reaches the engine or the disk.
//!
//! Undo and redo walk the draft's history (at most [`MAX_HISTORY`]
//! steps). Removing a destination's mix (the destination was deleted)
//! applies to both documents at once and clears the history, so an undo
//! cannot bring back the mix of a destination that no longer exists.
//!
//! Every method may write the disk: call the service from a background
//! executor, never from the UI thread.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use openrecord_domain::audio_routing::limits::{is_valid_name, MAX_PRESETS};
use openrecord_domain::audio_routing::{
    default_document, validate, AudioRoutingState, CommandError, DestinationMix, PresetId,
    RoutingCommand, RoutingDocument, RoutingIssue, RoutingPreset, ValidatedRouting,
};
use openrecord_domain::ids::DestinationId;
use thiserror::Error;
use tracing::{info, warn};

use crate::errors::ApplicationError;
use crate::ports::audio_engine::{AudioEngineError, AudioEnginePort, MixPlan, TapId};
use crate::ports::audio_routing::{AudioPresetCodec, AudioRoutingRepository};
use crate::services::audio_plan::{build_plan, destination_tap};

/// Undo steps kept.
pub const MAX_HISTORY: usize = 100;

/// What an edit led to.
#[derive(Debug, Clone, PartialEq)]
pub enum EditOutcome {
    /// The draft is valid: it was stored and sent to the engine.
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
    /// The routing could not be stored. The draft keeps the edit; the
    /// applied routing, the file and the engine are unchanged.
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
    /// The undo history is empty.
    #[error("nothing to undo")]
    NothingToUndo,
    /// The redo history is empty.
    #[error("nothing to redo")]
    NothingToRedo,
}

struct Inner {
    applied: AudioRoutingState,
    draft: RoutingDocument,
    issues: Vec<RoutingIssue>,
    undo: Vec<RoutingCommand>,
    redo: Vec<RoutingCommand>,
    engine: Option<Arc<dyn AudioEnginePort>>,
}

/// The audio routing of one profile.
pub struct AudioRoutingService {
    repository: Arc<dyn AudioRoutingRepository>,
    codec: Arc<dyn AudioPresetCodec>,
    inner: Mutex<Inner>,
}

impl std::fmt::Debug for AudioRoutingService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioRoutingService")
            .finish_non_exhaustive()
    }
}

impl AudioRoutingService {
    /// Load the stored routing. A stored document that does not validate
    /// is replaced by the default routing in memory (nothing is written
    /// until the next edit).
    pub fn open(
        repository: Arc<dyn AudioRoutingRepository>,
        codec: Arc<dyn AudioPresetCodec>,
    ) -> Result<Self, AudioRoutingError> {
        let mut state = repository.load().map_err(AudioRoutingError::Storage)?;
        if let Err(issues) = validate(&state.document) {
            warn!(
                issues = issues.len(),
                "stored audio routing does not validate: default routing used"
            );
            state.document = default_document();
        }
        Ok(Self {
            repository,
            codec,
            inner: Mutex::new(Inner {
                draft: state.document.clone(),
                applied: state,
                issues: Vec::new(),
                undo: Vec::new(),
                redo: Vec::new(),
                engine: None,
            }),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        // Every change is made on clones and committed at the end, so a
        // panic while the lock was held left the state consistent.
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Send the applied routing to `engine` and keep it updated from now
    /// on.
    pub fn attach_engine(&self, engine: Arc<dyn AudioEnginePort>) -> Result<(), AudioRoutingError> {
        let mut inner = self.lock();
        engine.apply(build_plan(&applied(&inner)))?;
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

    /// The engine plan of the applied routing.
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
        let mut inner = self.lock();
        let mut draft = inner.draft.clone();
        let Some(command) = build(&mut draft) else {
            return Ok(EditOutcome::Unchanged);
        };
        let inverse = command.apply(&mut draft)?;
        inner.draft = draft;
        push_bounded(&mut inner.undo, inverse);
        inner.redo.clear();
        self.commit(&mut inner)
    }

    /// Undo the last edit of the draft.
    pub fn undo(&self) -> Result<EditOutcome, AudioRoutingError> {
        let mut inner = self.lock();
        let step = inner.undo.pop().ok_or(AudioRoutingError::NothingToUndo)?;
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
    }

    /// Validate the draft; if it is valid and differs from the applied
    /// routing, store it, then make it the applied one and send its plan.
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
        };
        self.store(inner, state)?;
        send(inner, &valid)?;
        Ok(EditOutcome::Applied)
    }

    fn store(&self, inner: &mut Inner, state: AudioRoutingState) -> Result<(), AudioRoutingError> {
        self.repository
            .save(&state)
            .map_err(AudioRoutingError::Storage)?;
        inner.applied = state;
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

    // -- presets ----------------------------------------------------------

    fn store_presets(
        &self,
        inner: &mut Inner,
        presets: Vec<RoutingPreset>,
    ) -> Result<(), AudioRoutingError> {
        let state = AudioRoutingState {
            document: inner.applied.document.clone(),
            presets,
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
        engine.apply(build_plan(valid))?;
    }
    Ok(())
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
        BusKind, CustomMixEntry, InputKind, MixRef, NodeRef, TapPoint,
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
    fn a_failed_write_keeps_the_applied_routing() {
        let rig = rig();
        let service = &rig.service;
        rig.repository.fail_saves(true);
        let error = service
            .edit_with(|draft| Some(draft.add_input_command("Mic", InputKind::DefaultCapture)))
            .unwrap_err();
        assert!(matches!(error, AudioRoutingError::Storage(_)));
        assert_eq!(service.document().inputs.len(), 1);
        assert_eq!(service.draft().inputs.len(), 2);
        assert_eq!(rig.engine.count(), 1);
        // The next edit retries the write with both changes.
        rig.repository.fail_saves(false);
        let id = service.document().tracks[1].id;
        let mut track = service.draft().track(id).unwrap().clone();
        track.name = "Voice".into();
        let outcome = service
            .edit(&RoutingCommand::UpdateTrack(Box::new(track)))
            .unwrap();
        assert_eq!(outcome, EditOutcome::Applied);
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
}

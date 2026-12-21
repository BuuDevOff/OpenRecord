//! Effect presets (TASK.md 6.7d, ADR-0071): a node's effect chain saved
//! under a name, next to the document, and applied to any node.
//!
//! Saving reads the applied routing, as saving a routing preset does.
//! Applying a preset replaces the chain of a node in the draft with a
//! copy of the preset's, through the same path as every effect edit: one
//! undo step, and a node that already has that chain is left unchanged.
//! Saving, renaming and deleting a preset are not undoable, like the
//! routing presets.

use openrecord_domain::audio_routing::limits::{is_valid_name, MAX_EFFECT_PRESETS};
use openrecord_domain::audio_routing::{
    factory_effect_presets, AudioRoutingState, CommandError, EffectPreset, EffectPresetId, NodeRef,
};

use super::{AudioRoutingError, AudioRoutingService, EditOutcome, Inner};

impl AudioRoutingService {
    /// The saved effect presets, in the user's order.
    pub fn effect_presets(&self) -> Vec<EffectPreset> {
        self.lock().applied.effect_presets.clone()
    }

    fn store_effect_presets(
        &self,
        inner: &mut Inner,
        effect_presets: Vec<EffectPreset>,
    ) -> Result<(), AudioRoutingError> {
        let state = AudioRoutingState {
            document: inner.applied.document.clone(),
            presets: inner.applied.presets.clone(),
            effect_presets,
        };
        self.store(inner, state)
    }

    /// Save the effect chain of `node` in the applied routing as an
    /// effect preset named `name`. Refused when `node` does not exist or
    /// has no effect.
    pub fn save_effect_preset(
        &self,
        node: NodeRef,
        name: &str,
    ) -> Result<EffectPresetId, AudioRoutingError> {
        if !is_valid_name(name) {
            return Err(AudioRoutingError::InvalidName);
        }
        let mut inner = self.lock();
        if !inner.applied.document.contains(node) {
            return Err(CommandError::UnknownNode(node).into());
        }
        let chain = inner
            .applied
            .document
            .effect_chain(node)
            .filter(|chain| !chain.is_empty())
            .cloned()
            .ok_or(AudioRoutingError::NoEffects(node))?;
        let mut presets = inner.applied.effect_presets.clone();
        if presets.len() >= MAX_EFFECT_PRESETS {
            return Err(AudioRoutingError::TooManyEffectPresets(MAX_EFFECT_PRESETS));
        }
        let id = next_effect_preset_id(&presets);
        presets.push(EffectPreset {
            id,
            name: name.to_owned(),
            chain,
        });
        self.store_effect_presets(&mut inner, presets)?;
        Ok(id)
    }

    /// Rename an effect preset.
    pub fn rename_effect_preset(
        &self,
        id: EffectPresetId,
        name: &str,
    ) -> Result<(), AudioRoutingError> {
        if !is_valid_name(name) {
            return Err(AudioRoutingError::InvalidName);
        }
        let mut inner = self.lock();
        let mut presets = inner.applied.effect_presets.clone();
        let preset = presets
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or(AudioRoutingError::UnknownEffectPreset(id))?;
        name.clone_into(&mut preset.name);
        self.store_effect_presets(&mut inner, presets)
    }

    /// Delete an effect preset. The nodes it was applied to keep their
    /// chains.
    pub fn delete_effect_preset(&self, id: EffectPresetId) -> Result<(), AudioRoutingError> {
        let mut inner = self.lock();
        let mut presets = inner.applied.effect_presets.clone();
        let before = presets.len();
        presets.retain(|p| p.id != id);
        if presets.len() == before {
            return Err(AudioRoutingError::UnknownEffectPreset(id));
        }
        self.store_effect_presets(&mut inner, presets)
    }

    /// Replace the chain of `node` in the draft with a copy of the effect
    /// preset `id`, as one undoable edit.
    pub fn apply_effect_preset(
        &self,
        id: EffectPresetId,
        node: NodeRef,
    ) -> Result<EditOutcome, AudioRoutingError> {
        let chain = self
            .lock()
            .applied
            .effect_presets
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.chain.clone())
            .ok_or(AudioRoutingError::UnknownEffectPreset(id))?;
        self.edit_effects(node, move |current| {
            *current = chain;
            Ok(())
        })
    }

    /// Add `preset`, read from a file the user picked, to the effect
    /// presets, under its name. It gets a new identifier when its own is
    /// taken or zero. Refused when it is not well formed or the list is
    /// full. Not undoable, like saving.
    pub fn import_effect_preset(
        &self,
        mut preset: EffectPreset,
    ) -> Result<EffectPresetId, AudioRoutingError> {
        if !is_valid_name(&preset.name) {
            return Err(AudioRoutingError::InvalidName);
        }
        if preset.chain.is_empty() || preset.chain.check().is_err() {
            return Err(AudioRoutingError::InvalidEffectPreset);
        }
        let mut inner = self.lock();
        let mut presets = inner.applied.effect_presets.clone();
        if presets.len() >= MAX_EFFECT_PRESETS {
            return Err(AudioRoutingError::TooManyEffectPresets(MAX_EFFECT_PRESETS));
        }
        if preset.id.get() == 0 || presets.iter().any(|p| p.id == preset.id) {
            preset.id = next_effect_preset_id(&presets);
        }
        let id = preset.id;
        presets.push(preset);
        self.store_effect_presets(&mut inner, presets)?;
        Ok(id)
    }

    /// Replace the chain of `node` in the draft with a copy of the
    /// factory preset `index` of [`factory_effect_presets`], as one
    /// undoable edit.
    pub fn apply_factory_effect_preset(
        &self,
        index: usize,
        node: NodeRef,
    ) -> Result<EditOutcome, AudioRoutingError> {
        let chain = factory_effect_presets()
            .into_iter()
            .nth(index)
            .map(|preset| preset.chain)
            .ok_or(AudioRoutingError::UnknownFactoryPreset(index))?;
        self.edit_effects(node, move |current| {
            *current = chain;
            Ok(())
        })
    }
}

fn next_effect_preset_id(presets: &[EffectPreset]) -> EffectPresetId {
    EffectPresetId::from_raw(presets.iter().map(|p| p.id.get()).max().unwrap_or(0) + 1)
}

#[cfg(test)]
mod tests {
    use openrecord_domain::audio_routing::{
        BusId, CompressorSettings, Effect, EffectChain, EffectKind, EffectSlot,
    };

    use super::super::tests::rig;
    use super::*;

    fn voice() -> EffectChain {
        let mut chain = EffectChain::of(&[
            Effect::default_of(EffectKind::Eq),
            Effect::Compressor(CompressorSettings {
                ratio: 4.0,
                ..CompressorSettings::default()
            }),
            Effect::default_of(EffectKind::Limiter),
        ]);
        chain.slots[1].mix = 0.5;
        chain.slots[2].bypass = true;
        chain
    }

    #[test]
    fn a_saved_chain_applies_to_another_node_as_one_undo_step() {
        let rig = rig();
        let service = &rig.service;
        let document = service.document();
        let master = NodeRef::Bus(document.master().unwrap().id);
        let desktop = NodeRef::Input(document.inputs[0].id);
        for slot in voice().slots {
            service.add_effect(master, None, slot).unwrap();
        }

        let id = service.save_effect_preset(master, "Voice").unwrap();
        assert_eq!(id, EffectPresetId::from_raw(1));
        let presets = service.effect_presets();
        assert_eq!(presets.len(), 1);
        assert_eq!(presets[0].name, "Voice");
        assert_eq!(presets[0].chain, voice());
        assert_eq!(rig.repository.stored().unwrap().effect_presets, presets);

        // The desktop input had one effect of its own: the preset replaces
        // it, and one undo brings it back.
        let own = Effect::default_of(EffectKind::Gate);
        service
            .add_effect(desktop, None, EffectSlot::new(own))
            .unwrap();
        let plans = rig.engine.count();
        assert_eq!(
            service.apply_effect_preset(id, desktop).unwrap(),
            EditOutcome::Applied
        );
        assert_eq!(service.document().effect_chain(desktop), Some(&voice()));
        assert_eq!(rig.engine.count(), plans + 1);
        // Applying it again changes nothing and adds no step.
        assert_eq!(
            service.apply_effect_preset(id, desktop).unwrap(),
            EditOutcome::Unchanged
        );
        assert_eq!(rig.engine.count(), plans + 1);
        service.undo().unwrap();
        assert_eq!(
            service.document().effect_chain(desktop),
            Some(&EffectChain::of(&[own]))
        );

        // The copy is the node's own: editing the master's chain leaves
        // the preset as it was saved.
        service.remove_effect(master, 0).unwrap();
        assert_eq!(service.effect_presets()[0].chain, voice());
    }

    #[test]
    fn presets_are_renamed_deleted_and_refused_with_nothing_changed() {
        let rig = rig();
        let service = &rig.service;
        let document = service.document();
        let master = NodeRef::Bus(document.master().unwrap().id);
        let track = NodeRef::Track(document.tracks[0].id);

        // Nothing to save on a node without effects, or a node that does
        // not exist.
        assert!(matches!(
            service.save_effect_preset(master, "Empty"),
            Err(AudioRoutingError::NoEffects(node)) if node == master
        ));
        let ghost = NodeRef::Bus(BusId::from_raw(9_999));
        assert!(matches!(
            service.save_effect_preset(ghost, "Ghost"),
            Err(AudioRoutingError::Command(CommandError::UnknownNode(_)))
        ));
        assert_eq!(rig.repository.saves(), 0);

        service
            .add_effect(
                master,
                None,
                EffectSlot::new(Effect::default_of(EffectKind::Limiter)),
            )
            .unwrap();
        let saves = rig.repository.saves();
        assert!(matches!(
            service.save_effect_preset(master, ""),
            Err(AudioRoutingError::InvalidName)
        ));
        let first = service.save_effect_preset(master, "Safety").unwrap();
        let second = service.save_effect_preset(master, "Safety 2").unwrap();
        assert_eq!(second, EffectPresetId::from_raw(2));
        assert_eq!(rig.repository.saves(), saves + 2);

        service.rename_effect_preset(first, "Ceiling").unwrap();
        assert_eq!(service.effect_presets()[0].name, "Ceiling");
        assert!(matches!(
            service.rename_effect_preset(first, "\u{7}"),
            Err(AudioRoutingError::InvalidName)
        ));
        service.delete_effect_preset(first).unwrap();
        let names: Vec<String> = service
            .effect_presets()
            .into_iter()
            .map(|p| p.name)
            .collect();
        assert_eq!(names, ["Safety 2"]);
        // A new preset never takes a number still in use.
        assert_eq!(
            service.save_effect_preset(master, "Again").unwrap(),
            EffectPresetId::from_raw(3)
        );

        let saves = rig.repository.saves();
        for result in [
            service
                .rename_effect_preset(first, "Gone")
                .map(|()| EditOutcome::Unchanged),
            service
                .delete_effect_preset(first)
                .map(|()| EditOutcome::Unchanged),
            service.apply_effect_preset(first, track),
        ] {
            assert!(matches!(
                result,
                Err(AudioRoutingError::UnknownEffectPreset(id)) if id == first
            ));
        }
        assert!(matches!(
            service.apply_effect_preset(second, ghost),
            Err(AudioRoutingError::Command(CommandError::UnknownNode(_)))
        ));
        assert_eq!(rig.repository.saves(), saves);
        assert_eq!(service.document().effect_chain(track), None);
    }

    #[test]
    fn the_preset_list_is_bounded() {
        let rig = rig();
        let service = &rig.service;
        let master = NodeRef::Bus(service.document().master().unwrap().id);
        service
            .add_effect(
                master,
                None,
                EffectSlot::new(Effect::default_of(EffectKind::Gate)),
            )
            .unwrap();
        for n in 0..MAX_EFFECT_PRESETS {
            service
                .save_effect_preset(master, &format!("Gate {n}"))
                .unwrap();
        }
        assert!(matches!(
            service.save_effect_preset(master, "One more"),
            Err(AudioRoutingError::TooManyEffectPresets(MAX_EFFECT_PRESETS))
        ));
        assert_eq!(service.effect_presets().len(), MAX_EFFECT_PRESETS);
    }

    #[test]
    fn a_factory_preset_applies_as_one_undo_step_and_saves_nothing() {
        let rig = rig();
        let service = &rig.service;
        let document = service.document();
        let mic = NodeRef::Input(document.inputs[0].id);
        let voice = &factory_effect_presets()[0];
        assert_eq!(
            service.apply_factory_effect_preset(0, mic).unwrap(),
            EditOutcome::Applied
        );
        assert_eq!(service.document().effect_chain(mic), Some(&voice.chain));
        assert_eq!(service.effect_presets(), Vec::new(), "not a saved preset");
        assert_eq!(
            service.apply_factory_effect_preset(0, mic).unwrap(),
            EditOutcome::Unchanged
        );
        assert!(matches!(
            service.apply_factory_effect_preset(99, mic),
            Err(AudioRoutingError::UnknownFactoryPreset(99))
        ));
        service.undo().unwrap();
        assert_eq!(service.document().effect_chain(mic), None);
    }

    #[test]
    fn an_imported_preset_is_kept_under_a_free_id_and_a_bad_one_refused() {
        let rig = rig();
        let service = &rig.service;
        let master = NodeRef::Bus(service.document().master().unwrap().id);
        for slot in voice().slots {
            service.add_effect(master, None, slot).unwrap();
        }
        let own = service.save_effect_preset(master, "Voice").unwrap();
        // A file of this machine's own preset 1: a new identifier.
        let imported = service
            .import_effect_preset(EffectPreset {
                id: own,
                name: "Voice from a friend".into(),
                chain: voice(),
            })
            .unwrap();
        assert_eq!(imported, EffectPresetId::from_raw(2));
        let presets = service.effect_presets();
        assert_eq!(presets.len(), 2);
        assert_eq!(presets[1].name, "Voice from a friend");
        assert_eq!(presets[1].chain, voice());
        assert_eq!(rig.repository.stored().unwrap().effect_presets, presets);

        let saves = rig.repository.saves();
        let bad = |name: &str, chain: EffectChain| EffectPreset {
            id: EffectPresetId::from_raw(9),
            name: name.into(),
            chain,
        };
        assert!(matches!(
            service.import_effect_preset(bad("", voice())),
            Err(AudioRoutingError::InvalidName)
        ));
        assert!(matches!(
            service.import_effect_preset(bad("Empty", EffectChain::default())),
            Err(AudioRoutingError::InvalidEffectPreset)
        ));
        let loud = EffectChain::of(&[Effect::Compressor(CompressorSettings {
            ratio: 1_000.0,
            ..CompressorSettings::default()
        })]);
        assert!(matches!(
            service.import_effect_preset(bad("Loud", loud)),
            Err(AudioRoutingError::InvalidEffectPreset)
        ));
        assert_eq!(rig.repository.saves(), saves, "nothing stored");
        assert_eq!(service.effect_presets().len(), 2);
    }
}

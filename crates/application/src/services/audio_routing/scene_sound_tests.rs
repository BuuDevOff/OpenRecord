//! The troubles of the scenes' sound through the routing (ADR-0333), with
//! an engine that has them ready: nothing is opened.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use openrecord_domain::audio_routing::InputKind;
use openrecord_domain::ids::SourceId;

use super::*;
use crate::in_memory::InMemoryAudioRoutingRepository;
use crate::ports::audio::{AudioDeviceError, AudioEndpointInfo};
use crate::ports::audio_engine::{
    AudioEngineError, AudioEngineMetrics, AudioEnginePort, AudioMeterSource, AudioTapStream,
    MeterReading, MixPlan, SoundProblem, TapConfig, TapId,
};
use crate::services::audio_routing::tests::MemoryCodec;

#[derive(Default)]
struct Engine(Mutex<HashMap<SourceKey, SoundTrouble>>);

#[derive(Debug)]
struct NoMeters;

impl AudioMeterSource for NoMeters {
    fn read(&self, out: &mut Vec<MeterReading>) {
        out.clear();
    }
}

impl AudioEnginePort for Engine {
    fn apply(&self, _plan: MixPlan) -> Result<(), AudioEngineError> {
        Ok(())
    }

    fn open_tap(&self, _: TapId, _: TapConfig) -> Result<AudioTapStream, AudioEngineError> {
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

    fn sound_trouble(&self, key: SourceKey) -> Option<SoundTrouble> {
        self.0.lock().unwrap().get(&key).cloned()
    }
}

#[test]
fn the_troubles_are_told_by_source_of_the_scenes() {
    let service = AudioRoutingService::open(
        Arc::new(InMemoryAudioRoutingRepository::default()),
        Arc::new(MemoryCodec::default()),
    )
    .unwrap();
    let source = SourceId::from_raw(70);
    let add = service
        .draft()
        .add_input_command("Clip", InputKind::SceneSource(source));
    service.edit(&add).unwrap();
    assert!(service.scene_sound_troubles().is_empty(), "no engine");

    let engine = Arc::new(Engine::default());
    service.attach_engine(Arc::clone(&engine) as _).unwrap();
    assert!(service.scene_sound_troubles().is_empty());
    let trouble = SoundTrouble {
        path: "clip.mp4".to_owned(),
        problem: SoundProblem::NoSound,
    };
    // Every input has one: only that of the scene's source is told.
    for input in &service.document().inputs {
        let mut troubles = engine.0.lock().unwrap();
        troubles.insert(SourceKey(input.id.get()), trouble.clone());
    }
    assert!(service.document().inputs.len() > 1);
    assert_eq!(service.scene_sound_troubles(), [(source, trouble)]);
}

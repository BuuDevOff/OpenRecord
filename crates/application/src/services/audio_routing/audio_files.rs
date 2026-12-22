//! Media file inputs (ADR-0173): the engine learns the files of the
//! routing before each plan that reads them, and a file can be played
//! from its start again.

use openrecord_domain::audio_routing::InputId;

use super::AudioRoutingService;
use crate::ports::audio_engine::SourceKey;

impl AudioRoutingService {
    /// Play the audio file of media file input `input` from its start
    /// again, as when its scene becomes active. Returns whether the
    /// engine had a stream of that file open; `false` without an engine.
    pub fn restart_audio_file(&self, input: InputId) -> bool {
        let engine = self.lock().engine.clone();
        engine.is_some_and(|engine| engine.restart_audio_file(SourceKey(input.get())))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use openrecord_domain::audio_routing::{default_document, InputKind};

    use super::*;
    use crate::in_memory::InMemoryAudioRoutingRepository;
    use crate::ports::audio::{AudioDeviceError, AudioEndpointInfo, EndpointSelector};
    use crate::ports::audio_engine::{
        AudioEngineError, AudioEngineMetrics, AudioEnginePort, AudioFileSource, AudioMeterSource,
        AudioTapStream, MeterReading, MixPlan, TapConfig, TapId,
    };
    use crate::services::audio_routing::tests::MemoryCodec;

    #[derive(Debug, Clone, PartialEq)]
    enum Call {
        Files(Vec<AudioFileSource>),
        Plan(MixPlan),
        Restart(SourceKey),
    }

    /// An engine that records what it is told, in order.
    #[derive(Debug, Default)]
    struct FileEngine {
        calls: Mutex<Vec<Call>>,
    }

    #[derive(Debug)]
    struct NoMeters;

    impl AudioMeterSource for NoMeters {
        fn read(&self, out: &mut Vec<MeterReading>) {
            out.clear();
        }
    }

    impl AudioEnginePort for FileEngine {
        fn apply(&self, plan: MixPlan) -> Result<(), AudioEngineError> {
            plan.validate()?;
            self.calls.lock().unwrap().push(Call::Plan(plan));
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

        fn set_audio_files(&self, files: Vec<AudioFileSource>) {
            self.calls.lock().unwrap().push(Call::Files(files));
        }

        fn restart_audio_file(&self, key: SourceKey) -> bool {
            self.calls.lock().unwrap().push(Call::Restart(key));
            true
        }
    }

    fn service() -> AudioRoutingService {
        AudioRoutingService::open(
            Arc::new(InMemoryAudioRoutingRepository::default()),
            Arc::new(MemoryCodec::default()),
        )
        .unwrap()
    }

    #[test]
    fn the_engine_learns_the_files_before_every_plan_that_reads_them() {
        let service = service();
        let engine = Arc::new(FileEngine::default());
        service.attach_engine(engine.clone()).unwrap();
        let add = default_document().add_input_command(
            "Intro",
            InputKind::MediaFile {
                path: "intro.wav".into(),
                looping: true,
            },
        );
        service.edit(&add).unwrap();
        let input = service.document().inputs[1].id;
        let key = SourceKey(input.get());

        let calls = engine.calls.lock().unwrap().clone();
        // Attach: no file, then the plan; the edit: the file, then the
        // plan whose source reads it.
        assert_eq!(calls.len(), 4);
        assert_eq!(calls[0], Call::Files(Vec::new()));
        assert!(matches!(&calls[1], Call::Plan(plan) if plan.sources.len() == 1));
        let Call::Files(files) = &calls[2] else {
            panic!("files before the plan: {calls:?}");
        };
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].key, key);
        assert_eq!(files[0].path, "intro.wav");
        assert!(files[0].looping);
        let Call::Plan(plan) = &calls[3] else {
            panic!("then the plan: {calls:?}");
        };
        let source = plan.sources.iter().find(|s| s.key == key).unwrap();
        let EndpointSelector::Device(device) = &source.endpoint else {
            panic!("a file endpoint");
        };
        assert_eq!(device.id, files[0].endpoint);

        // Undo removes the input: the engine forgets the file.
        service.undo().unwrap();
        let calls = engine.calls.lock().unwrap().clone();
        assert_eq!(calls[4], Call::Files(Vec::new()));
    }

    #[test]
    fn a_restart_reaches_the_engine_for_the_input_s_source() {
        let service = service();
        let input = service.document().inputs[0].id;
        assert!(!service.restart_audio_file(input), "no engine yet");
        let engine = Arc::new(FileEngine::default());
        service.attach_engine(engine.clone()).unwrap();
        assert!(service.restart_audio_file(input));
        let calls = engine.calls.lock().unwrap().clone();
        assert_eq!(calls.last(), Some(&Call::Restart(SourceKey(input.get()))));
    }
}

//! What a device backend and the plugins offer as inputs of the routing
//! (ADR-0323, ADR-0342).

use std::sync::Arc;

use openrecord_domain::audio_routing::{DeviceRef, InputKind};

use crate::ports::audio::{AudioDeviceBackend, AudioDeviceError, AudioFlow, EndpointState};
use crate::ports::audio_inputs::{AudioInputOffers, InputOffer, InputOffers};
use crate::ports::plugin_effects::{NoPluginEffects, PluginEffects};
use crate::ports::plugin_sounds::{NoPluginSounds, PluginSoundSource, PluginSounds};

/// The active endpoints and the running applications of a backend, and
/// the plugins that provide sound. Reads properties, audio sessions and
/// the plugins' manifests only.
#[derive(Debug, Clone)]
pub struct BackendInputOffers {
    backend: Arc<dyn AudioDeviceBackend>,
    plugins: Arc<dyn PluginSounds>,
    effects: Arc<dyn PluginEffects>,
}

impl BackendInputOffers {
    /// The inputs `backend` can capture.
    #[must_use]
    pub fn new(backend: Arc<dyn AudioDeviceBackend>) -> Self {
        Self {
            backend,
            plugins: NoPluginSounds::shared(),
            effects: NoPluginEffects::shared(),
        }
    }

    /// These, and the sounds of `plugins`.
    #[must_use]
    pub fn with_plugins(mut self, plugins: Arc<dyn PluginSounds>) -> Self {
        self.plugins = plugins;
        self
    }

    /// These, and the effects of `effects`.
    #[must_use]
    pub fn with_effects(mut self, effects: Arc<dyn PluginEffects>) -> Self {
        self.effects = effects;
        self
    }
}

impl AudioInputOffers for BackendInputOffers {
    fn offers(&self) -> Result<InputOffers, AudioDeviceError> {
        let endpoints = self.backend.enumerate()?;
        let mut devices = Vec::new();
        for flow in [AudioFlow::Capture, AudioFlow::Render] {
            let active: Vec<_> = endpoints
                .iter()
                .filter(|e| e.flow == flow && e.state == EndpointState::Active)
                .collect();
            if active.iter().any(|e| e.is_default_console) {
                devices.push(InputOffer {
                    name: None,
                    kind: match flow {
                        AudioFlow::Capture => InputKind::DefaultCapture,
                        AudioFlow::Render => InputKind::DefaultLoopback,
                    },
                });
            }
            devices.extend(active.into_iter().map(|endpoint| {
                let device = DeviceRef {
                    endpoint_id: endpoint.id.as_str().to_owned(),
                    name_hint: Some(endpoint.name.clone()),
                    stable_id: None,
                };
                InputOffer {
                    name: Some(endpoint.name.clone()),
                    kind: match flow {
                        AudioFlow::Capture => InputKind::Capture(device),
                        AudioFlow::Render => InputKind::Loopback(device),
                    },
                }
            }));
        }
        let (applications, applications_refused) = match self.backend.running_applications() {
            Ok(running) => {
                let offers = running
                    .into_iter()
                    .map(|application| InputOffer {
                        name: Some(application.name),
                        kind: InputKind::Application {
                            executable: application.executable,
                        },
                    })
                    .collect();
                (offers, None)
            }
            Err(error) => (Vec::new(), Some(error.to_string())),
        };
        Ok(InputOffers {
            devices,
            applications,
            applications_refused,
            plugins: self
                .plugins
                .sources()
                .into_iter()
                .map(|source| InputOffer {
                    kind: InputKind::of_plugin(&source.plugin),
                    name: Some(source.name),
                })
                .collect(),
        })
    }

    fn plugins(&self) -> Vec<PluginSoundSource> {
        self.plugins.sources()
    }

    fn effects(&self) -> Vec<PluginSoundSource> {
        self.effects.effects()
    }
}

#[cfg(test)]
mod tests {
    use crossbeam_channel::Sender;

    use super::*;
    use crate::ports::audio::{
        AudioDeviceEvent, AudioDeviceSubscription, AudioEndpointId, AudioEndpointInfo,
        PendingAudioStream, RunningApplication,
    };
    use crate::ports::capture::CaptureSourceId;

    /// Listed devices; `playing` is `None` where no application can be
    /// captured.
    #[derive(Debug)]
    struct Listed {
        endpoints: Vec<AudioEndpointInfo>,
        playing: Option<Vec<RunningApplication>>,
    }

    impl AudioDeviceBackend for Listed {
        fn backend_id(&self) -> &'static str {
            "listed"
        }

        fn enumerate(&self) -> Result<Vec<AudioEndpointInfo>, AudioDeviceError> {
            Ok(self.endpoints.clone())
        }

        fn open_loopback(
            &self,
            _: &AudioEndpointId,
        ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
            panic!("listing opens nothing")
        }

        fn open_capture(
            &self,
            _: &AudioEndpointId,
        ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
            panic!("listing opens nothing")
        }

        fn subscribe(
            &self,
            _: Sender<AudioDeviceEvent>,
        ) -> Result<Box<dyn AudioDeviceSubscription>, AudioDeviceError> {
            panic!("listing subscribes to nothing")
        }

        fn running_applications(&self) -> Result<Vec<RunningApplication>, AudioDeviceError> {
            self.playing
                .clone()
                .ok_or_else(|| AudioDeviceError::Unsupported("an old build".into()))
        }
    }

    fn endpoint(id: &str, flow: AudioFlow, state: EndpointState, first: bool) -> AudioEndpointInfo {
        AudioEndpointInfo {
            id: AudioEndpointId::new(id),
            name: format!("The {id}"),
            flow,
            state,
            is_default_console: first,
            is_default_communications: first,
            device_format: None,
        }
    }

    fn device(id: &str) -> DeviceRef {
        DeviceRef {
            endpoint_id: id.to_owned(),
            name_hint: Some(format!("The {id}")),
            stable_id: None,
        }
    }

    #[test]
    fn the_active_devices_and_the_applications_playing_are_offered() {
        let backend = Listed {
            endpoints: vec![
                endpoint("speakers", AudioFlow::Render, EndpointState::Active, true),
                endpoint("mic", AudioFlow::Capture, EndpointState::Active, true),
                endpoint("line", AudioFlow::Capture, EndpointState::Active, false),
                endpoint("gone", AudioFlow::Capture, EndpointState::Unplugged, false),
            ],
            playing: Some(vec![RunningApplication {
                executable: "game.exe".into(),
                name: "A Game".into(),
                source: CaptureSourceId::new("20"),
            }]),
        };
        let offers = BackendInputOffers::new(Arc::new(backend)).offers().unwrap();
        let kinds: Vec<InputKind> = offers.devices.iter().map(|o| o.kind.clone()).collect();
        assert_eq!(
            kinds,
            [
                InputKind::DefaultCapture,
                InputKind::Capture(device("mic")),
                InputKind::Capture(device("line")),
                InputKind::DefaultLoopback,
                InputKind::Loopback(device("speakers")),
            ]
        );
        assert_eq!(offers.devices[0].name, None);
        assert_eq!(offers.devices[2].name.as_deref(), Some("The line"));
        assert_eq!(
            offers.applications,
            [InputOffer {
                name: Some("A Game".into()),
                kind: InputKind::Application {
                    executable: "game.exe".into()
                },
            }]
        );
        assert_eq!(offers.applications_refused, None);
    }

    #[test]
    fn without_application_capture_the_devices_are_offered_and_the_reason_said() {
        let backend = Listed {
            endpoints: vec![endpoint(
                "mic",
                AudioFlow::Capture,
                EndpointState::Active,
                false,
            )],
            playing: None,
        };
        let offers = BackendInputOffers::new(Arc::new(backend)).offers().unwrap();
        // No default microphone: only the device itself.
        assert_eq!(offers.devices.len(), 1);
        assert_eq!(offers.applications, []);
        let refused = offers.applications_refused.expect("a reason");
        assert!(refused.contains("an old build"), "{refused}");
    }
}

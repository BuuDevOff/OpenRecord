//! What Settings > Audio offers to add as an input of the routing
//! (TASK.md 6.2, ADR-0323): the microphones, the playback devices and the
//! applications this computer has now, and the plugins that provide
//! sound (ADR-0342).

use openrecord_domain::audio_routing::InputKind;

use crate::ports::audio::AudioDeviceError;
use crate::ports::plugin_sounds::PluginSoundSource;

/// Something that can become an input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputOffer {
    /// The device's or the application's name, as the system shows it;
    /// `None` for the default microphone and the default playback device,
    /// which the interface names in its language.
    pub name: Option<String>,
    /// What the input captures.
    pub kind: InputKind,
}

/// Everything that can become an input now.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InputOffers {
    /// The default microphone, each active recording device, the default
    /// playback device, then each active one. A default is offered only
    /// when there is a device behind it.
    pub devices: Vec<InputOffer>,
    /// The applications playing audio now.
    pub applications: Vec<InputOffer>,
    /// Why no application can be captured here, when none can.
    pub applications_refused: Option<String>,
    /// The installed plugins that provide sound, on or off.
    pub plugins: Vec<InputOffer>,
}

/// Lists what can become an input. Reads properties only and opens
/// nothing; call it off the UI thread, when the user asks.
pub trait AudioInputOffers: Send + Sync {
    /// What can become an input now.
    ///
    /// # Errors
    ///
    /// The backend's error when its devices cannot be listed. A backend
    /// that captures no application is no error
    /// ([`InputOffers::applications_refused`]).
    fn offers(&self) -> Result<InputOffers, AudioDeviceError>;

    /// The installed plugins that provide sound, and where each stands.
    fn plugins(&self) -> Vec<PluginSoundSource> {
        Vec::new()
    }

    /// The installed plugins that make an audio effect, and where each
    /// stands (ADR-0449).
    fn effects(&self) -> Vec<PluginSoundSource> {
        Vec::new()
    }
}

/// No inputs to offer: a build or a test without an audio backend.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoAudioInputOffers;

impl AudioInputOffers for NoAudioInputOffers {
    fn offers(&self) -> Result<InputOffers, AudioDeviceError> {
        Err(AudioDeviceError::Unsupported(
            "audio devices are not available in this build".into(),
        ))
    }
}

//! What a plugin is and what it may do.

use std::mem::discriminant;

/// How a plugin runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PluginKind {
    /// A WebAssembly component inside Open Record, under the sandbox.
    Component,
    /// A separate native process, with the user's rights. Not a sandbox.
    MediaProcess,
    /// A JavaScript or Lua script, run by Open Record's own script host in
    /// a process of its own. It is offered only what it was granted
    /// (ADR-0454).
    Script,
    /// Shaders that Open Record checks and runs on the graphics card. No
    /// program of the plugin runs (ADR-0455).
    Effect,
}

/// How much a capability lets a plugin do. Installing a plugin that asks
/// for an [`Elevated`](CapabilityRisk::Elevated) capability needs an
/// explicit check box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CapabilityRisk {
    /// Reads state or keeps its own data.
    Low,
    /// Acts for the user, reads what others write, or handles media.
    Elevated,
}

/// One power a plugin asks for in its manifest. Network access is
/// deliberately absent from host API 0.1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Capability {
    /// Read the scene list and the active scene.
    ReadScenes,
    /// Switch the active scene.
    SwitchScenes,
    /// Read stream and recording state and statistics.
    ReadOutputState,
    /// Start and stop recordings and streams.
    ControlOutputs,
    /// Receive chat messages from the unified chat.
    ReadChat,
    /// Send chat messages as the user.
    SendChat,
    /// Show system notifications (ADR-0065).
    Notify,
    /// Keep data in its own folder, up to `quota_bytes`.
    Storage {
        /// Most bytes the plugin's data folder may hold.
        quota_bytes: u64,
    },
    /// Provide a video source (media plugins only).
    VideoSource,
    /// Provide an audio source. Both kinds since host API 0.1.2
    /// (ADR-0342).
    AudioSource,
    /// Process an audio track (media plugins only).
    AudioEffect,
    /// Process a video frame (media plugins only).
    VideoFilter,
    /// Receive the encoded stream, to send it to a destination of its own
    /// (media plugins only).
    StreamOutput,
    /// Read how many people watch the user's streams (host API 0.1.3, media
    /// plugins only for now, ADR-0450).
    ReadViewers,
    /// Change the picture of a source on the graphics card, without being
    /// given it (effects only, host API 0.1.4, ADR-0455).
    GpuFilter,
    /// Know the level, the frequencies and the shape of the wave of a sound of
    /// the mixer (media plugins and scripts, host API 0.1.4, ADR-0459).
    /// Elevated: it tells when somebody speaks, and the wave asked at its
    /// finest and kept is a rough copy of the sound.
    AudioAnalysis,
    /// Be told what the computer plays (host API 0.1.4, media plugins and
    /// scripts only, ADR-0460).
    MediaSession,
    /// Offer actions the user gives shortcuts to (host API 0.1.4, media
    /// plugins and scripts only, ADR-0462).
    Hotkeys,
    /// Be told which keys, mouse buttons and gamepad controls are used,
    /// while a source of the plugin is shown (media plugins only, host API
    /// 0.1.4, ADR-0461).
    InputEvents,
}

impl Capability {
    /// How much the capability lets a plugin do.
    #[must_use]
    pub fn risk(&self) -> CapabilityRisk {
        match self {
            Self::ReadScenes
            | Self::ReadOutputState
            | Self::ReadViewers
            | Self::GpuFilter
            | Self::Hotkeys
            | Self::Notify
            | Self::Storage { .. } => CapabilityRisk::Low,
            Self::SwitchScenes
            | Self::ControlOutputs
            | Self::ReadChat
            | Self::SendChat
            | Self::VideoSource
            | Self::AudioSource
            | Self::AudioEffect
            | Self::VideoFilter
            | Self::StreamOutput
            | Self::AudioAnalysis
            | Self::MediaSession
            | Self::InputEvents => CapabilityRisk::Elevated,
        }
    }

    /// Whether a plugin of `kind` may ask for this capability: a component
    /// takes part in no media but its own sound, which is small enough for
    /// it (ADR-0342); media plugins and scripts may ask for all of them but
    /// the one of effects, which is the only one effects have, and a script
    /// is not told what the user types (ADR-0461).
    #[must_use]
    pub fn allowed_for(&self, kind: PluginKind) -> bool {
        if kind == PluginKind::Effect || matches!(self, Self::GpuFilter) {
            return kind == PluginKind::Effect && matches!(self, Self::GpuFilter);
        }
        if matches!(self, Self::InputEvents) {
            return kind == PluginKind::MediaProcess;
        }
        let media_only = matches!(
            self,
            Self::VideoSource
                | Self::AudioEffect
                | Self::VideoFilter
                | Self::StreamOutput
                | Self::ReadViewers
                | Self::AudioAnalysis
                | Self::MediaSession
                | Self::Hotkeys
        );
        !media_only || kind != PluginKind::Component
    }

    /// Whether `self` and `other` are the same capability, whatever their
    /// storage quotas.
    pub(super) fn same_as(&self, other: &Self) -> bool {
        discriminant(self) == discriminant(other)
    }

    /// Whether granting `self` grants `requested` too: the same
    /// capability and, for storage, a quota at least as large.
    pub(super) fn covers(&self, requested: &Self) -> bool {
        match (self, requested) {
            (
                Self::Storage {
                    quota_bytes: granted,
                },
                Self::Storage {
                    quota_bytes: wanted,
                },
            ) => granted >= wanted,
            _ => self == requested,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Capability; 16] = [
        Capability::ReadScenes,
        Capability::SwitchScenes,
        Capability::ReadOutputState,
        Capability::ControlOutputs,
        Capability::ReadChat,
        Capability::SendChat,
        Capability::Notify,
        Capability::Storage { quota_bytes: 1 },
        Capability::VideoSource,
        Capability::AudioSource,
        Capability::AudioEffect,
        Capability::VideoFilter,
        Capability::StreamOutput,
        Capability::AudioAnalysis,
        Capability::MediaSession,
        Capability::Hotkeys,
    ];

    #[test]
    fn risks_follow_adr_0064() {
        let low: Vec<Capability> = ALL
            .into_iter()
            .filter(|capability| capability.risk() == CapabilityRisk::Low)
            .collect();
        assert_eq!(
            low,
            vec![
                Capability::ReadScenes,
                Capability::ReadOutputState,
                Capability::Notify,
                Capability::Storage { quota_bytes: 1 },
                Capability::Hotkeys,
            ]
        );
    }

    #[test]
    fn an_effect_has_one_capability_and_keeps_it_for_itself() {
        assert!(Capability::GpuFilter.allowed_for(PluginKind::Effect));
        assert!(ALL
            .iter()
            .all(|other| !other.allowed_for(PluginKind::Effect)));
        for kind in [
            PluginKind::Component,
            PluginKind::MediaProcess,
            PluginKind::Script,
        ] {
            assert!(!Capability::GpuFilter.allowed_for(kind));
        }
    }

    #[test]
    fn media_capabilities_but_an_audio_source_are_for_media_plugins_only() {
        for capability in ALL {
            for kind in [PluginKind::MediaProcess, PluginKind::Script] {
                assert!(capability.allowed_for(kind), "{capability:?}");
            }
        }
        let for_components: Vec<Capability> = ALL
            .into_iter()
            .filter(|capability| !capability.allowed_for(PluginKind::Component))
            .collect();
        assert_eq!(
            for_components,
            vec![
                Capability::VideoSource,
                Capability::AudioEffect,
                Capability::VideoFilter,
                Capability::StreamOutput,
                Capability::AudioAnalysis,
                Capability::MediaSession,
                Capability::Hotkeys,
            ]
        );
    }

    #[test]
    fn what_the_user_types_is_for_programs_only_and_needs_a_check_box() {
        assert_eq!(Capability::InputEvents.risk(), CapabilityRisk::Elevated);
        assert!(Capability::InputEvents.allowed_for(PluginKind::MediaProcess));
        for kind in [
            PluginKind::Component,
            PluginKind::Script,
            PluginKind::Effect,
        ] {
            assert!(!Capability::InputEvents.allowed_for(kind), "{kind:?}");
        }
    }

    #[test]
    fn a_larger_storage_quota_covers_a_smaller_one() {
        let small = Capability::Storage { quota_bytes: 10 };
        let large = Capability::Storage { quota_bytes: 20 };
        assert!(large.covers(&small));
        assert!(large.covers(&large));
        assert!(!small.covers(&large));
        assert!(small.same_as(&large));
        assert!(!small.covers(&Capability::Notify));
        assert!(Capability::Notify.covers(&Capability::Notify));
        assert!(!Capability::Notify.covers(&Capability::ReadChat));
        assert!(!Capability::Notify.same_as(&Capability::ReadChat));
    }
}

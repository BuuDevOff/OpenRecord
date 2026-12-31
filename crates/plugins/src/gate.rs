//! The capability model the host checks before it grants anything
//! (ADR-0064).
//!
//! A [`CapabilityGate`] is made from a valid manifest and the
//! capabilities the user granted, only when the grants cover every
//! capability the manifest asks for: consent is all or nothing in
//! version 1. It then holds what the manifest asked for, never more: a
//! grant the manifest did not ask for (one kept from an earlier version,
//! a larger storage quota) gives nothing. Everything else is denied.
//!
//! The host asks it twice:
//!
//! - when it links a component, [`CapabilityGate::check_imports`]: each
//!   imported [`HostInterface`] must be justified by a capability held,
//!   and a component importing any other is refused;
//! - on each call, [`CapabilityGate::check`] with the capability the call
//!   needs (reading the scenes and switching them share the `scenes`
//!   interface, but not a capability).

use openrecord_application::ports::plugin_host::PluginHostError;
use openrecord_domain::plugin::{Capability, ManifestError, PluginKind, PluginManifest};
use thiserror::Error;

/// An interface of the component world `openrecord:plugin` (ADR-0064).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum HostInterface {
    /// Log lines, shown in developer mode only. Every component has it.
    Log,
    /// The scene list, the active scene and switching it.
    Scenes,
    /// Recording and stream state, starting and stopping them.
    Outputs,
    /// The unified chat.
    Chat,
    /// System notifications.
    Notify,
    /// The plugin's own data folder.
    Storage,
}

impl HostInterface {
    /// Every interface, in the order of this enum.
    pub const ALL: [Self; 6] = [
        Self::Log,
        Self::Scenes,
        Self::Outputs,
        Self::Chat,
        Self::Notify,
        Self::Storage,
    ];

    /// The interface's name in the WIT world.
    #[must_use]
    pub const fn wit_name(self) -> &'static str {
        match self {
            Self::Log => "log",
            Self::Scenes => "scenes",
            Self::Outputs => "outputs",
            Self::Chat => "chat",
            Self::Notify => "notify",
            Self::Storage => "storage",
        }
    }

    /// The interface whose functions `capability` lets a component call,
    /// if any: the media capabilities have none, a media plugin speaks
    /// the media protocol instead, and a component that provides sound is
    /// asked for it through a function it exports (ADR-0342).
    #[must_use]
    pub const fn of(capability: Capability) -> Option<Self> {
        match capability {
            Capability::ReadScenes | Capability::SwitchScenes => Some(Self::Scenes),
            Capability::ReadOutputState | Capability::ControlOutputs => Some(Self::Outputs),
            Capability::ReadChat | Capability::SendChat => Some(Self::Chat),
            Capability::Notify => Some(Self::Notify),
            Capability::Storage { .. } => Some(Self::Storage),
            Capability::VideoSource
            | Capability::AudioSource
            | Capability::AudioEffect
            | Capability::VideoFilter
            | Capability::StreamOutput
            | Capability::ReadViewers
            | Capability::GpuFilter
            | Capability::AudioAnalysis
            | Capability::MediaSession
            | Capability::Hotkeys
            | Capability::InputEvents => None,
        }
    }
}

/// Why the gate refuses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Error)]
pub enum GateError {
    /// The manifest breaks a rule of [`PluginManifest::validate`].
    #[error("the manifest is not valid: {0}")]
    InvalidManifest(ManifestError),
    /// The grants do not cover every capability the manifest asks for.
    #[error("the plugin needs permissions that were not granted")]
    NotGranted,
    /// A call needs a capability the plugin does not hold.
    #[error("the plugin does not hold the permission this needs")]
    Denied,
    /// A component imports an interface no capability it holds justifies,
    /// or a media plugin asks to be linked as a component.
    #[error("the plugin uses a host interface it did not ask permission for")]
    ImportNotJustified(HostInterface),
}

impl GateError {
    /// What the plugin host port reports.
    #[must_use]
    pub const fn host_error(self) -> PluginHostError {
        match self {
            Self::InvalidManifest(_) | Self::ImportNotJustified(_) => PluginHostError::Invalid,
            Self::NotGranted | Self::Denied => PluginHostError::NotGranted,
        }
    }
}

/// What one plugin may do. Made only from a valid manifest whose
/// capabilities the user granted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapabilityGate {
    kind: PluginKind,
    held: Vec<Capability>,
}

impl CapabilityGate {
    /// The gate of `manifest`, when `granted` covers every capability it
    /// asks for. A larger storage quota granted covers a smaller one
    /// asked for; the plugin still gets the one it asked for.
    pub fn new(manifest: &PluginManifest, granted: &[Capability]) -> Result<Self, GateError> {
        manifest.validate().map_err(GateError::InvalidManifest)?;
        if !manifest.consent_covers(granted) {
            return Err(GateError::NotGranted);
        }
        Ok(Self {
            kind: manifest.kind,
            held: manifest.capabilities.clone(),
        })
    }

    /// The capabilities the plugin holds: those its manifest asked for.
    #[must_use]
    pub fn held(&self) -> &[Capability] {
        &self.held
    }

    /// Whether the plugin may do what `needed` names. For storage,
    /// `Storage { quota_bytes: n }` asks whether the plugin may keep `n`
    /// bytes, which its quota must reach.
    #[must_use]
    pub fn permits(&self, needed: Capability) -> bool {
        self.held.iter().any(|held| match (held, needed) {
            (
                Capability::Storage { quota_bytes: quota },
                Capability::Storage {
                    quota_bytes: wanted,
                },
            ) => wanted <= *quota,
            _ => *held == needed,
        })
    }

    /// [`Self::permits`] as a result, for a host call.
    pub fn check(&self, needed: Capability) -> Result<(), GateError> {
        if self.permits(needed) {
            Ok(())
        } else {
            Err(GateError::Denied)
        }
    }

    /// The plugin's storage quota in bytes, if it holds storage.
    #[must_use]
    pub fn storage_quota(&self) -> Option<u64> {
        self.held.iter().find_map(|held| match held {
            Capability::Storage { quota_bytes } => Some(*quota_bytes),
            _ => None,
        })
    }

    /// Whether a component may import `interface`: [`HostInterface::Log`]
    /// always, any other when a capability held calls into it. A media
    /// plugin is not linked as a component and may import none.
    #[must_use]
    pub fn may_import(&self, interface: HostInterface) -> bool {
        self.kind == PluginKind::Component
            && (interface == HostInterface::Log
                || self
                    .held
                    .iter()
                    .any(|&held| HostInterface::of(held) == Some(interface)))
    }

    /// Refuse a component whose imports are not all justified, naming the
    /// first that is not.
    pub fn check_imports(&self, imports: &[HostInterface]) -> Result<(), GateError> {
        match imports.iter().find(|&&import| !self.may_import(import)) {
            Some(&import) => Err(GateError::ImportNotJustified(import)),
            None => Ok(()),
        }
    }

    /// The interfaces to link for a component, in the order of
    /// [`HostInterface::ALL`]; none for a media plugin.
    #[must_use]
    pub fn interfaces(&self) -> Vec<HostInterface> {
        HostInterface::ALL
            .into_iter()
            .filter(|&interface| self.may_import(interface))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use openrecord_domain::plugin::{PluginId, PluginLimits, PluginVersion, VersionRange};

    use super::*;

    const ALL: [Capability; 12] = [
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
    ];

    fn manifest(kind: PluginKind, capabilities: Vec<Capability>) -> PluginManifest {
        PluginManifest {
            id: PluginId::parse("org.example.chat-filter").unwrap(),
            name: "Chat filter".into(),
            version: PluginVersion::new(1, 0, 0),
            publisher: "Example".into(),
            license: "MIT".into(),
            kind,
            host_api: VersionRange::compatible_with(PluginVersion::new(0, 1, 0)),
            capabilities,
            limits: PluginLimits::DEFAULT,
        }
    }

    fn chat_filter() -> PluginManifest {
        manifest(
            PluginKind::Component,
            vec![
                Capability::ReadChat,
                Capability::Storage { quota_bytes: 1024 },
            ],
        )
    }

    #[test]
    fn grants_must_cover_every_capability_asked_for() {
        let plugin = chat_filter();
        for granted in [
            &[][..],
            &[Capability::ReadChat],
            &[Capability::Storage { quota_bytes: 1024 }],
            &[
                Capability::ReadChat,
                Capability::Storage { quota_bytes: 1023 },
            ],
            &[Capability::SendChat, Capability::Notify],
        ] {
            assert_eq!(
                CapabilityGate::new(&plugin, granted),
                Err(GateError::NotGranted),
                "{granted:?}"
            );
        }
        let gate = CapabilityGate::new(
            &plugin,
            &[
                Capability::Storage { quota_bytes: 1024 },
                Capability::ReadChat,
            ],
        )
        .unwrap();
        assert_eq!(gate.held(), plugin.capabilities.as_slice());
        // Nothing asked for, nothing to grant.
        let quiet = manifest(PluginKind::Component, vec![]);
        let gate = CapabilityGate::new(&quiet, &[]).unwrap();
        assert_eq!(gate.held(), []);
    }

    #[test]
    fn an_invalid_manifest_gets_no_gate() {
        let mut plugin = chat_filter();
        plugin.capabilities.push(Capability::VideoFilter);
        assert_eq!(
            CapabilityGate::new(&plugin, &ALL),
            Err(GateError::InvalidManifest(
                ManifestError::CapabilityNotForKind
            ))
        );
        let mut plugin = chat_filter();
        plugin.name = String::new();
        assert_eq!(
            CapabilityGate::new(&plugin, &ALL),
            Err(GateError::InvalidManifest(ManifestError::BadName))
        );
    }

    #[test]
    fn a_gate_holds_what_was_asked_for_and_nothing_granted_beyond_it() {
        let gate = CapabilityGate::new(
            &chat_filter(),
            &[
                Capability::ReadChat,
                Capability::SendChat,
                Capability::ControlOutputs,
                Capability::Storage {
                    quota_bytes: 1 << 30,
                },
            ],
        )
        .unwrap();
        let permitted: Vec<Capability> = ALL
            .into_iter()
            .filter(|&capability| gate.permits(capability))
            .collect();
        assert_eq!(
            permitted,
            vec![Capability::ReadChat, Capability::Storage { quota_bytes: 1 }]
        );
        assert_eq!(gate.check(Capability::ReadChat), Ok(()));
        assert_eq!(gate.check(Capability::SendChat), Err(GateError::Denied));
        assert_eq!(
            gate.check(Capability::ControlOutputs),
            Err(GateError::Denied)
        );
        // The quota asked for, not the larger one granted.
        assert_eq!(gate.storage_quota(), Some(1024));
        assert!(gate.permits(Capability::Storage { quota_bytes: 0 }));
        assert!(gate.permits(Capability::Storage { quota_bytes: 1024 }));
        assert!(!gate.permits(Capability::Storage { quota_bytes: 1025 }));
        assert_eq!(
            gate.check(Capability::Storage { quota_bytes: 2048 }),
            Err(GateError::Denied)
        );
    }

    #[test]
    fn without_storage_nothing_may_be_kept() {
        let gate = CapabilityGate::new(
            &manifest(PluginKind::Component, vec![Capability::Notify]),
            &[Capability::Notify],
        )
        .unwrap();
        assert_eq!(gate.storage_quota(), None);
        assert!(!gate.permits(Capability::Storage { quota_bytes: 0 }));
    }

    #[test]
    fn a_component_imports_log_and_what_its_capabilities_call() {
        let plugin = manifest(
            PluginKind::Component,
            vec![
                Capability::ReadScenes,
                Capability::Notify,
                Capability::Storage { quota_bytes: 1 },
            ],
        );
        let gate = CapabilityGate::new(&plugin, &plugin.capabilities).unwrap();
        assert_eq!(
            gate.interfaces(),
            vec![
                HostInterface::Log,
                HostInterface::Scenes,
                HostInterface::Notify,
                HostInterface::Storage
            ]
        );
        assert_eq!(
            gate.check_imports(&[HostInterface::Log, HostInterface::Scenes]),
            Ok(())
        );
        assert_eq!(gate.check_imports(&[]), Ok(()));
        assert_eq!(
            gate.check_imports(&[
                HostInterface::Scenes,
                HostInterface::Chat,
                HostInterface::Outputs
            ]),
            Err(GateError::ImportNotJustified(HostInterface::Chat))
        );
        // The scenes interface is linked for reading; switching is still
        // refused call by call.
        assert_eq!(gate.check(Capability::SwitchScenes), Err(GateError::Denied));

        let bare = manifest(PluginKind::Component, vec![]);
        let gate = CapabilityGate::new(&bare, &[]).unwrap();
        assert_eq!(gate.interfaces(), vec![HostInterface::Log]);
    }

    #[test]
    fn a_media_plugin_is_never_linked_as_a_component() {
        let plugin = manifest(
            PluginKind::MediaProcess,
            vec![Capability::AudioEffect, Capability::ReadOutputState],
        );
        let gate = CapabilityGate::new(&plugin, &plugin.capabilities).unwrap();
        assert_eq!(gate.interfaces(), []);
        assert_eq!(
            gate.check_imports(&[HostInterface::Log]),
            Err(GateError::ImportNotJustified(HostInterface::Log))
        );
        assert_eq!(gate.check(Capability::AudioEffect), Ok(()));
        assert_eq!(gate.check(Capability::VideoFilter), Err(GateError::Denied));
    }

    #[test]
    fn every_capability_but_the_media_ones_has_an_interface() {
        let with_interface: Vec<Capability> = ALL
            .into_iter()
            .filter(|&capability| HostInterface::of(capability).is_some())
            .collect();
        assert_eq!(with_interface.len(), 8);
        for capability in ALL {
            // An audio source is asked for its sound: it calls nothing.
            assert_eq!(
                HostInterface::of(capability).is_some(),
                capability.allowed_for(PluginKind::Component)
                    && capability != Capability::AudioSource,
                "{capability:?}"
            );
        }
        let names: Vec<&str> = HostInterface::ALL
            .into_iter()
            .map(HostInterface::wit_name)
            .collect();
        assert_eq!(
            names,
            ["log", "scenes", "outputs", "chat", "notify", "storage"]
        );
    }

    #[test]
    fn errors_map_to_the_port() {
        assert_eq!(
            GateError::InvalidManifest(ManifestError::BadName).host_error(),
            PluginHostError::Invalid
        );
        assert_eq!(
            GateError::ImportNotJustified(HostInterface::Chat).host_error(),
            PluginHostError::Invalid
        );
        assert_eq!(
            GateError::NotGranted.host_error(),
            PluginHostError::NotGranted
        );
        assert_eq!(GateError::Denied.host_error(), PluginHostError::NotGranted);
    }
}

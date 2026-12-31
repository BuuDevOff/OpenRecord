//! Names the manifest file gives to kinds, capabilities and targets.
//!
//! Each `match` is exhaustive, so a variant added to the domain does not
//! build until it has a name here.

use openrecord_domain::plugin::{Capability, PluginKind};

use super::{Arch, Os, Target};

/// The name of a kind in `"kind"`.
pub(super) const fn kind_name(kind: PluginKind) -> &'static str {
    match kind {
        PluginKind::Component => "component",
        PluginKind::MediaProcess => "media-process",
        PluginKind::Script => "script",
        PluginKind::Effect => "effect",
    }
}

/// Every kind, for reading.
pub(super) const KINDS: [PluginKind; 4] = [
    PluginKind::Component,
    PluginKind::MediaProcess,
    PluginKind::Script,
    PluginKind::Effect,
];

/// The manifest format that first had plugins of `kind`.
pub(super) const fn kind_format(kind: PluginKind) -> u64 {
    match kind {
        PluginKind::Component | PluginKind::MediaProcess => 1,
        PluginKind::Script => 5,
        PluginKind::Effect => 6,
    }
}

/// The name of a capability written as a string. Storage is written as an
/// object, `{"storage": {"quota_bytes": n}}`, and has none.
pub(super) const fn capability_name(capability: Capability) -> Option<&'static str> {
    Some(match capability {
        Capability::ReadScenes => "read-scenes",
        Capability::SwitchScenes => "switch-scenes",
        Capability::ReadOutputState => "read-output-state",
        Capability::ControlOutputs => "control-outputs",
        Capability::ReadChat => "read-chat",
        Capability::SendChat => "send-chat",
        Capability::Notify => "notify",
        Capability::Storage { .. } => return None,
        Capability::VideoSource => "video-source",
        Capability::AudioSource => "audio-source",
        Capability::AudioEffect => "audio-effect",
        Capability::VideoFilter => "video-filter",
        Capability::StreamOutput => "stream-output",
        Capability::ReadViewers => "read-viewers",
        Capability::GpuFilter => "gpu-filter",
        Capability::AudioAnalysis => "audio-analysis",
        Capability::MediaSession => "media-session",
        Capability::Hotkeys => "hotkeys",
        Capability::InputEvents => "input-events",
    })
}

/// The manifest format that first let a plugin of `kind` ask for
/// `capability`. A manifest asks only for those of its own format, so an
/// older build is told that the format is newer rather than meeting what
/// it refuses.
pub(super) const fn capability_format(kind: PluginKind, capability: Capability) -> u64 {
    match (kind, capability) {
        (_, Capability::StreamOutput) => 2,
        (PluginKind::Component, Capability::AudioSource) => 3,
        (_, Capability::ReadViewers) => 4,
        (
            _,
            Capability::GpuFilter
            | Capability::AudioAnalysis
            | Capability::MediaSession
            | Capability::Hotkeys
            | Capability::InputEvents,
        ) => 6,
        _ => 1,
    }
}

/// The name of a capability's kind: its string, or `storage` for the
/// storage object. Used where a quota does not matter, such as the
/// capabilities listed in a plugin process's handshake.
pub(crate) const fn capability_key(capability: Capability) -> &'static str {
    match capability_name(capability) {
        Some(name) => name,
        None => STORAGE,
    }
}

/// Every capability written as a string, for reading.
pub(super) const NAMED_CAPABILITIES: [Capability; 18] = [
    Capability::ReadScenes,
    Capability::SwitchScenes,
    Capability::ReadOutputState,
    Capability::ControlOutputs,
    Capability::ReadChat,
    Capability::SendChat,
    Capability::Notify,
    Capability::VideoSource,
    Capability::AudioSource,
    Capability::AudioEffect,
    Capability::VideoFilter,
    Capability::StreamOutput,
    Capability::ReadViewers,
    Capability::GpuFilter,
    Capability::AudioAnalysis,
    Capability::MediaSession,
    Capability::Hotkeys,
    Capability::InputEvents,
];

/// The key of the storage capability's object.
pub(crate) const STORAGE: &str = "storage";

/// The key of the one entry of a component or a script.
pub(super) const ANY_TARGET: &str = "any";

/// The name of an operating system in a target key.
pub(super) const fn os_name(os: Os) -> &'static str {
    match os {
        Os::Windows => "windows",
        Os::Linux => "linux",
        Os::MacOs => "macos",
    }
}

/// The name of a processor in a target key.
pub(super) const fn arch_name(arch: Arch) -> &'static str {
    match arch {
        Arch::X86_64 => "x86_64",
        Arch::Aarch64 => "aarch64",
    }
}

/// Every operating system and processor, for reading.
pub(super) const OSES: [Os; 3] = [Os::Windows, Os::Linux, Os::MacOs];
pub(super) const ARCHES: [Arch; 2] = [Arch::X86_64, Arch::Aarch64];

/// The target written `<os>-<arch>`, such as `windows-x86_64`.
pub(super) fn target_from(key: &str) -> Option<Target> {
    let (os, arch) = key.split_once('-')?;
    let os = OSES
        .into_iter()
        .find(|&candidate| os_name(candidate) == os)?;
    let arch = ARCHES
        .into_iter()
        .find(|&candidate| arch_name(candidate) == arch)?;
    Some(Target { os, arch })
}

/// A capability as one string, for the host's own files: its name, or
/// `storage:<quota_bytes>` for storage.
pub(crate) fn capability_text(capability: Capability) -> String {
    match capability {
        Capability::Storage { quota_bytes } => format!("{STORAGE}:{quota_bytes}"),
        other => capability_key(other).to_owned(),
    }
}

/// The capability [`capability_text`] wrote.
pub(crate) fn capability_from_text(text: &str) -> Option<Capability> {
    if let Some(quota) = text.strip_prefix("storage:") {
        // Digits only: no sign, no space, no leading zero but `0` itself.
        if quota.is_empty()
            || !quota.bytes().all(|byte| byte.is_ascii_digit())
            || (quota.len() > 1 && quota.starts_with('0'))
        {
            return None;
        }
        return quota
            .parse()
            .ok()
            .map(|quota_bytes| Capability::Storage { quota_bytes });
    }
    NAMED_CAPABILITIES
        .into_iter()
        .find(|&capability| capability_name(capability) == Some(text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capabilities_round_trip_as_text() {
        let every = NAMED_CAPABILITIES
            .into_iter()
            .chain([Capability::Storage { quota_bytes: 0 }])
            .chain([Capability::Storage {
                quota_bytes: 65_536,
            }]);
        for capability in every {
            assert_eq!(
                capability_from_text(&capability_text(capability)),
                Some(capability)
            );
        }
        assert_eq!(capability_text(Capability::Notify), "notify");
        assert_eq!(
            capability_text(Capability::Storage { quota_bytes: 10 }),
            "storage:10"
        );
        for bad in [
            "",
            "storage",
            "storage:",
            "storage:-1",
            "storage:01",
            "storage: 1",
            "Notify",
        ] {
            assert_eq!(capability_from_text(bad), None, "{bad}");
        }
    }
}

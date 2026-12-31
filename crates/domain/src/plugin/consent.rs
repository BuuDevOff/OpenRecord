//! What the permission prompt shows before a plugin is installed, updated
//! or enabled again (ADR-0064, ADR-0215).
//!
//! The prompt is built from the manifest and the capabilities that need
//! the user's consent: one line per capability, the elevated ones first,
//! each with the stable identifier of its text in the string catalog
//! (ADR-0118). The texts themselves belong to the interface's tables;
//! the English ones are listed in `docs/architecture/plugins.md`.

use super::capability::{Capability, CapabilityRisk, PluginKind};
use super::manifest::PluginManifest;

/// One capability as the prompt shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ConsentLine {
    /// The capability asked for.
    pub capability: Capability,
    /// How much it lets the plugin do.
    pub risk: CapabilityRisk,
    /// The identifier of its text in the string catalog.
    pub text_id: &'static str,
}

/// The permission prompt of one plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsentPrompt {
    /// The capabilities to consent to, elevated first, then in the
    /// manifest's order.
    pub lines: Vec<ConsentLine>,
    /// Whether the user must tick an explicit check box: any elevated
    /// capability, and any media plugin.
    pub needs_check_box: bool,
    /// Whether the prompt must say the plugin runs as a program with the
    /// user's rights (a media plugin: a process is not a sandbox).
    pub runs_as_program: bool,
}

/// Identifier of the warning shown for a media plugin.
pub const RUNS_AS_PROGRAM_TEXT_ID: &str = "plugins.consent.runs_as_program";

/// Identifier of the check box label.
pub const CHECK_BOX_TEXT_ID: &str = "plugins.consent.check_box";

impl ConsentLine {
    /// The line of `capability`.
    #[must_use]
    pub fn of(capability: Capability) -> Self {
        Self {
            capability,
            risk: capability.risk(),
            text_id: text_id(capability),
        }
    }
}

impl ConsentPrompt {
    /// The prompt for `manifest`, asking consent for `needed`: every
    /// capability for a new plugin, those an update adds for an update
    /// ([`PluginManifest::added_since`]).
    #[must_use]
    pub fn new(manifest: &PluginManifest, needed: &[Capability]) -> Self {
        let mut lines: Vec<ConsentLine> = needed.iter().copied().map(ConsentLine::of).collect();
        // Stable: equal risks keep the manifest's order.
        lines.sort_by_key(|line| std::cmp::Reverse(line.risk));
        let runs_as_program = manifest.kind == PluginKind::MediaProcess;
        let needs_check_box = runs_as_program
            || lines
                .iter()
                .any(|line| line.risk == CapabilityRisk::Elevated);
        Self {
            lines,
            needs_check_box,
            runs_as_program,
        }
    }
}

/// The identifier of a capability's text. The storage text takes the
/// quota as its argument.
#[must_use]
pub const fn text_id(capability: Capability) -> &'static str {
    match capability {
        Capability::ReadScenes => "plugins.consent.read_scenes",
        Capability::SwitchScenes => "plugins.consent.switch_scenes",
        Capability::ReadOutputState => "plugins.consent.read_output_state",
        Capability::ControlOutputs => "plugins.consent.control_outputs",
        Capability::ReadChat => "plugins.consent.read_chat",
        Capability::SendChat => "plugins.consent.send_chat",
        Capability::Notify => "plugins.consent.notify",
        Capability::Storage { .. } => "plugins.consent.storage",
        Capability::VideoSource => "plugins.consent.video_source",
        Capability::AudioSource => "plugins.consent.audio_source",
        Capability::AudioEffect => "plugins.consent.audio_effect",
        Capability::VideoFilter => "plugins.consent.video_filter",
        Capability::StreamOutput => "plugins.consent.stream_output",
        Capability::ReadViewers => "plugins.consent.read_viewers",
        Capability::GpuFilter => "plugins.consent.gpu_filter",
        Capability::AudioAnalysis => "plugins.consent.audio_analysis",
        Capability::MediaSession => "plugins.consent.media_session",
        Capability::Hotkeys => "plugins.consent.hotkeys",
        Capability::InputEvents => "plugins.consent.input_events",
    }
}

#[cfg(test)]
mod tests {
    use super::super::{PluginId, PluginLimits, PluginVersion, VersionRange};
    use super::*;

    fn manifest(kind: PluginKind, capabilities: &[Capability]) -> PluginManifest {
        PluginManifest {
            id: PluginId::parse("org.example.prompt").unwrap(),
            name: "Prompt".into(),
            version: PluginVersion::new(1, 0, 0),
            publisher: "Example".into(),
            license: "MIT".into(),
            kind,
            host_api: VersionRange::compatible_with(PluginVersion::new(0, 1, 0)),
            capabilities: capabilities.to_vec(),
            limits: PluginLimits::DEFAULT,
        }
    }

    #[test]
    fn elevated_lines_come_first_and_keep_the_manifest_order() {
        let asked = [
            Capability::ReadScenes,
            Capability::SendChat,
            Capability::Notify,
            Capability::SwitchScenes,
        ];
        let prompt = ConsentPrompt::new(&manifest(PluginKind::Component, &asked), &asked);
        let order: Vec<Capability> = prompt.lines.iter().map(|line| line.capability).collect();
        assert_eq!(
            order,
            [
                Capability::SendChat,
                Capability::SwitchScenes,
                Capability::ReadScenes,
                Capability::Notify,
            ]
        );
        assert!(prompt.needs_check_box);
        assert!(!prompt.runs_as_program);
        assert_eq!(prompt.lines[0].text_id, "plugins.consent.send_chat");
        assert_eq!(prompt.lines[0].risk, CapabilityRisk::Elevated);
    }

    #[test]
    fn low_capabilities_of_a_component_need_no_check_box() {
        let asked = [Capability::Notify, Capability::Storage { quota_bytes: 10 }];
        let prompt = ConsentPrompt::new(&manifest(PluginKind::Component, &asked), &asked);
        assert!(!prompt.needs_check_box);
        assert_eq!(prompt.lines[1].text_id, "plugins.consent.storage");
    }

    #[test]
    fn a_media_plugin_always_needs_the_check_box_and_the_warning() {
        let prompt = ConsentPrompt::new(&manifest(PluginKind::MediaProcess, &[]), &[]);
        assert_eq!(prompt.lines, Vec::<ConsentLine>::new());
        assert!(prompt.needs_check_box);
        assert!(prompt.runs_as_program);
    }

    #[test]
    fn a_script_runs_in_a_sandbox_and_asks_as_a_component_does() {
        let prompt = ConsentPrompt::new(&manifest(PluginKind::Script, &[]), &[]);
        assert!(!prompt.runs_as_program && !prompt.needs_check_box);
        let asked = [Capability::VideoFilter];
        let prompt = ConsentPrompt::new(&manifest(PluginKind::Script, &asked), &asked);
        assert!(!prompt.runs_as_program && prompt.needs_check_box);
    }

    #[test]
    fn an_update_shows_only_what_it_adds() {
        let before = manifest(PluginKind::Component, &[Capability::Notify]);
        let after = manifest(
            PluginKind::Component,
            &[Capability::Notify, Capability::ReadChat],
        );
        let prompt = ConsentPrompt::new(&after, &after.added_since(&before));
        assert_eq!(prompt.lines, [ConsentLine::of(Capability::ReadChat)]);
        assert!(prompt.needs_check_box);
    }

    #[test]
    fn every_capability_has_its_own_text() {
        let all = [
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
            Capability::AudioAnalysis,
            Capability::MediaSession,
            Capability::Hotkeys,
        ];
        let mut ids: Vec<&str> = all.iter().map(|&capability| text_id(capability)).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), all.len());
        assert!(ids.iter().all(|id| id.starts_with("plugins.consent.")));
    }
}

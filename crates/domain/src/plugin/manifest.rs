//! The plugin manifest and its rules.

use thiserror::Error;

use super::capability::{Capability, PluginKind};
use super::id::PluginId;
use super::limits::{
    DEFAULT_CALL_BUDGET_MS, DEFAULT_MEMORY_BYTES, MAX_CALL_BUDGET_MS, MAX_LICENSE_BYTES,
    MAX_MEMORY_BYTES, MAX_NAME_CHARS, MAX_PUBLISHER_CHARS, MAX_STORAGE_QUOTA_BYTES,
    MIN_MEMORY_BYTES,
};
use super::version::{PluginVersion, VersionRange};

/// Resources a plugin may use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PluginLimits {
    /// Linear memory, components: default 64 MiB, at most 512 MiB.
    pub memory_bytes: u64,
    /// Time one call into a component may take: default 50 ms.
    pub call_budget_ms: u32,
}

impl PluginLimits {
    /// 64 MiB and 50 ms.
    pub const DEFAULT: Self = Self {
        memory_bytes: DEFAULT_MEMORY_BYTES,
        call_budget_ms: DEFAULT_CALL_BUDGET_MS,
    };
}

impl Default for PluginLimits {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// What a plugin declares about itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginManifest {
    /// Reverse-DNS identifier.
    pub id: PluginId,
    /// Name shown to the user.
    pub name: String,
    /// The plugin's own version.
    pub version: PluginVersion,
    /// Who publishes it, as shown to the user.
    pub publisher: String,
    /// SPDX licence expression, shown at install; not interpreted.
    pub license: String,
    /// How it runs.
    pub kind: PluginKind,
    /// Host API versions the plugin was built for.
    pub host_api: VersionRange,
    /// What it asks to do.
    pub capabilities: Vec<Capability>,
    /// Resources it may use.
    pub limits: PluginLimits,
}

/// The first rule a manifest breaks. No variant carries the manifest's
/// own text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Error)]
pub enum ManifestError {
    /// The name is empty, longer than 64 characters, starts or ends with
    /// white space, or holds a control or format character.
    #[error("the plugin name is empty, too long, padded or holds a control or format character")]
    BadName,
    /// The publisher breaks the same rules as the name.
    #[error(
        "the publisher name is empty, too long, padded or holds a control or format character"
    )]
    BadPublisher,
    /// The licence expression is empty, longer than 128 bytes, starts or
    /// ends with a space, or holds anything but printable ASCII.
    #[error("the licence expression is empty, too long, padded or not printable ASCII")]
    BadLicense,
    /// A capability is not allowed for the plugin's kind.
    #[error("a capability is not allowed for this kind of plugin")]
    CapabilityNotForKind,
    /// A capability is asked for twice, storage quotas aside.
    #[error("a capability is asked for twice")]
    DuplicateCapability,
    /// An effect does not ask for the graphics card, the one thing it does.
    #[error("an effect does not ask for the graphics card")]
    EffectWithoutGpuFilter,
    /// A storage capability asks for zero bytes or more than 1 GiB.
    #[error("a storage quota is out of range")]
    StorageQuotaOutOfRange,
    /// The memory limit is below 64 KiB or above 512 MiB.
    #[error("the memory limit is out of range")]
    MemoryOutOfRange,
    /// The call budget is zero or above 1,000 ms.
    #[error("the call budget is out of range")]
    CallBudgetOutOfRange,
}

impl PluginManifest {
    /// Every check that needs no file: names and lengths, capabilities
    /// allowed for the kind, no capability twice, the one an effect cannot
    /// do without, limits in range. The
    /// host API range is not checked against the host here.
    pub fn validate(&self) -> Result<(), ManifestError> {
        if !is_display_text(&self.name, MAX_NAME_CHARS) {
            return Err(ManifestError::BadName);
        }
        if !is_display_text(&self.publisher, MAX_PUBLISHER_CHARS) {
            return Err(ManifestError::BadPublisher);
        }
        if !is_license(&self.license) {
            return Err(ManifestError::BadLicense);
        }
        for (index, capability) in self.capabilities.iter().enumerate() {
            if !capability.allowed_for(self.kind) {
                return Err(ManifestError::CapabilityNotForKind);
            }
            if let Capability::Storage { quota_bytes } = capability {
                if !(1..=MAX_STORAGE_QUOTA_BYTES).contains(quota_bytes) {
                    return Err(ManifestError::StorageQuotaOutOfRange);
                }
            }
            if self.capabilities[..index]
                .iter()
                .any(|earlier| earlier.same_as(capability))
            {
                return Err(ManifestError::DuplicateCapability);
            }
        }
        // What an effect does is what it has to ask for: with no capability
        // listed, the user would be shown nothing to grant.
        if self.kind == PluginKind::Effect && !self.capabilities.contains(&Capability::GpuFilter) {
            return Err(ManifestError::EffectWithoutGpuFilter);
        }
        if !(MIN_MEMORY_BYTES..=MAX_MEMORY_BYTES).contains(&self.limits.memory_bytes) {
            return Err(ManifestError::MemoryOutOfRange);
        }
        if !(1..=MAX_CALL_BUDGET_MS).contains(&self.limits.call_budget_ms) {
            return Err(ManifestError::CallBudgetOutOfRange);
        }
        Ok(())
    }

    /// Whether `granted` covers every requested capability. A granted
    /// storage quota covers a requested one that is not larger.
    #[must_use]
    pub fn consent_covers(&self, granted: &[Capability]) -> bool {
        self.capabilities
            .iter()
            .all(|requested| granted.iter().any(|given| given.covers(requested)))
    }

    /// Capabilities requested here and not in `previous`, for updates. A
    /// storage quota larger than the previous one counts as added.
    #[must_use]
    pub fn added_since(&self, previous: &PluginManifest) -> Vec<Capability> {
        self.capabilities
            .iter()
            .filter(|requested| {
                !previous
                    .capabilities
                    .iter()
                    .any(|earlier| earlier.covers(requested))
            })
            .copied()
            .collect()
    }
}

/// Unicode's format characters (general category Cf), first and last of
/// each run. They show nothing, or change how the text around them is
/// shown: the bidirectional controls (U+061C, U+200E, U+200F, U+202A to
/// U+202E, U+2066 to U+2069) can make a name read in reverse, and the
/// zero-width characters (U+200B to U+200D, U+2060, U+FEFF) can make two
/// different names look the same. The joiners U+200C and U+200D go with
/// them, although some scripts and emoji sequences use them.
const FORMAT_CHARACTERS: [(char, char); 21] = [
    ('\u{ad}', '\u{ad}'),
    ('\u{600}', '\u{605}'),
    ('\u{61c}', '\u{61c}'),
    ('\u{6dd}', '\u{6dd}'),
    ('\u{70f}', '\u{70f}'),
    ('\u{890}', '\u{891}'),
    ('\u{8e2}', '\u{8e2}'),
    ('\u{180e}', '\u{180e}'),
    ('\u{200b}', '\u{200f}'),
    ('\u{202a}', '\u{202e}'),
    ('\u{2060}', '\u{2064}'),
    ('\u{2066}', '\u{206f}'),
    ('\u{feff}', '\u{feff}'),
    ('\u{fff9}', '\u{fffb}'),
    ('\u{110bd}', '\u{110bd}'),
    ('\u{110cd}', '\u{110cd}'),
    ('\u{13430}', '\u{1343f}'),
    ('\u{1bca0}', '\u{1bca3}'),
    ('\u{1d173}', '\u{1d17a}'),
    ('\u{e0001}', '\u{e0001}'),
    ('\u{e0020}', '\u{e007f}'),
];

/// Whether `c` is one of [`FORMAT_CHARACTERS`].
fn is_format(c: char) -> bool {
    FORMAT_CHARACTERS
        .iter()
        .any(|&(first, last)| (first..=last).contains(&c))
}

/// Not empty, at most `max_chars` characters, no white space at either
/// end, no control or format character.
fn is_display_text(text: &str, max_chars: usize) -> bool {
    !text.is_empty()
        && text.chars().count() <= max_chars
        && text.trim() == text
        && !text.chars().any(|c| c.is_control() || is_format(c))
}

/// Not empty, at most 128 bytes, printable ASCII, no space at either end.
fn is_license(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= MAX_LICENSE_BYTES
        && text.trim() == text
        && text.bytes().all(|byte| (0x20..=0x7e).contains(&byte))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(kind: PluginKind, capabilities: Vec<Capability>) -> PluginManifest {
        PluginManifest {
            id: PluginId::parse("org.example.chat-filter").unwrap(),
            name: "Chat filter".into(),
            version: PluginVersion::new(1, 2, 0),
            publisher: "Example".into(),
            license: "MIT OR Apache-2.0".into(),
            kind,
            host_api: VersionRange::compatible_with(PluginVersion::new(0, 1, 0)),
            capabilities,
            limits: PluginLimits::DEFAULT,
        }
    }

    fn component() -> PluginManifest {
        manifest(
            PluginKind::Component,
            vec![
                Capability::ReadChat,
                Capability::Storage {
                    quota_bytes: 1_048_576,
                },
            ],
        )
    }

    #[test]
    fn a_well_formed_manifest_is_valid() {
        assert_eq!(component().validate(), Ok(()));
        let media = manifest(
            PluginKind::MediaProcess,
            vec![Capability::AudioEffect, Capability::ReadOutputState],
        );
        assert_eq!(media.validate(), Ok(()));
        assert_eq!(manifest(PluginKind::Component, vec![]).validate(), Ok(()));
    }

    #[test]
    fn an_effect_asks_for_the_graphics_card() {
        let effect = |capabilities| manifest(PluginKind::Effect, capabilities);
        assert_eq!(effect(vec![Capability::GpuFilter]).validate(), Ok(()));
        // With none asked, nothing would be shown to the user to grant.
        assert_eq!(
            effect(vec![]).validate(),
            Err(ManifestError::EffectWithoutGpuFilter)
        );
    }

    #[test]
    fn names_publishers_and_licences_are_bounded_display_text() {
        let longest = "n".repeat(MAX_NAME_CHARS);
        let mut ok = component();
        ok.name = longest.clone();
        ok.publisher = "\u{c9}diteur".into();
        assert_eq!(ok.validate(), Ok(()));
        for text in [
            String::new(),
            format!("{longest}n"),
            " Chat".into(),
            "Chat ".into(),
            "Chat\nfilter".into(),
            "Chat\u{7}".into(),
            // Reads "Chatretlif" backwards from the override on.
            "Chat\u{202e}filter".into(),
            "Chat\u{2066}filter\u{2069}".into(),
            // Look the same as "Chat filter" and "Example".
            "Chat\u{200b} filter".into(),
            "Exa\u{200d}mple".into(),
            "\u{feff}Chat".into(),
        ] {
            let mut bad = component();
            bad.name.clone_from(&text);
            assert_eq!(bad.validate(), Err(ManifestError::BadName), "{text:?}");
            let mut bad = component();
            bad.publisher = text;
            assert_eq!(bad.validate(), Err(ManifestError::BadPublisher));
        }
        for license in [
            String::new(),
            "M".repeat(MAX_LICENSE_BYTES + 1),
            " MIT".into(),
            "MIT\u{a0}".into(),
            "Licence\u{e9}".into(),
        ] {
            let mut bad = component();
            bad.license = license;
            assert_eq!(bad.validate(), Err(ManifestError::BadLicense));
        }
    }

    #[test]
    fn every_listed_format_character_is_refused_and_visible_text_is_not() {
        for (first, last) in FORMAT_CHARACTERS {
            assert!(first <= last);
            for format in [first, last] {
                let mut bad = component();
                bad.name = format!("Chat{format}filter");
                assert_eq!(bad.validate(), Err(ManifestError::BadName), "{format:?}");
                let mut bad = component();
                bad.publisher = format!("Ex{format}ample");
                assert_eq!(bad.validate(), Err(ManifestError::BadPublisher));
            }
        }
        // Letters of any script, a combining accent, an emoji and a
        // no-break space inside the text are shown as they are.
        for text in [
            "\u{5f55}\u{5c4f}\u{5de5}\u{5177}",
            "Cafe\u{301}",
            "Chat \u{1f4ac}",
            "Chat\u{a0}filter",
        ] {
            let mut ok = component();
            ok.name = text.into();
            ok.publisher = text.into();
            assert_eq!(ok.validate(), Ok(()), "{text:?}");
        }
    }

    #[test]
    fn capabilities_must_suit_the_kind_and_appear_once() {
        let media_in_component = manifest(PluginKind::Component, vec![Capability::VideoFilter]);
        assert_eq!(
            media_in_component.validate(),
            Err(ManifestError::CapabilityNotForKind)
        );
        let twice = manifest(
            PluginKind::Component,
            vec![
                Capability::Notify,
                Capability::ReadScenes,
                Capability::Notify,
            ],
        );
        assert_eq!(twice.validate(), Err(ManifestError::DuplicateCapability));
        let two_quotas = manifest(
            PluginKind::Component,
            vec![
                Capability::Storage { quota_bytes: 1 },
                Capability::Storage { quota_bytes: 2 },
            ],
        );
        assert_eq!(
            two_quotas.validate(),
            Err(ManifestError::DuplicateCapability)
        );
    }

    #[test]
    fn a_storage_quota_must_be_in_range() {
        for (quota_bytes, expected) in [
            (1, Ok(())),
            (MAX_STORAGE_QUOTA_BYTES, Ok(())),
            (0, Err(ManifestError::StorageQuotaOutOfRange)),
            (
                MAX_STORAGE_QUOTA_BYTES + 1,
                Err(ManifestError::StorageQuotaOutOfRange),
            ),
            (u64::MAX, Err(ManifestError::StorageQuotaOutOfRange)),
        ] {
            let checked = manifest(
                PluginKind::Component,
                vec![Capability::ReadChat, Capability::Storage { quota_bytes }],
            );
            assert_eq!(checked.validate(), expected, "{quota_bytes}");
        }
        assert_eq!(MAX_STORAGE_QUOTA_BYTES, 1 << 30);
    }

    #[test]
    fn limits_must_be_in_range() {
        for (memory_bytes, call_budget_ms, expected) in [
            (MIN_MEMORY_BYTES, 1, Ok(())),
            (MAX_MEMORY_BYTES, MAX_CALL_BUDGET_MS, Ok(())),
            (
                MIN_MEMORY_BYTES - 1,
                50,
                Err(ManifestError::MemoryOutOfRange),
            ),
            (
                MAX_MEMORY_BYTES + 1,
                50,
                Err(ManifestError::MemoryOutOfRange),
            ),
            (
                DEFAULT_MEMORY_BYTES,
                0,
                Err(ManifestError::CallBudgetOutOfRange),
            ),
            (
                DEFAULT_MEMORY_BYTES,
                MAX_CALL_BUDGET_MS + 1,
                Err(ManifestError::CallBudgetOutOfRange),
            ),
        ] {
            let mut checked = component();
            checked.limits = PluginLimits {
                memory_bytes,
                call_budget_ms,
            };
            assert_eq!(
                checked.validate(),
                expected,
                "{memory_bytes} {call_budget_ms}"
            );
        }
        assert_eq!(PluginLimits::default(), PluginLimits::DEFAULT);
        assert_eq!(PluginLimits::DEFAULT.memory_bytes, 64 * 1024 * 1024);
        assert_eq!(PluginLimits::DEFAULT.call_budget_ms, 50);
    }

    #[test]
    fn consent_must_cover_every_capability() {
        let plugin = component();
        assert!(!plugin.consent_covers(&[]));
        assert!(!plugin.consent_covers(&[Capability::ReadChat]));
        assert!(!plugin.consent_covers(&[
            Capability::ReadChat,
            Capability::Storage {
                quota_bytes: 1_048_575
            },
        ]));
        assert!(plugin.consent_covers(&[
            Capability::Storage {
                quota_bytes: 1_048_576
            },
            Capability::ReadChat,
        ]));
        assert!(plugin.consent_covers(&[
            Capability::ReadChat,
            Capability::Storage {
                quota_bytes: u64::MAX
            },
            Capability::Notify,
        ]));
        assert!(manifest(PluginKind::Component, vec![]).consent_covers(&[]));
    }

    #[test]
    fn an_update_lists_what_it_adds() {
        let previous = component();
        let mut next = component();
        next.version = PluginVersion::new(1, 3, 0);
        assert_eq!(next.added_since(&previous), vec![]);
        next.capabilities = vec![
            Capability::Storage { quota_bytes: 512 },
            Capability::ReadChat,
            Capability::SendChat,
        ];
        assert_eq!(next.added_since(&previous), vec![Capability::SendChat]);
        next.capabilities = vec![Capability::Storage {
            quota_bytes: 2_097_152,
        }];
        assert_eq!(
            next.added_since(&previous),
            vec![Capability::Storage {
                quota_bytes: 2_097_152
            }]
        );
    }
}

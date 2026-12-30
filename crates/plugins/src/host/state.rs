//! `plugins.json`, the installed plugins' state (ADR-0064, ADR-0233).
//!
//! ```json
//! {
//!   "format": "openrecord.plugins",
//!   "version": 1,
//!   "registry": {"sequence": 12, "sha256": "<64 hex digits>"},
//!   "plugins": [
//!     {
//!       "id": "org.example.notes",
//!       "active": {"version": "1.1.0", "folder": "1.1.0"},
//!       "previous": {"version": "1.0.0", "folder": "1.0.0"},
//!       "granted": ["notify", "storage:65536"],
//!       "enabled": true
//!     }
//!   ]
//! }
//! ```
//!
//! A version nobody vouches for, which the user accepted after a warning,
//! has `"accepted": "<SHA-256 of its manifest>"` beside its folder. A state
//! that holds one is written as version 2, so that a build that knows
//! nothing of it does not take the plugin for a vouched one (ADR-0448).
//!
//! Written to a temporary file then renamed over the old one, so a crash
//! leaves the old state or the new, never half of one. Read strictly; a
//! state this build cannot read stops the host rather than being
//! replaced, so no plugin is forgotten.

use std::collections::HashSet;
use std::io::ErrorKind;
use std::path::Path;

use openrecord_domain::plugin::{Capability, PluginId, PluginVersion};
use serde::{Deserialize, Serialize};

use crate::manifest::path::is_portable;
use crate::manifest::wire::{capability_from_text, capability_text};
use crate::registry::Accepted;
use crate::signature::hex;

/// The state's file name in the data folder.
pub(crate) const STATE_FILE_NAME: &str = "plugins.json";

const STATE_FORMAT: &str = "openrecord.plugins";
const STATE_VERSION: u64 = 2;
const MAX_STATE_BYTES: u64 = 4 * 1024 * 1024;

/// One installed version and the folder that holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Installed {
    pub(crate) version: PluginVersion,
    /// The folder's name under `plugins/<id>/`.
    pub(crate) folder: String,
    /// The SHA-256 of its manifest, when nobody vouches for it and the
    /// user accepted that very one.
    pub(crate) accepted: Option<[u8; 32]>,
}

/// One installed plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Entry {
    pub(crate) id: PluginId,
    pub(crate) active: Installed,
    pub(crate) previous: Option<Installed>,
    pub(crate) granted: Vec<Capability>,
    pub(crate) enabled: bool,
}

/// Every installed plugin, and the last registry index accepted.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct State {
    pub(crate) registry: Option<Accepted>,
    pub(crate) plugins: Vec<Entry>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Wire {
    format: String,
    version: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    registry: Option<WireRegistry>,
    plugins: Vec<WireEntry>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WireRegistry {
    sequence: u64,
    sha256: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WireEntry {
    id: String,
    active: WireInstalled,
    previous: Option<WireInstalled>,
    granted: Vec<String>,
    enabled: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WireInstalled {
    version: String,
    folder: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    accepted: Option<String>,
}

impl State {
    /// Read the state at `path`; a missing file is no plugin. `None` when
    /// the file cannot be read or breaks its format.
    pub(crate) fn load(path: &Path) -> Option<Self> {
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == ErrorKind::NotFound => return Some(Self::default()),
            Err(_) => return None,
        };
        Self::decode(&bytes)
    }

    pub(crate) fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() as u64 > MAX_STATE_BYTES {
            return None;
        }
        let wire: Wire = serde_json::from_slice(bytes).ok()?;
        if wire.format != STATE_FORMAT || !(1..=STATE_VERSION).contains(&wire.version) {
            return None;
        }
        let registry = match wire.registry {
            Some(registry) => Some(Accepted {
                sequence: registry.sequence,
                sha256: crate::manifest::digest(&registry.sha256)?,
            }),
            None => None,
        };
        let mut ids = HashSet::new();
        let mut plugins = Vec::with_capacity(wire.plugins.len());
        for entry in wire.plugins {
            let id = PluginId::parse(&entry.id).ok()?;
            if !ids.insert(id.clone()) {
                return None;
            }
            let active = installed(entry.active)?;
            let previous = match entry.previous {
                Some(previous) => Some(installed(previous)?),
                None => None,
            };
            if previous
                .as_ref()
                .is_some_and(|previous| previous.folder == active.folder)
            {
                return None;
            }
            let granted = entry
                .granted
                .iter()
                .map(|text| capability_from_text(text))
                .collect::<Option<_>>()?;
            plugins.push(Entry {
                id,
                active,
                previous,
                granted,
                enabled: entry.enabled,
            });
        }
        Some(Self { registry, plugins })
    }

    pub(crate) fn encode(&self) -> Vec<u8> {
        let accepted = self.plugins.iter().any(|entry| {
            let previous = entry.previous.as_ref();
            entry.active.accepted.is_some() || previous.is_some_and(|kept| kept.accepted.is_some())
        });
        let wire = Wire {
            format: STATE_FORMAT.to_owned(),
            version: if accepted { STATE_VERSION } else { 1 },
            registry: self.registry.map(|accepted| WireRegistry {
                sequence: accepted.sequence,
                sha256: hex(&accepted.sha256),
            }),
            plugins: self
                .plugins
                .iter()
                .map(|entry| WireEntry {
                    id: entry.id.as_str().to_owned(),
                    active: wire_installed(&entry.active),
                    previous: entry.previous.as_ref().map(wire_installed),
                    granted: entry.granted.iter().map(|&c| capability_text(c)).collect(),
                    enabled: entry.enabled,
                })
                .collect(),
        };
        // Strings, numbers and booleans only: serialising cannot fail.
        serde_json::to_vec_pretty(&wire).unwrap_or_default()
    }

    /// Write the state to `path` through a temporary file renamed over it.
    pub(crate) fn save(&self, path: &Path) -> std::io::Result<()> {
        use std::io::Write;

        let temporary = path.with_extension("json.new");
        let mut file = std::fs::File::create(&temporary)?;
        file.write_all(&self.encode())?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temporary, path)
    }

    pub(crate) fn entry(&self, id: &PluginId) -> Option<&Entry> {
        self.plugins.iter().find(|entry| entry.id == *id)
    }

    pub(crate) fn entry_mut(&mut self, id: &PluginId) -> Option<&mut Entry> {
        self.plugins.iter_mut().find(|entry| entry.id == *id)
    }
}

fn installed(wire: WireInstalled) -> Option<Installed> {
    // One folder name, never a path: the state cannot point outside the
    // plugin's folder.
    if wire.folder.is_empty()
        || wire.folder.contains(['/', '\\', ':'])
        || wire.folder == "."
        || wire.folder == ".."
        || !is_portable(&wire.folder)
    {
        return None;
    }
    Some(Installed {
        version: PluginVersion::parse(&wire.version).ok()?,
        folder: wire.folder,
        accepted: match wire.accepted {
            Some(digest) => Some(crate::manifest::digest(&digest)?),
            None => None,
        },
    })
}

fn wire_installed(installed: &Installed) -> WireInstalled {
    WireInstalled {
        version: installed.version.to_string(),
        folder: installed.folder.clone(),
        accepted: installed.accepted.as_ref().map(|digest| hex(digest)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> State {
        State {
            registry: Some(Accepted {
                sequence: 4,
                sha256: [7; 32],
            }),
            plugins: vec![Entry {
                id: PluginId::parse("org.example.notes").unwrap(),
                active: Installed {
                    version: PluginVersion::new(1, 1, 0),
                    folder: "1.1.0".into(),
                    accepted: None,
                },
                previous: Some(Installed {
                    version: PluginVersion::new(1, 0, 0),
                    folder: "1.0.0".into(),
                    accepted: None,
                }),
                granted: vec![Capability::Notify, Capability::Storage { quota_bytes: 10 }],
                enabled: true,
            }],
        }
    }

    #[test]
    fn the_state_round_trips() {
        assert_eq!(State::decode(&state().encode()), Some(state()));
        assert_eq!(
            State::decode(&State::default().encode()),
            Some(State::default())
        );
    }

    #[test]
    fn an_accepted_version_needs_the_second_format_and_no_other_does() {
        let before = String::from_utf8(state().encode()).unwrap();
        assert!(before.contains("\"version\": 1,") && !before.contains("accepted"));
        let mut state = state();
        state.plugins[0].active.accepted = Some([9; 32]);
        let text = String::from_utf8(state.encode()).unwrap();
        assert!(text.contains("\"version\": 2,"));
        assert_eq!(State::decode(text.as_bytes()), Some(state));
        let broken = text.replacen("0909", "09", 1);
        assert_eq!(State::decode(broken.as_bytes()), None);
    }

    #[test]
    fn a_state_pointing_outside_its_folder_or_broken_is_refused() {
        let text = String::from_utf8(state().encode()).unwrap();
        for (from, to) in [
            ("\"1.1.0\",\n", "\"../x\",\n"),
            ("\"folder\": \"1.0.0\"", "\"folder\": \"..\""),
            ("\"folder\": \"1.0.0\"", "\"folder\": \"1.1.0\""),
            ("\"notify\"", "\"fly\""),
            ("\"enabled\": true", "\"enabled\": true, \"extra\": 1"),
            ("openrecord.plugins", "openrecord.other"),
        ] {
            let changed = text.replacen(from, to, 1);
            assert_ne!(changed, text, "{from}");
            assert_eq!(State::decode(changed.as_bytes()), None, "{to}");
        }
    }
}

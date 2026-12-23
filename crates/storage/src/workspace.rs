//! The Production workspace's layout in a JSON file, normally
//! [`WORKSPACE_FILE`] in [`crate::paths::config_dir`] (ADR-0041).
//!
//! The file holds the current layout, at most eight saved layouts and the
//! display settings (how much the interface moves), and the windows of the
//! panels that left the main window (ADR-0315). Losing it costs the
//! user a few drags, so it is handled more lightly than the destination
//! list (ADR-0014):
//!
//! - **Writes** are atomic (temporary file, sync, rename) and happen under
//!   one lock. A change reaches memory only after it reached the disk, and
//!   a state that does not validate is refused, never written.
//! - **Opening** reads the file once and creates nothing: a missing file
//!   is the default layout, and the file and its directory are created by
//!   the first write.
//! - **A corrupt file or a format version this build does not read** is
//!   not read: the store starts from the default layout and leaves the
//!   file exactly as it was until the next save, which follows a change
//!   the user made. That save first keeps a copy of it beside the file
//!   (`crate::original`), so going back to an older version loses no saved
//!   layout. The caller is told why it was not read.
//!
//! [`WorkspaceStore::load`] answers from memory, so the UI may call it on
//! its thread. Every write syncs the disk, so call
//! [`WorkspaceStore::save`] from a background executor. Errors never carry
//! the file's path, which holds the user's name.
//!
//! Format, version 3:
//!
//! ```json
//! {
//!   "format": "openrecord.workspace",
//!   "version": 3,
//!   "layout": {
//!     "left_rail": 232,
//!     "right_rail": 296,
//!     "mixer": 160,
//!     "collapsed": { "left_rail": false, "right_rail": false, "mixer": false },
//!     "mixer_dock": "bottom",
//!     "preview_only": false
//!   },
//!   "saved": [ { "name": "Streaming", "layout": { "...": "as above" } } ],
//!   "display": { "motion": "full" },
//!   "panels": [ {
//!     "panel": "chat", "open": true,
//!     "x": 100, "y": 80, "width": 360, "height": 640,
//!     "maximized": false, "display": "an identifier, or null"
//!   } ]
//! }
//! ```
//!
//! `mixer_dock` is `"bottom"` or `"right"`; `motion` is `"full"` or
//! `"reduced"`. Version 1 is the same with an empty `display`, which reads
//! as full motion; it is read and rewritten as version 2 by the next save.
//! `panel` is a [`PanelKind::id`]; `panels` came with version 3, which is
//! written only once a panel has left the main window, so that an older
//! build still reads the layout of a user who never moved one.
//! Unknown fields are ignored when reading and lost when the file is
//! written again: a change that adds a field must therefore raise
//! `version`.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use openrecord_application::errors::ApplicationError;
use openrecord_application::ports::panel_windows::{PanelKind, PanelWindow, PanelWindows};
use openrecord_application::ports::preferences::WindowPlacement;
use openrecord_application::ports::workspace::{
    CollapsedPanels, DisplayPreferences, MixerDock, Motion, SavedLayout, WorkspaceLayout,
    WorkspaceState, WorkspaceStore,
};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::atomic::{create_private_dir_all, parent_dir, write_atomic};
use crate::original::Original;

/// The workspace file's name in the per-user config directory.
pub const WORKSPACE_FILE: &str = "workspace.json";

/// Value of the `format` field.
const FORMAT: &str = "openrecord.workspace";
/// The newest version this build reads, written once a panel has left the
/// main window.
const VERSION: u64 = 3;
/// The version written while no panel ever did.
const VERSION_WITHOUT_PANELS: u64 = 2;
/// The oldest version this build reads.
const OLDEST_VERSION: u64 = 1;

/// Why the workspace file could not be opened.
#[derive(Debug, Error)]
pub enum WorkspaceFileError {
    /// The path could not be made absolute.
    #[error("cannot resolve the workspace file's path: {0}")]
    Path(#[source] io::Error),
}

/// Why an existing file was not read. The store then starts from the
/// default layout and the file is left as it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unread {
    /// The file could not be read from the disk.
    Inaccessible,
    /// Not a workspace file, or one that does not validate.
    Corrupt,
    /// A workspace file of a format version this build does not read.
    OtherVersion(u64),
}

impl Unread {
    /// The file's version, when that is why it was not read.
    const fn version(self) -> Option<u64> {
        match self {
            Self::OtherVersion(version) => Some(version),
            Self::Inaccessible | Self::Corrupt => None,
        }
    }
}

impl fmt::Display for Unread {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Inaccessible => f.write_str("the file could not be read"),
            Self::Corrupt => f.write_str("the file is not a valid workspace file"),
            Self::OtherVersion(found) => write!(
                f,
                "the file is in format version {found}; this build reads versions \
                 {OLDEST_VERSION} to {VERSION}"
            ),
        }
    }
}

/// Result of [`JsonWorkspaceStore::open`].
#[derive(Debug)]
pub struct OpenedWorkspace {
    /// The store.
    pub store: JsonWorkspaceStore,
    /// Why an existing file was not read; `None` when it was read or did
    /// not exist.
    pub unread: Option<Unread>,
}

/// The workspace state, kept in a JSON file.
pub struct JsonWorkspaceStore {
    path: PathBuf,
    original: Original,
    kept: Mutex<Kept>,
}

/// What the file holds.
#[derive(Debug, Clone, Default)]
struct Kept {
    state: WorkspaceState,
    panels: PanelWindows,
}

impl fmt::Debug for JsonWorkspaceStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JsonWorkspaceStore").finish_non_exhaustive()
    }
}

impl JsonWorkspaceStore {
    /// Open the workspace file at `path`. See the module documentation for
    /// what happens to a missing, corrupt or other-version file.
    pub fn open(path: impl AsRef<Path>) -> Result<OpenedWorkspace, WorkspaceFileError> {
        let path = std::path::absolute(path.as_ref()).map_err(WorkspaceFileError::Path)?;
        let mut original = Original::none();
        let (kept, unread) = match fs::read(&path) {
            Ok(bytes) => match decode(&bytes) {
                Ok(kept) => {
                    original = Original::read(&bytes);
                    (kept, None)
                }
                Err(unread) => (Kept::default(), Some(unread)),
            },
            Err(error) if error.kind() == io::ErrorKind::NotFound => (Kept::default(), None),
            Err(_) => (Kept::default(), Some(Unread::Inaccessible)),
        };
        if let Some(unread) = unread {
            original = Original::unread(unread.version());
        }
        Ok(OpenedWorkspace {
            store: Self {
                path,
                original,
                kept: Mutex::new(kept),
            },
            unread,
        })
    }

    fn lock(&self) -> MutexGuard<'_, Kept> {
        // Memory changes only after a successful write, so a panic while
        // the lock was held left memory consistent with the file.
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Write what `change` makes of what is kept, then keep it. The lock is
    /// held throughout, so a save of the layout and one of the panels'
    /// windows never undo each other.
    fn write(&self, change: impl FnOnce(&mut Kept)) -> Result<(), ApplicationError> {
        let mut current = self.lock();
        let mut next = current.clone();
        change(&mut next);
        let failed = |error: io::Error| {
            ApplicationError::Adapter(format!("cannot write the workspace file: {error}"))
        };
        let bytes = encode(&next).map_err(|error| failed(io::Error::other(error)))?;
        create_private_dir_all(parent_dir(&self.path)).map_err(failed)?;
        self.original
            .keep_before(&self.path, &bytes)
            .map_err(failed)?;
        write_atomic(&self.path, &bytes).map_err(failed)?;
        *current = next;
        Ok(())
    }
}

impl WorkspaceStore for JsonWorkspaceStore {
    fn load(&self) -> Result<WorkspaceState, ApplicationError> {
        Ok(self.lock().state.clone())
    }

    fn save(&self, state: &WorkspaceState) -> Result<(), ApplicationError> {
        if !state.is_valid() {
            return Err(ApplicationError::Adapter(
                "the workspace state is not valid".to_owned(),
            ));
        }
        self.write(|kept| kept.state.clone_from(state))
    }

    fn panel_windows(&self) -> Result<PanelWindows, ApplicationError> {
        Ok(self.lock().panels.clone())
    }

    fn save_panel_windows(&self, windows: &PanelWindows) -> Result<(), ApplicationError> {
        self.write(|kept| kept.panels.clone_from(windows))
    }
}

/// The fields read first, to decide whether to read the rest.
#[derive(Deserialize)]
struct Envelope {
    format: String,
    version: u64,
}

#[derive(Serialize, Deserialize)]
struct File {
    format: String,
    version: u64,
    layout: StoredLayout,
    #[serde(default)]
    saved: Vec<StoredSaved>,
    #[serde(default)]
    display: StoredDisplay,
    /// The panels' windows. None before version 3.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    panels: Vec<StoredPanel>,
}

#[derive(Serialize, Deserialize)]
struct StoredPanel {
    panel: String,
    open: bool,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    maximized: bool,
    display: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct StoredLayout {
    left_rail: u16,
    right_rail: u16,
    mixer: u16,
    collapsed: StoredCollapsed,
    mixer_dock: String,
    preview_only: bool,
}

#[derive(Serialize, Deserialize)]
struct StoredCollapsed {
    left_rail: bool,
    right_rail: bool,
    mixer: bool,
}

#[derive(Serialize, Deserialize)]
struct StoredSaved {
    name: String,
    layout: StoredLayout,
}

/// The display settings. Empty in version 1.
#[derive(Serialize, Deserialize, Default)]
struct StoredDisplay {
    /// `"full"` or `"reduced"`; missing in version 1, which reads as full.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    motion: Option<String>,
}

fn decode(bytes: &[u8]) -> Result<Kept, Unread> {
    let envelope: Envelope = serde_json::from_slice(bytes).map_err(|_| Unread::Corrupt)?;
    if envelope.format != FORMAT {
        return Err(Unread::Corrupt);
    }
    if !(OLDEST_VERSION..=VERSION).contains(&envelope.version) {
        return Err(Unread::OtherVersion(envelope.version));
    }
    let file: File = serde_json::from_slice(bytes).map_err(|_| Unread::Corrupt)?;
    let state = WorkspaceState {
        layout: layout_from(&file.layout)?,
        saved: file
            .saved
            .iter()
            .map(|saved| {
                Ok(SavedLayout {
                    name: saved.name.clone(),
                    layout: layout_from(&saved.layout)?,
                })
            })
            .collect::<Result<_, Unread>>()?,
        display: DisplayPreferences {
            motion: match file.display.motion.as_deref() {
                None | Some("full") => Motion::Full,
                Some("reduced") => Motion::Reduced,
                Some(_) => return Err(Unread::Corrupt),
            },
        },
    };
    if !state.is_valid() {
        return Err(Unread::Corrupt);
    }
    // A panel this build does not have is left out, not a reason to lose
    // the layout.
    let panels = file
        .panels
        .into_iter()
        .filter_map(|stored| {
            Some(PanelWindow {
                panel: PanelKind::from_id(&stored.panel)?,
                open: stored.open,
                placement: WindowPlacement {
                    x: stored.x,
                    y: stored.y,
                    width: stored.width,
                    height: stored.height,
                    maximized: stored.maximized,
                    display: stored.display,
                },
            })
        })
        .collect();
    Ok(Kept {
        state,
        panels: PanelWindows::new(panels).ok_or(Unread::Corrupt)?,
    })
}

fn layout_from(stored: &StoredLayout) -> Result<WorkspaceLayout, Unread> {
    let mixer_dock = match stored.mixer_dock.as_str() {
        "bottom" => MixerDock::Bottom,
        "right" => MixerDock::Right,
        _ => return Err(Unread::Corrupt),
    };
    Ok(WorkspaceLayout {
        left_rail: stored.left_rail,
        right_rail: stored.right_rail,
        mixer: stored.mixer,
        collapsed: CollapsedPanels {
            left_rail: stored.collapsed.left_rail,
            right_rail: stored.collapsed.right_rail,
            mixer: stored.collapsed.mixer,
        },
        mixer_dock,
        preview_only: stored.preview_only,
    })
}

fn stored(layout: &WorkspaceLayout) -> StoredLayout {
    StoredLayout {
        left_rail: layout.left_rail,
        right_rail: layout.right_rail,
        mixer: layout.mixer,
        collapsed: StoredCollapsed {
            left_rail: layout.collapsed.left_rail,
            right_rail: layout.collapsed.right_rail,
            mixer: layout.collapsed.mixer,
        },
        mixer_dock: match layout.mixer_dock {
            MixerDock::Bottom => "bottom",
            MixerDock::Right => "right",
        }
        .to_owned(),
        preview_only: layout.preview_only,
    }
}

/// Serialise the state: pretty-printed, with a final newline.
fn encode(Kept { state, panels }: &Kept) -> serde_json::Result<Vec<u8>> {
    let panels: Vec<StoredPanel> = panels
        .all()
        .iter()
        .map(|window| StoredPanel {
            panel: window.panel.id().to_owned(),
            open: window.open,
            x: window.placement.x,
            y: window.placement.y,
            width: window.placement.width,
            height: window.placement.height,
            maximized: window.placement.maximized,
            display: window.placement.display.clone(),
        })
        .collect();
    let file = File {
        format: FORMAT.to_owned(),
        version: if panels.is_empty() {
            VERSION_WITHOUT_PANELS
        } else {
            VERSION
        },
        layout: stored(&state.layout),
        saved: state
            .saved
            .iter()
            .map(|saved| StoredSaved {
                name: saved.name.clone(),
                layout: stored(&saved.layout),
            })
            .collect(),
        display: StoredDisplay {
            motion: Some(
                match state.display.motion {
                    Motion::Full => "full",
                    Motion::Reduced => "reduced",
                }
                .to_owned(),
            ),
        },
        panels,
    };
    let mut bytes = serde_json::to_vec_pretty(&file)?;
    bytes.push(b'\n');
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::workspace::{MAX_SAVED_LAYOUTS, RAIL_MAX};

    use super::*;
    use crate::test_support::TempDir;

    fn sample() -> WorkspaceState {
        let layout = WorkspaceLayout {
            left_rail: 240,
            right_rail: 320,
            mixer: 200,
            collapsed: CollapsedPanels {
                left_rail: true,
                right_rail: false,
                mixer: true,
            },
            mixer_dock: MixerDock::Right,
            preview_only: true,
        };
        WorkspaceState {
            layout,
            saved: vec![
                SavedLayout {
                    name: "Streaming".to_owned(),
                    layout: WorkspaceLayout::DEFAULT,
                },
                SavedLayout {
                    name: "Wide preview".to_owned(),
                    layout,
                },
            ],
            display: DisplayPreferences {
                motion: Motion::Reduced,
            },
        }
    }

    fn open(path: &Path) -> JsonWorkspaceStore {
        let opened = JsonWorkspaceStore::open(path).unwrap();
        assert_eq!(opened.unread, None);
        opened.store
    }

    #[test]
    fn a_missing_file_is_the_default_layout_and_opening_creates_nothing() {
        let dir = TempDir::new("workspace-missing");
        let path = dir.path().join("nested").join(WORKSPACE_FILE);
        let store = open(&path);
        assert_eq!(store.load().unwrap(), WorkspaceState::default());
        assert!(!path.exists());
        assert!(!path.parent().unwrap().exists());
    }

    #[test]
    fn a_saved_state_is_read_back_after_reopening() {
        let dir = TempDir::new("workspace-roundtrip");
        let path = dir.path().join("nested").join(WORKSPACE_FILE);
        let store = open(&path);
        store.save(&sample()).unwrap();
        assert_eq!(store.load().unwrap(), sample());
        drop(store);
        assert_eq!(open(&path).load().unwrap(), sample());
        let text = fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("\"format\": \"openrecord.workspace\""),
            "{text}"
        );
        assert!(text.contains("\"version\": 2"), "{text}");
        assert!(text.contains("\"mixer_dock\": \"right\""), "{text}");
        assert!(text.contains("\"motion\": \"reduced\""), "{text}");
        assert!(text.ends_with('\n'));
    }

    #[test]
    fn the_documented_format_reads() {
        let dir = TempDir::new("workspace-documented");
        let path = dir.path().join(WORKSPACE_FILE);
        fs::write(
            &path,
            br#"{"format":"openrecord.workspace","version":2,"layout":{"left_rail":232,"right_rail":296,"mixer":160,"collapsed":{"left_rail":false,"right_rail":false,"mixer":false},"mixer_dock":"bottom","preview_only":false},"saved":[],"display":{"motion":"full"},"later":"ignored"}"#,
        )
        .unwrap();
        assert_eq!(open(&path).load().unwrap(), WorkspaceState::default());
    }

    fn chat_window(open: bool) -> PanelWindows {
        PanelWindows::new(vec![PanelWindow {
            panel: PanelKind::Chat,
            open,
            placement: WindowPlacement {
                x: -1_900,
                y: 40,
                width: 360,
                height: 700,
                maximized: false,
                display: Some("1111-2222".to_owned()),
            },
        }])
        .expect("one window")
    }

    #[test]
    fn the_panels_windows_are_kept_beside_the_layout_and_neither_save_undoes_the_other() {
        let dir = TempDir::new("workspace-panels");
        let path = dir.path().join(WORKSPACE_FILE);
        let store = open(&path);
        assert_eq!(store.panel_windows().unwrap(), PanelWindows::default());
        store.save(&sample()).unwrap();
        store.save_panel_windows(&chat_window(true)).unwrap();
        assert_eq!(store.load().unwrap(), sample());
        store.save(&WorkspaceState::default()).unwrap();
        assert_eq!(store.panel_windows().unwrap(), chat_window(true));
        drop(store);

        let store = open(&path);
        assert_eq!(store.load().unwrap(), WorkspaceState::default());
        assert_eq!(store.panel_windows().unwrap(), chat_window(true));
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"version\": 3"), "{text}");
        assert!(text.contains("\"panel\": \"chat\""), "{text}");
        store.save_panel_windows(&chat_window(false)).unwrap();
        drop(store);
        assert_eq!(open(&path).panel_windows().unwrap(), chat_window(false));
    }

    #[test]
    fn a_panel_of_another_build_is_left_out_and_a_bad_place_is_corrupt() {
        let file = |panel: &str, width: i32| {
            format!(
                r#"{{"format":"openrecord.workspace","version":3,"layout":{{"left_rail":240,"right_rail":296,"mixer":160,"collapsed":{{"left_rail":false,"right_rail":false,"mixer":false}},"mixer_dock":"bottom","preview_only":false}},"panels":[{{"panel":"{panel}","open":true,"x":0,"y":0,"width":{width},"height":300,"maximized":false,"display":null}}]}}"#
            )
        };
        let dir = TempDir::new("workspace-panels-read");
        let path = dir.path().join(WORKSPACE_FILE);
        fs::write(&path, file("timeline", 300)).unwrap();
        let store = open(&path);
        assert_eq!(store.load().unwrap().layout.left_rail, 240);
        assert_eq!(store.panel_windows().unwrap(), PanelWindows::default());

        fs::write(&path, file("chat", 300)).unwrap();
        assert_eq!(open(&path).panel_windows().unwrap().all().len(), 1);
        fs::write(&path, file("chat", 0)).unwrap();
        let opened = JsonWorkspaceStore::open(&path).unwrap();
        assert_eq!(opened.unread, Some(Unread::Corrupt));
    }

    #[test]
    fn a_version_1_file_reads_with_full_motion_and_is_rewritten_as_version_2() {
        let dir = TempDir::new("workspace-version-1");
        let path = dir.path().join(WORKSPACE_FILE);
        let version_1 = br#"{"format":"openrecord.workspace","version":1,"layout":{"left_rail":240,"right_rail":296,"mixer":160,"collapsed":{"left_rail":false,"right_rail":false,"mixer":false},"mixer_dock":"bottom","preview_only":false},"saved":[],"display":{}}"#;
        fs::write(&path, version_1).unwrap();
        let store = open(&path);
        let read = store.load().unwrap();
        assert_eq!(read.layout.left_rail, 240);
        assert_eq!(read.display.motion, Motion::Full);
        // Reading leaves the file alone; the next save rewrites it.
        assert_eq!(fs::read(&path).unwrap(), version_1);
        store.save(&read).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"version\": 2"), "{text}");
        assert!(text.contains("\"motion\": \"full\""), "{text}");
        assert_eq!(open(&path).load().unwrap(), read);
    }

    /// Opens `bytes` and checks that the store starts from the defaults,
    /// says why, and leaves the file as it was until a real save.
    fn unread_until_saved(label: &str, bytes: &[u8], expected: Unread) {
        let dir = TempDir::new(label);
        let path = dir.path().join(WORKSPACE_FILE);
        fs::write(&path, bytes).unwrap();
        let opened = JsonWorkspaceStore::open(&path).unwrap();
        assert_eq!(opened.unread, Some(expected), "{label}");
        let store = opened.store;
        assert_eq!(store.load().unwrap(), WorkspaceState::default(), "{label}");
        // Reading again and a refused save leave the file alone.
        assert_eq!(store.load().unwrap(), WorkspaceState::default(), "{label}");
        let invalid = WorkspaceState {
            layout: WorkspaceLayout {
                left_rail: RAIL_MAX + 1,
                ..WorkspaceLayout::DEFAULT
            },
            ..WorkspaceState::default()
        };
        assert!(store.save(&invalid).is_err(), "{label}");
        assert_eq!(fs::read(&path).unwrap(), bytes, "{label}: file untouched");
        let names: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names.len(), 1, "{label}: nothing set aside: {names:?}");
        // The next real save replaces it, and keeps a copy.
        store.save(&sample()).unwrap();
        assert_eq!(open(&path).load().unwrap(), sample(), "{label}");
        let kept: Vec<Vec<u8>> = fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|other| *other != path)
            .map(|other| fs::read(other).unwrap())
            .collect();
        assert_eq!(kept, [bytes.to_vec()], "{label}: the file is kept");
    }

    #[test]
    fn an_unknown_version_reads_as_the_defaults_and_is_kept_until_the_next_save() {
        unread_until_saved(
            "workspace-newer",
            br#"{"format":"openrecord.workspace","version":4,"layout":{}}"#,
            Unread::OtherVersion(4),
        );
        unread_until_saved(
            "workspace-older",
            br#"{"format":"openrecord.workspace","version":0}"#,
            Unread::OtherVersion(0),
        );
    }

    #[test]
    fn a_corrupt_file_reads_as_the_defaults_and_is_kept_until_the_next_save() {
        let cases: [&[u8]; 7] = [
            b"not json",
            br#"{"format":"openrecord.preferences","version":1}"#,
            br#"{"format":"openrecord.workspace","version":1}"#,
            br#"{"format":"openrecord.workspace","version":1,"layout":{"left_rail":100,"right_rail":296,"mixer":160,"collapsed":{"left_rail":false,"right_rail":false,"mixer":false},"mixer_dock":"bottom","preview_only":false}}"#,
            br#"{"format":"openrecord.workspace","version":1,"layout":{"left_rail":232,"right_rail":296,"mixer":160,"collapsed":{"left_rail":false,"right_rail":false,"mixer":false},"mixer_dock":"left","preview_only":false}}"#,
            br#"{"format":"openrecord.workspace","version":1,"layout":{"left_rail":232,"right_rail":296,"mixer":160,"collapsed":{"left_rail":false,"right_rail":false,"mixer":false},"mixer_dock":"bottom","preview_only":false},"saved":[{"name":"","layout":{"left_rail":232,"right_rail":296,"mixer":160,"collapsed":{"left_rail":false,"right_rail":false,"mixer":false},"mixer_dock":"bottom","preview_only":false}}]}"#,
            br#"{"format":"openrecord.workspace","version":2,"layout":{"left_rail":232,"right_rail":296,"mixer":160,"collapsed":{"left_rail":false,"right_rail":false,"mixer":false},"mixer_dock":"bottom","preview_only":false},"display":{"motion":"slow"}}"#,
        ];
        for (n, bytes) in cases.into_iter().enumerate() {
            unread_until_saved(&format!("workspace-corrupt-{n}"), bytes, Unread::Corrupt);
        }
    }

    #[test]
    fn more_than_eight_saved_layouts_are_refused() {
        let dir = TempDir::new("workspace-too-many");
        let path = dir.path().join(WORKSPACE_FILE);
        let store = open(&path);
        let mut state = sample();
        state.saved = (0..=MAX_SAVED_LAYOUTS)
            .map(|n| SavedLayout {
                name: format!("Layout {n}"),
                layout: WorkspaceLayout::DEFAULT,
            })
            .collect();
        assert!(store.save(&state).is_err());
        assert!(!path.exists());
        assert_eq!(store.load().unwrap(), WorkspaceState::default());
    }

    #[test]
    fn a_failed_write_changes_nothing_in_memory_and_names_no_path() {
        let dir = TempDir::new("workspace-unwritable");
        let path = dir.path().join(WORKSPACE_FILE);
        let store = open(&path);
        store.save(&sample()).unwrap();

        // A directory in place of the file makes the rename over it fail on
        // every platform.
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        let error = store.save(&WorkspaceState::default()).unwrap_err();
        let text = error.to_string();
        assert!(text.contains("cannot write the workspace file"), "{text}");
        assert!(!text.contains(&*dir.path().to_string_lossy()), "{text}");
        assert_eq!(store.load().unwrap(), sample());
        let debug = format!("{store:?}");
        assert!(!debug.contains(&*dir.path().to_string_lossy()), "{debug}");

        fs::remove_dir(&path).unwrap();
        let names: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert!(names.is_empty(), "a temporary file was left: {names:?}");
    }
}

//! The setup logic against an in-memory registry and file system. No
//! test here touches the real registry, Program Files or the permission
//! prompt.

#![allow(clippy::unwrap_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::*;
use crate::shared::ids;

const USER: &str = "S-1-5-21-1004336348-1177238915-682003330-1001";
const OTHER_USER: &str = "S-1-5-21-1004336348-1177238915-682003330-1002";
const ENTRA_USER: &str = "S-1-12-1-1111111111-2222222222-3333333333-4044444444";
const LOCAL_GROUP: &str = "S-1-5-21-1004336348-1177238915-682003330-1010";

// --- Command line ------------------------------------------------------------

fn line(arguments: &[&str]) -> CommandLine {
    parse_command_line(arguments.iter().map(OsString::from))
}

#[test]
fn an_ordinary_start_is_the_app() {
    assert_eq!(line(&[]), CommandLine::App);
    assert_eq!(line(&["--verbose", "file.json"]), CommandLine::App);
}

#[test]
fn only_the_two_exact_command_lines_run_the_step() {
    assert_eq!(
        line(&[INSTALL_ARGUMENT, USER]),
        CommandLine::Setup(Command::Install(Sid::parse(USER).unwrap()))
    );
    assert_eq!(
        line(&[INSTALL_ARGUMENT, ENTRA_USER]),
        CommandLine::Setup(Command::Install(Sid::parse(ENTRA_USER).unwrap()))
    );
    assert_eq!(
        line(&[UNINSTALL_ARGUMENT]),
        CommandLine::Setup(Command::Uninstall)
    );
}

#[test]
fn anything_else_mentioning_a_setup_argument_is_refused() {
    let dll = "C:\\Users\\Public\\evil.dll";
    for arguments in [
        vec![INSTALL_ARGUMENT],
        vec![INSTALL_ARGUMENT, USER, dll],
        vec![INSTALL_ARGUMENT, dll],
        vec![INSTALL_ARGUMENT, "S-1-5-32-545"],
        vec![INSTALL_ARGUMENT, "S-1-1-0"],
        vec![INSTALL_ARGUMENT, "S-1-5-18"],
        vec![INSTALL_ARGUMENT, " S-1-5-21-1-2-3-1001"],
        vec![UNINSTALL_ARGUMENT, USER],
        vec![UNINSTALL_ARGUMENT, INSTALL_ARGUMENT, USER],
        vec!["--other", UNINSTALL_ARGUMENT],
        vec![USER, INSTALL_ARGUMENT],
        vec!["--VCAM-UNINSTALL"],
        vec!["--vcam-install=S-1-5-21-1-2-3-1001"],
        vec!["--vcam-dll", dll],
    ] {
        assert_eq!(line(&arguments), CommandLine::Refused, "{arguments:?}");
    }
}

#[test]
fn only_user_account_sids_are_accepted() {
    for sid in [USER, ENTRA_USER, "S-1-5-21-1-2-3-500"] {
        assert!(user_account_sid(sid).is_some(), "{sid}");
    }
    for sid in [
        "S-1-1-0",
        "S-1-5-11",
        "S-1-5-18",
        "S-1-5-32-544",
        "S-1-5-21-1-2-3",
        "S-1-5-21-1-2-3-4-5",
        "S-1-12-1-1-2-3",
        "S-1-5-21-1-2-3-01",
        "S-1-5-21-1-2-3-1001)(A;;GA;;;WD)",
    ] {
        assert!(user_account_sid(sid).is_none(), "{sid}");
    }
}

#[test]
fn exit_codes_round_trip_and_unknown_codes_are_failures() {
    let codes: BTreeSet<u8> = Outcome::ALL.iter().map(|outcome| outcome.code()).collect();
    assert_eq!(codes.len(), Outcome::ALL.len());
    assert_eq!(Outcome::Done.code(), 0);
    for outcome in Outcome::ALL {
        assert_eq!(Outcome::from_code(outcome.code().into()), outcome);
    }
    for code in [1, 2, 101, 0xC000_0005] {
        assert_eq!(Outcome::from_code(code), Outcome::Failed);
    }
}

// --- Component checks -------------------------------------------------------

/// A minimal PE image for `machine`, with `extra` appended.
fn dll(machine: u16, extra: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0u8; 0x40];
    bytes[..2].copy_from_slice(b"MZ");
    bytes[0x3C..0x40].copy_from_slice(&0x40i32.to_le_bytes());
    bytes.extend_from_slice(b"PE\0\0");
    bytes.extend_from_slice(&machine.to_le_bytes());
    bytes.extend_from_slice(&[0; 18]);
    bytes.extend_from_slice(extra);
    bytes
}

const EXPORTS: &[u8] = b"DllGetClassObject\0DllCanUnloadNow\0";

#[test]
fn a_camera_source_for_this_processor_passes() {
    assert_eq!(pe_machine(&dll(MACHINE_X64, EXPORTS)), Some(MACHINE_X64));
    assert_eq!(
        check_component(&dll(MACHINE_X64, EXPORTS), MACHINE_X64, false),
        Ok(())
    );
    assert_eq!(
        check_component(&dll(MACHINE_ARM64, EXPORTS), MACHINE_ARM64, false),
        Ok(())
    );
}

#[test]
fn other_files_are_refused() {
    assert_eq!(
        check_component(&dll(MACHINE_X64, EXPORTS), MACHINE_ARM64, true),
        Err(ComponentError::WrongMachine { found: MACHINE_X64 })
    );
    assert_eq!(
        check_component(&dll(MACHINE_X64, b"DllGetClassObject"), MACHINE_X64, true),
        Err(ComponentError::NotTheCameraSource)
    );
    let mut not_pe = dll(MACHINE_X64, EXPORTS);
    not_pe[0x41] = b'X';
    let mut negative = dll(MACHINE_X64, EXPORTS);
    negative[0x3C..0x40].copy_from_slice(&(-4i32).to_le_bytes());
    let mut beyond = dll(MACHINE_X64, EXPORTS);
    beyond[0x3C..0x40].copy_from_slice(&i32::MAX.to_le_bytes());
    for bytes in [
        Vec::new(),
        b"MZ".to_vec(),
        b"PK\x03\x04".to_vec(),
        dll(MACHINE_X64, EXPORTS)[..0x44].to_vec(),
        not_pe,
        negative,
        beyond,
    ] {
        assert_eq!(pe_machine(&bytes), None);
        assert_eq!(
            check_component(&bytes, MACHINE_X64, true),
            Err(ComponentError::NotADll)
        );
    }
}

#[test]
fn a_shared_vc_runtime_must_be_installed() {
    for import in [&b"VCRUNTIME140.dll"[..], b"vcruntime140.dll"] {
        let bytes = dll(MACHINE_X64, &[EXPORTS, import].concat());
        assert_eq!(
            check_component(&bytes, MACHINE_X64, false),
            Err(ComponentError::NeedsVcRuntime)
        );
        assert_eq!(check_component(&bytes, MACHINE_X64, true), Ok(()));
    }
}

/// The real DLLs, when variables name them: the one `xtask camera-source`
/// builds (static C runtime) in `OPENRECORD_STATIC_CAMERA_SOURCE_DLL`
/// passes the check, and a debug build of the source (dynamic C runtime)
/// in `OPENRECORD_DYNAMIC_CAMERA_SOURCE_DLL` is refused on a PC without
/// the Visual C++ runtime. Without the variables the test checks nothing.
#[test]
fn the_built_components_meet_the_check() {
    let native = if cfg!(target_arch = "aarch64") {
        MACHINE_ARM64
    } else {
        MACHINE_X64
    };
    if let Some(path) = std::env::var_os("OPENRECORD_STATIC_CAMERA_SOURCE_DLL") {
        let bytes = std::fs::read(path).unwrap();
        assert_eq!(check_component(&bytes, native, false), Ok(()));
    }
    if let Some(path) = std::env::var_os("OPENRECORD_DYNAMIC_CAMERA_SOURCE_DLL") {
        let bytes = std::fs::read(path).unwrap();
        assert_eq!(
            check_component(&bytes, native, false),
            Err(ComponentError::NeedsVcRuntime)
        );
        assert_eq!(check_component(&bytes, native, true), Ok(()));
    }
}

// --- In-memory machine ------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
enum Value {
    String(String),
    MultiString(Vec<String>),
    Dword(u32),
}

/// Registry keys are compared without case, as Windows does.
fn key_of(key: &str) -> String {
    key.to_ascii_lowercase()
}

#[derive(Debug, Default)]
struct FakeMachine {
    keys: BTreeMap<String, BTreeMap<String, Value>>,
    files: BTreeMap<PathBuf, Vec<u8>>,
    dirs: BTreeSet<PathBuf>,
    in_use: BTreeSet<PathBuf>,
    groups: BTreeSet<String>,
    /// Every change, in order.
    log: Vec<String>,
}

impl FakeMachine {
    fn value(&self, key: &str, value: Option<&str>) -> Option<&Value> {
        self.keys.get(&key_of(key))?.get(value.unwrap_or(""))
    }

    fn has_key(&self, key: &str) -> bool {
        self.keys.contains_key(&key_of(key))
    }

    fn set(&mut self, key: &str, value: Option<&str>, data: Value) {
        self.log
            .push(format!("set {key}\\{}", value.unwrap_or("@")));
        self.keys
            .entry(key_of(key))
            .or_default()
            .insert(value.unwrap_or("").to_owned(), data);
    }

    fn writes(&self) -> usize {
        self.log.len()
    }
}

impl Machine for FakeMachine {
    fn read_multi_string(
        &self,
        key: &str,
        value: &str,
    ) -> Result<Option<Vec<String>>, MachineError> {
        Ok(match self.value(key, Some(value)) {
            Some(Value::MultiString(list)) => Some(list.clone()),
            _ => None,
        })
    }

    fn set_string(
        &mut self,
        key: &str,
        value: Option<&str>,
        data: &str,
    ) -> Result<(), MachineError> {
        self.set(key, value, Value::String(data.to_owned()));
        Ok(())
    }

    fn set_multi_string(
        &mut self,
        key: &str,
        value: &str,
        data: &[String],
    ) -> Result<(), MachineError> {
        self.set(key, Some(value), Value::MultiString(data.to_vec()));
        Ok(())
    }

    fn set_dword(&mut self, key: &str, value: &str, data: u32) -> Result<(), MachineError> {
        self.set(key, Some(value), Value::Dword(data));
        Ok(())
    }

    fn delete_tree(&mut self, key: &str) -> Result<(), MachineError> {
        self.log.push(format!("delete tree {key}"));
        let key = key_of(key);
        let below = format!("{key}\\");
        self.keys
            .retain(|name, _| *name != key && !name.starts_with(&below));
        Ok(())
    }

    fn delete_key_if_empty(&mut self, key: &str) -> Result<(), MachineError> {
        let key = key_of(key);
        let below = format!("{key}\\");
        let has_values = self.keys.get(&key).is_some_and(|values| !values.is_empty());
        let has_subkeys = self.keys.keys().any(|name| name.starts_with(&below));
        if !has_values && !has_subkeys {
            self.log.push(format!("delete empty {key}"));
            self.keys.remove(&key);
        }
        Ok(())
    }

    fn read_file(&self, path: &Path, limit: u64) -> Result<Option<Vec<u8>>, MachineError> {
        let limit = usize::try_from(limit).unwrap().saturating_add(1);
        Ok(self
            .files
            .get(path)
            .map(|bytes| bytes[..bytes.len().min(limit)].to_vec()))
    }

    fn replace_file(&mut self, path: &Path, bytes: &[u8]) -> Result<(), MachineError> {
        if self.in_use.contains(path) {
            return Err(MachineError::InUse);
        }
        self.log.push(format!("write {}", path.display()));
        let mut dir = path.parent();
        while let Some(folder) = dir {
            self.dirs.insert(folder.to_path_buf());
            dir = folder.parent();
        }
        self.files.insert(path.to_path_buf(), bytes.to_vec());
        Ok(())
    }

    fn remove_file(&mut self, path: &Path) -> Result<(), MachineError> {
        if self.in_use.contains(path) {
            return Err(MachineError::InUse);
        }
        if self.files.remove(path).is_some() {
            self.log.push(format!("remove {}", path.display()));
        }
        Ok(())
    }

    fn remove_dir_if_empty(&mut self, path: &Path) -> Result<(), MachineError> {
        let occupied = self.files.keys().any(|file| file.parent() == Some(path))
            || self.dirs.iter().any(|dir| dir.parent() == Some(path));
        if !occupied && self.dirs.remove(path) {
            self.log.push(format!("remove dir {}", path.display()));
        }
        Ok(())
    }

    fn account_kind(&self, sid: &Sid) -> AccountKind {
        if self.groups.contains(sid.as_str()) {
            AccountKind::Group
        } else {
            AccountKind::User
        }
    }
}

fn program_files() -> PathBuf {
    PathBuf::from("C:\\Program Files")
}

fn source_path() -> PathBuf {
    PathBuf::from("D:\\portable\\open-record").join(ids::COMPONENT_FILE_NAME)
}

fn target_path() -> PathBuf {
    installed_component(&program_files())
}

fn facts() -> Facts {
    Facts {
        os_build: Some(26_100),
        native_machine: Some(MACHINE_X64),
        process_is_64_bit: true,
        program_files: Some(program_files()),
        component: Some(source_path()),
        vc_runtime_installed: false,
    }
}

/// A machine with a valid component next to the executable.
fn machine() -> FakeMachine {
    let mut machine = FakeMachine::default();
    machine
        .files
        .insert(source_path(), dll(MACHINE_X64, EXPORTS));
    machine
}

fn user() -> Sid {
    Sid::parse(USER).unwrap()
}

fn allow_list(machine: &FakeMachine) -> Option<Vec<String>> {
    machine
        .read_multi_string(ids::SETTINGS_KEY, ids::ALLOWED_USERS_VALUE)
        .unwrap()
}

// --- Install ----------------------------------------------------------------

#[test]
fn an_install_writes_what_the_script_wrote_in_its_order() {
    let mut machine = machine();
    let installed = install(&mut machine, &facts(), &user()).unwrap();
    assert_eq!(
        installed,
        Installed {
            allowed: 1,
            dropped: 0,
            copied: true
        }
    );
    let target = target_path();
    assert_eq!(
        target,
        PathBuf::from("C:\\Program Files")
            .join("OpenRecord")
            .join("VirtualCamera")
            .join("openrecord_virtual_camera_source.dll")
    );
    assert_eq!(machine.files[&target], dll(MACHINE_X64, EXPORTS));
    assert_eq!(
        machine.value(ids::SETTINGS_KEY, Some(ids::ALLOWED_USERS_VALUE)),
        Some(&Value::MultiString(vec![USER.to_owned()]))
    );
    assert_eq!(
        machine.value(ids::SETTINGS_KEY, Some(ids::PROTOCOL_VERSION_VALUE)),
        Some(&Value::Dword(1))
    );
    assert_eq!(
        machine.value(ids::CLASS_KEY, None),
        Some(&Value::String("Open Record virtual camera source".into()))
    );
    assert_eq!(
        machine.value(ids::INPROC_SERVER_KEY, None),
        Some(&Value::String(target.to_str().unwrap().to_owned()))
    );
    assert_eq!(
        machine.value(ids::INPROC_SERVER_KEY, Some("ThreadingModel")),
        Some(&Value::String("Both".into()))
    );
    // The DLL, then the settings (allow-list first), then the CLSID.
    assert_eq!(
        machine.log,
        [
            format!("write {}", target.display()),
            format!("set {}\\AllowedUsers", ids::SETTINGS_KEY),
            format!("set {}\\ProtocolVersion", ids::SETTINGS_KEY),
            format!("set {}\\@", ids::CLASS_KEY),
            format!("set {}\\@", ids::INPROC_SERVER_KEY),
            format!("set {}\\ThreadingModel", ids::INPROC_SERVER_KEY),
        ]
    );
}

#[test]
fn an_install_keeps_the_allow_list_and_adds_the_user_once() {
    let mut machine = machine();
    machine.set(
        ids::SETTINGS_KEY,
        Some(ids::ALLOWED_USERS_VALUE),
        Value::MultiString(vec![
            OTHER_USER.into(),
            "not a sid".into(),
            OTHER_USER.into(),
            ENTRA_USER.into(),
            ")(A;;GA;;;WD)".into(),
        ]),
    );
    let installed = install(&mut machine, &facts(), &user()).unwrap();
    assert_eq!((installed.allowed, installed.dropped), (3, 2));
    assert_eq!(
        allow_list(&machine).unwrap(),
        [OTHER_USER, ENTRA_USER, USER]
    );
    // Installing again for the same account changes nothing in the list
    // and does not rewrite an identical DLL.
    let again = install(&mut machine, &facts(), &user()).unwrap();
    assert_eq!(
        again,
        Installed {
            allowed: 3,
            dropped: 0,
            copied: false
        }
    );
    assert_eq!(
        allow_list(&machine).unwrap(),
        [OTHER_USER, ENTRA_USER, USER]
    );
}

#[test]
fn an_allow_list_of_another_type_is_replaced() {
    let mut machine = machine();
    machine.set(
        ids::SETTINGS_KEY,
        Some(ids::ALLOWED_USERS_VALUE),
        Value::String(OTHER_USER.into()),
    );
    install(&mut machine, &facts(), &user()).unwrap();
    assert_eq!(allow_list(&machine).unwrap(), [USER]);
}

#[test]
fn a_different_installed_dll_is_replaced() {
    let mut machine = machine();
    machine.files.insert(
        target_path(),
        dll(MACHINE_X64, b"old build DllGetClassObject"),
    );
    let installed = install(&mut machine, &facts(), &user()).unwrap();
    assert!(installed.copied);
    assert_eq!(machine.files[&target_path()], dll(MACHINE_X64, EXPORTS));
}

#[test]
fn a_dll_in_use_stops_the_install_before_the_registry() {
    let mut machine = machine();
    machine.files.insert(target_path(), b"old".to_vec());
    machine.in_use.insert(target_path());
    assert_eq!(
        install(&mut machine, &facts(), &user()),
        Err(Outcome::InUse)
    );
    assert_eq!(machine.writes(), 0);
    assert!(!machine.has_key(ids::SETTINGS_KEY));
}

#[test]
fn a_missing_or_wrong_component_writes_nothing() {
    let mut missing = FakeMachine::default();
    assert_eq!(
        install(&mut missing, &facts(), &user()),
        Err(Outcome::ComponentMissing)
    );
    let no_place = Facts {
        component: None,
        ..facts()
    };
    assert_eq!(
        install(&mut machine(), &no_place, &user()),
        Err(Outcome::ComponentMissing)
    );
    let too_large = vec![0u8; usize::try_from(MAX_COMPONENT_BYTES).unwrap() + 1];
    for bytes in [
        dll(MACHINE_ARM64, EXPORTS),
        dll(MACHINE_X64, b"no exports"),
        dll(MACHINE_X64, &[EXPORTS, b"VCRUNTIME140.dll"].concat()),
        b"not a dll".to_vec(),
        too_large,
    ] {
        let mut machine = FakeMachine::default();
        machine.files.insert(source_path(), bytes);
        assert_eq!(
            install(&mut machine, &facts(), &user()),
            Err(Outcome::InvalidComponent)
        );
        assert_eq!(machine.writes(), 0);
    }
}

#[test]
fn an_unsupported_pc_writes_nothing() {
    for facts in [
        Facts {
            os_build: Some(19_045),
            ..facts()
        },
        Facts {
            os_build: None,
            ..facts()
        },
        Facts {
            process_is_64_bit: false,
            ..facts()
        },
        Facts {
            native_machine: Some(0x014C),
            ..facts()
        },
        Facts {
            native_machine: None,
            ..facts()
        },
    ] {
        let mut machine = machine();
        assert_eq!(
            install(&mut machine, &facts, &user()),
            Err(Outcome::Unsupported),
            "{facts:?}"
        );
        assert_eq!(machine.writes(), 0);
    }
}

#[test]
fn an_arm64_pc_takes_an_arm64_component() {
    let mut machine = FakeMachine::default();
    machine
        .files
        .insert(source_path(), dll(MACHINE_ARM64, EXPORTS));
    let facts = Facts {
        native_machine: Some(MACHINE_ARM64),
        ..facts()
    };
    assert!(install(&mut machine, &facts, &user()).is_ok());
}

#[test]
fn a_group_is_never_allowed() {
    let mut machine = machine();
    machine.groups.insert(LOCAL_GROUP.into());
    let group = Sid::parse(LOCAL_GROUP).unwrap();
    assert_eq!(
        install(&mut machine, &facts(), &group),
        Err(Outcome::BadArguments)
    );
    // A well-known group that reaches `install` some other way.
    let users = Sid::parse("S-1-5-32-545").unwrap();
    assert_eq!(
        install(&mut machine, &facts(), &users),
        Err(Outcome::BadArguments)
    );
    assert_eq!(machine.writes(), 0);
}

// --- Uninstall --------------------------------------------------------------

#[test]
fn an_uninstall_removes_everything_the_install_wrote() {
    let mut machine = machine();
    install(&mut machine, &facts(), &user()).unwrap();
    machine.log.clear();
    uninstall(&mut machine, &facts()).unwrap();
    assert!(!machine.has_key(ids::CLASS_KEY));
    assert!(!machine.has_key(ids::INPROC_SERVER_KEY));
    assert!(!machine.has_key(ids::SETTINGS_KEY));
    assert!(!machine.files.contains_key(&target_path()));
    assert!(!machine.dirs.contains(&install_dir(&program_files())));
    assert!(!machine.dirs.contains(&program_files().join("OpenRecord")));
    // The component next to the executable stays.
    assert!(machine.files.contains_key(&source_path()));
    // The registration goes first.
    assert_eq!(machine.log[0], format!("delete tree {}", ids::CLASS_KEY));
    assert_eq!(machine.log[1], format!("delete tree {}", ids::SETTINGS_KEY));
}

#[test]
fn an_uninstall_keeps_other_open_record_keys_and_never_follows_the_registry() {
    let mut machine = machine();
    install(&mut machine, &facts(), &user()).unwrap();
    machine.set("SOFTWARE\\OpenRecord\\Other", Some("x"), Value::Dword(1));
    // A registration pointing elsewhere must not lead to deleting that.
    let elsewhere = PathBuf::from("C:\\Windows\\System32\\important.dll");
    machine.files.insert(elsewhere.clone(), b"keep".to_vec());
    machine.set(
        ids::INPROC_SERVER_KEY,
        None,
        Value::String(elsewhere.to_str().unwrap().into()),
    );
    uninstall(&mut machine, &facts()).unwrap();
    assert!(machine.files.contains_key(&elsewhere));
    assert!(machine.has_key("SOFTWARE\\OpenRecord\\Other"));
    assert!(!machine.has_key(ids::SETTINGS_KEY));
}

#[test]
fn an_uninstall_with_the_dll_in_use_still_cleans_the_registry() {
    let mut machine = machine();
    install(&mut machine, &facts(), &user()).unwrap();
    machine.in_use.insert(target_path());
    assert_eq!(uninstall(&mut machine, &facts()), Err(Outcome::InUse));
    assert!(!machine.has_key(ids::CLASS_KEY));
    assert!(!machine.has_key(ids::SETTINGS_KEY));
    assert!(machine.files.contains_key(&target_path()));
    assert!(machine.dirs.contains(&install_dir(&program_files())));
}

#[test]
fn an_uninstall_of_nothing_succeeds() {
    let mut machine = FakeMachine::default();
    assert_eq!(uninstall(&mut machine, &facts()), Ok(()));
    let no_32_bit = Facts {
        process_is_64_bit: false,
        ..facts()
    };
    assert_eq!(
        uninstall(&mut machine, &no_32_bit),
        Err(Outcome::Unsupported)
    );
}

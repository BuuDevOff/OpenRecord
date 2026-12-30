//! The lowered token read back, whoever runs the tests, and a program
//! started with one made from an administrator's.

use std::ffi::OsString;
use std::io::Read;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use ::windows::Win32::Security::{
    AclSizeInformation, EqualSid, GetAce, GetAclInformation, GetSidSubAuthority, TokenGroups,
    TokenPrivileges, ACCESS_ALLOWED_ACE, ACL_SIZE_INFORMATION, TOKEN_GROUPS,
};
use ::windows::Win32::System::SystemServices::{
    ACCESS_ALLOWED_ACE_TYPE, SECURITY_MANDATORY_LOW_RID, SE_GROUP_ENABLED,
    SE_GROUP_USE_FOR_DENY_ONLY,
};
use openrecord_application::ports::plugin_process::{PluginLaunch, ProcessLimits};

use super::super::win32;
use super::*;

/// How a process ends that the system could not finish starting.
const STATUS_DLL_INIT_FAILED: u32 = 0xC000_0142;

/// What a token says of `class`: 8-byte words, so that it is aligned.
fn query(token: &OwnedHandle, class: TOKEN_INFORMATION_CLASS) -> Vec<u64> {
    let mut words = vec![0_u64; 1024];
    let bytes = u32::try_from(words.len() * 8).unwrap();
    let mut size = 0;
    // SAFETY: the token is open; the buffer is aligned and its size is
    // given.
    unsafe {
        GetTokenInformation(
            raw(token),
            class,
            Some(words.as_mut_ptr().cast::<c_void>()),
            bytes,
            &raw mut size,
        )
    }
    .unwrap();
    words
}

/// Whether two valid identifiers are the same.
fn same(a: PSID, b: PSID) -> bool {
    // SAFETY: the callers pass identifiers from live buffers.
    unsafe { EqualSid(a, b) }.is_ok()
}

/// Make what a process of `token` creates open to the Administrators group
/// and the system alone, as an administrator with full rights has it.
/// Asks for no right.
fn as_an_administrators(token: &OwnedHandle) {
    let mut list = [0_u32; 64];
    let acl = list.as_mut_ptr().cast::<ACL>();
    let mut administrators = well_known(WinBuiltinAdministratorsSid).unwrap();
    let mut system = well_known(WinLocalSystemSid).unwrap();
    // SAFETY: `acl` points to 256 zeroed, aligned bytes, and what the
    // structure points to outlives the calls.
    unsafe {
        InitializeAcl(acl, 256, ACL_REVISION).unwrap();
        for sid in [&mut administrators, &mut system] {
            AddAccessAllowedAce(acl, ACL_REVISION, GENERIC_ALL.0, pointer(sid)).unwrap();
        }
        let access = TOKEN_DEFAULT_DACL { DefaultDacl: acl };
        set(token, TokenDefaultDacl, &access).unwrap();
    }
}

/// A copy of this process's token, [`as_an_administrators`].
fn an_administrators() -> OwnedHandle {
    let mut own = HANDLE::default();
    let access = TOKEN_DUPLICATE | TOKEN_ASSIGN_PRIMARY | TOKEN_QUERY | TOKEN_ADJUST_DEFAULT;
    // SAFETY: the pseudo handle needs no closing; the out-pointer is valid.
    unsafe { OpenProcessToken(GetCurrentProcess(), access, &raw mut own) }.unwrap();
    // SAFETY: the call succeeded: the handle is open and ours.
    let own = unsafe { OwnedHandle::from_raw_handle(own.0) };
    // A copy, so that this process keeps its own.
    let mut copy = HANDLE::default();
    // SAFETY: the token is open for duplication; nothing is taken out.
    unsafe {
        CreateRestrictedToken(
            raw(&own),
            ::windows::Win32::Security::CREATE_RESTRICTED_TOKEN_FLAGS(0),
            None,
            None,
            None,
            &raw mut copy,
        )
    }
    .unwrap();
    // SAFETY: the call succeeded: the handle is open and ours.
    let copy = unsafe { OwnedHandle::from_raw_handle(copy.0) };
    as_an_administrators(&copy);
    copy
}

/// The entries of the default access list of `token`: whether each allows,
/// its rights, and whether it names the user or the system.
fn default_access(token: &OwnedHandle) -> Vec<(bool, u32, &'static str)> {
    let words = query(token, TokenDefaultDacl);
    let user = query(token, TokenUser);
    let mut system = well_known(WinLocalSystemSid).unwrap();
    let mut size = ACL_SIZE_INFORMATION::default();
    // SAFETY: the buffers start with the structures of their classes and
    // outlive what is read from them; the list is one the system wrote, and
    // its entries are read up to the number it holds.
    unsafe {
        let user = (*user.as_ptr().cast::<TOKEN_USER>()).User.Sid;
        let acl = (*words.as_ptr().cast::<TOKEN_DEFAULT_DACL>()).DefaultDacl;
        assert!(!acl.is_null(), "no list: open to everybody");
        GetAclInformation(
            acl,
            (&raw mut size).cast::<c_void>(),
            byte_size::<ACL_SIZE_INFORMATION>().unwrap(),
            AclSizeInformation,
        )
        .unwrap();
        (0..size.AceCount)
            .map(|index| {
                let mut entry = std::ptr::null_mut();
                GetAce(acl, index, &raw mut entry).unwrap();
                let entry = entry.cast::<ACCESS_ALLOWED_ACE>();
                let sid = PSID((&raw mut (*entry).SidStart).cast::<c_void>());
                let who = if same(sid, user) {
                    "user"
                } else if same(sid, pointer(&mut system)) {
                    "system"
                } else {
                    "somebody else"
                };
                let allows = u32::from((*entry).Header.AceType) == ACCESS_ALLOWED_ACE_TYPE;
                (allows, (*entry).Mask, who)
            })
            .collect()
    }
}

#[test]
fn what_a_plugin_makes_is_open_to_the_user_and_the_system_alone() {
    let wanted = [
        (true, GENERIC_ALL.0, "user"),
        (true, GENERIC_ALL.0, "system"),
    ];
    assert_eq!(default_access(&lowered_token().unwrap()), wanted);
    // Whatever the token it is made from says.
    let administrators = an_administrators();
    assert_ne!(default_access(&administrators), wanted);
    let lowered = lowered(&administrators).unwrap();
    assert_eq!(default_access(&lowered), wanted);
    let (owner, user) = (query(&lowered, TokenOwner), query(&lowered, TokenUser));
    // SAFETY: the buffers start with the structures of their classes.
    let (owner, user) = unsafe {
        (
            (*owner.as_ptr().cast::<TOKEN_OWNER>()).Owner,
            (*user.as_ptr().cast::<TOKEN_USER>()).User.Sid,
        )
    };
    assert!(same(owner, user), "it does not belong to the user");
}

#[test]
fn the_lowered_token_keeps_one_privilege_no_administrator_and_low_integrity() {
    for token in [
        lowered_token().unwrap(),
        lowered(&an_administrators()).unwrap(),
    ] {
        let privileges = query(&token, TokenPrivileges);
        // The count comes first, in 4 bytes.
        assert_eq!(privileges[0] & 0xFFFF_FFFF, 1);

        let mut administrators = well_known(WinBuiltinAdministratorsSid).unwrap();
        let groups = query(&token, TokenGroups);
        // SAFETY: the buffer starts with a `TOKEN_GROUPS`, followed by the
        // groups it counts.
        let groups = unsafe {
            let groups = groups.as_ptr().cast::<TOKEN_GROUPS>();
            std::slice::from_raw_parts(
                (&raw const (*groups).Groups).cast::<SID_AND_ATTRIBUTES>(),
                (*groups).GroupCount as usize,
            )
            .to_vec()
        };
        for group in groups {
            let attributes = group.Attributes.cast_signed();
            // SAFETY: the identifiers lie in the buffer queried above, which
            // is dropped at the end of this turn of the outer loop.
            if same(group.Sid, pointer(&mut administrators)) {
                assert_eq!(attributes & SE_GROUP_ENABLED, 0);
                assert_ne!(attributes & SE_GROUP_USE_FOR_DENY_ONLY, 0);
            }
        }

        let label = query(&token, TokenIntegrityLevel);
        // SAFETY: the buffer starts with a `TOKEN_MANDATORY_LABEL`, whose
        // identifier has one part, the level.
        let level = unsafe {
            let label = &*label.as_ptr().cast::<TOKEN_MANDATORY_LABEL>();
            *GetSidSubAuthority(label.Label.Sid, 0)
        };
        assert_eq!(level, SECURITY_MANDATORY_LOW_RID.cast_unsigned());
    }
}

/// Start a program with `token`: what it wrote and the code it ended with.
fn run(token: &OwnedHandle) -> (String, u32) {
    let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
    let folder = std::env::temp_dir().join(format!("openrecord-rights-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let args = ["/d", "/c", "echo started"].map(OsString::from);
    let launch = PluginLaunch {
        in_time: false,
        program: &system.join("cmd.exe"),
        args: &args,
        working_dir: &folder,
        limits: ProcessLimits {
            memory_bytes: 64 * 1024 * 1024,
            processor_percent: 50,
        },
    };
    let mut pipes = win32::launch_as(&launch, token).unwrap();
    let mut said = String::new();
    pipes.output.read_to_string(&mut said).unwrap();
    // The pipe closes just before the process ends.
    let deadline = Instant::now() + Duration::from_secs(30);
    let code = loop {
        if let Some(code) = pipes.child.exit_code() {
            break code;
        }
        assert!(Instant::now() < deadline, "it never ended: {said:?}");
        std::thread::sleep(Duration::from_millis(5));
    };
    drop(pipes);
    let _ = std::fs::remove_dir_all(&folder);
    (said.trim_end().to_owned(), code)
}

/// What a plugin met when a full administrator ran Open Record, and what
/// the lowered token's own access list changes.
#[test]
fn a_program_runs_once_its_token_opens_its_own_objects_to_it() {
    // The control. Windows starts such a process only from this process's
    // own token, so the administrator's list is put on the lowered one.
    let token = lowered_token().unwrap();
    as_an_administrators(&token);
    let (said, code) = run(&token);
    assert_eq!(said, "");
    assert_eq!(code, STATUS_DLL_INIT_FAILED, "ended {code:#010x}");

    open_to_the_user_and_the_system(&token).unwrap();
    let (said, code) = run(&token);
    assert_eq!((said.as_str(), code), ("started", 0), "ended {code:#010x}");
}

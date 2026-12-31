//! Processes that really die, and what they leave (ADR-0470).
//!
//! Each test starts this test program again as a child that sets itself
//! up as Open Record does (run file, end of the log on the disk, handlers
//! of native crashes), says what it is doing and then dies in one way.
//! The parent reads what was left, as the next start would.

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use openrecord_application::services::breadcrumbs::{self, Breadcrumb};
use openrecord_domain::audio_routing::InputKind;
use openrecord_telemetry::last_runs::{self, SystemRecord};
use openrecord_telemetry::run_file::{RunFolder, RUNS_DIR};
use openrecord_telemetry::{native_crash, CrashKind, CrashLogFolder, KeptCrash, RecentLog};
use tracing_subscriber::fmt::MakeWriter as _;

const HOW: &str = "OPENRECORD_TEST_DIES_BY";
const WHERE: &str = "OPENRECORD_TEST_DIES_IN";
const THREAD: &str = "the thread that dies";
const DOING: &str = "adding-audio-input application-sound";
const LINE: &str = "2026-12-31T08:00:00Z  INFO openrecord_audio: the line before\n";

fn now_ms() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    u64::try_from(now.as_millis()).unwrap()
}

/// The child: never returns when it was asked to die.
#[test]
fn the_child_dies_as_asked() {
    let (Ok(how), Ok(dir)) = (std::env::var(HOW), std::env::var(WHERE)) else {
        return;
    };
    let dir = PathBuf::from(dir);
    quiet(matches!(how.as_str(), "abort" | "failed allocation"));
    let run = RunFolder::new(dir.join(RUNS_DIR))
        .begin("9.9.9-test", now_ms(), std::process::id())
        .unwrap();
    let recent = RecentLog::default();
    recent.keep_on_disk(run.tail().unwrap());
    let _ = recent.make_writer().write(LINE.as_bytes());
    assert!(native_crash::install(
        &dir.join("crash-logs"),
        "9.9.9-test",
        std::process::id()
    ));
    let doing = Breadcrumb::adding_audio_input(&InputKind::Application {
        executable: "Private Game.exe".into(),
    });
    breadcrumbs::leave(doing);
    run.doing(doing);
    if how == "close" {
        run.close();
        std::process::exit(0);
    }
    let thread = std::thread::Builder::new()
        .name(THREAD.into())
        .spawn(move || die(&how))
        .unwrap();
    let _ = thread.join();
    unreachable!("the child was meant to die");
}

/// No window of the system about the crash of a test. With `recorded`,
/// Windows still writes its own record of the crash, which a process that
/// inherited the silent mode of a build tool does not get.
fn quiet(recorded: bool) {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn SetErrorMode(mode: u32) -> u32;
            fn WerSetFlags(flags: u32) -> i32;
        }
        // SAFETY: both set a mode of this process. SEM_FAILCRITICALERRORS
        // and SEM_NOGPFAULTERRORBOX, or WER_FAULT_REPORTING_NO_UI.
        unsafe {
            if recorded {
                WerSetFlags(0x20);
                SetErrorMode(0x0001);
            } else {
                SetErrorMode(0x0001 | 0x0002);
            }
        }
    }
    #[cfg(not(windows))]
    let _ = recorded;
}

fn die(how: &str) {
    match how {
        "null write" => write_to_nothing(),
        "stack overflow" => {
            std::hint::black_box(deeper(1));
        }
        "heap corruption" => free_twice(),
        "abort" => std::process::abort(),
        "failed allocation" => {
            std::alloc::handle_alloc_error(std::alloc::Layout::new::<[u8; 64]>())
        }
        _ => std::thread::sleep(Duration::from_secs(600)),
    }
}

/// A write to the address zero, which no check of a debug build sees.
fn write_to_nothing() {
    let nothing = std::hint::black_box(0_usize);
    // SAFETY: none; the fault is the test.
    unsafe {
        #[cfg(target_arch = "x86_64")]
        std::arch::asm!("mov qword ptr [{0}], 1", in(reg) nothing);
        #[cfg(target_arch = "aarch64")]
        std::arch::asm!("str {1}, [{0}]", in(reg) nothing, in(reg) 1_u64);
    }
}

#[allow(unconditional_recursion)]
fn deeper(depth: u64) -> u64 {
    let room = std::hint::black_box([depth; 64]);
    deeper(depth + 1) + room[0]
}

/// The fault that ended Open Record: one block of the process's heap
/// freed twice.
fn free_twice() {
    #[cfg(windows)]
    {
        use std::ffi::c_void;
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetProcessHeap() -> *mut c_void;
            fn HeapAlloc(heap: *mut c_void, flags: u32, bytes: usize) -> *mut c_void;
            fn HeapFree(heap: *mut c_void, flags: u32, block: *mut c_void) -> i32;
        }
        // SAFETY: none; the fault is the test.
        unsafe {
            let heap = GetProcessHeap();
            for _ in 0..64 {
                let block = std::hint::black_box(HeapAlloc(heap, 0, 12));
                HeapFree(heap, 0, block);
                HeapFree(heap, 0, block);
            }
        }
    }
    std::process::abort();
}

struct Died {
    dir: PathBuf,
    pid: u32,
    status: ExitStatus,
}

impl Died {
    fn crashes(&self) -> CrashLogFolder {
        CrashLogFolder::new(self.dir.join("crash-logs"))
    }

    fn runs(&self) -> RunFolder {
        RunFolder::new(self.dir.join(RUNS_DIR))
    }

    /// What the next start makes of it: how many runs it finds ended
    /// without closing, and the crash logs then kept.
    fn next_start(&self, system: &dyn Fn() -> Option<SystemRecord>) -> (usize, Vec<KeptCrash>) {
        let unclosed =
            last_runs::keep(&self.runs(), &self.crashes(), None, now_ms(), &|_| system());
        (unclosed, self.crashes().since(0))
    }

    fn text(&self) -> String {
        let logs = self.crashes().logs().unwrap();
        logs.iter()
            .map(|log| fs::read_to_string(log).unwrap())
            .collect()
    }
}

impl Drop for Died {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn child(how: &str) -> (Child, PathBuf) {
    let dir = std::env::temp_dir().join(format!(
        "openrecord-native-crash-{}-{}",
        how.replace(' ', "-"),
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["the_child_dies_as_asked", "--exact", "--nocapture"])
        .env(HOW, how)
        .env(WHERE, &dir)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    (child, dir)
}

fn dies_by(how: &str) -> Died {
    let (mut child, dir) = child(how);
    let pid = child.id();
    let status = child.wait().unwrap();
    Died { dir, pid, status }
}

/// What a crash log of a handler holds, whatever the fault.
fn check_native(died: &Died, kept: &KeptCrash) {
    assert_eq!(kept.kind, CrashKind::Native);
    assert_eq!(kept.version, "9.9.9-test");
    assert_eq!(
        kept.doing.map(|doing| doing.to_string()).as_deref(),
        Some(DOING)
    );
    assert_eq!(kept.log, LINE.trim_end());
    let text = died.text();
    // Linux keeps fifteen bytes of a thread's name.
    assert!(
        text.contains(&format!("\nthread: {}", &THREAD[..15])),
        "{text}"
    );
    // File names and offsets: no folder, so no name of a user.
    assert!(!text.contains('\\') && !text.contains('/'), "{text}");
    let exe = std::env::current_exe().unwrap();
    let exe = exe.file_name().unwrap().to_str().unwrap();
    let frames: Vec<&str> = kept.backtrace.lines().collect();
    // Only Windows lists the callers.
    assert!(frames.len() >= if cfg!(windows) { 2 } else { 1 }, "{text}");
    assert_eq!(frames[0], format!("0: {}", kept.location));
    for frame in &frames {
        let (_, place) = frame.split_once(": ").unwrap();
        let known = place
            .split_once("+0x")
            .is_some_and(|(_, offset)| u64::from_str_radix(offset, 16).is_ok());
        assert!(known || place == "(unknown module)", "{text}");
    }
    assert!(
        frames
            .iter()
            .any(|frame| frame.contains(&format!(" {exe}+0x"))),
        "this program is among the frames: {text}"
    );
    // The run file and the end of the log are gone: told of once.
    assert_eq!(died.runs().left(None), Vec::new());
    let _ = died.pid;
}

#[test]
fn a_write_to_a_null_address_leaves_a_crash_log() {
    let died = dies_by("null write");
    assert!(!died.status.success());
    let (unclosed, kept) = died.next_start(&|| None);
    assert_eq!((unclosed, kept.len()), (0, 1), "{}", died.text());
    check_native(&died, &kept[0]);
    #[cfg(windows)]
    {
        // Windows went on as before: the process ended with the code.
        assert_eq!(died.status.code(), Some(0xC000_0005_u32.cast_signed()));
        assert!(
            kept[0].message.starts_with(
                "native crash: exception 0xc0000005 (access violation, write at 0x0) in "
            ),
            "{}",
            kept[0].message
        );
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt as _;
        assert_eq!(died.status.signal(), Some(11));
        assert!(
            kept[0]
                .message
                .starts_with("native crash: signal 11 (SIGSEGV"),
            "{}",
            kept[0].message
        );
    }
}

#[test]
fn a_stack_overflow_leaves_a_crash_log() {
    let died = dies_by("stack overflow");
    assert!(!died.status.success());
    let (unclosed, kept) = died.next_start(&|| None);
    assert_eq!((unclosed, kept.len()), (0, 1), "{}", died.text());
    check_native(&died, &kept[0]);
    #[cfg(windows)]
    assert!(
        kept[0]
            .message
            .starts_with("native crash: exception 0xc00000fd (stack overflow) in "),
        "{}",
        kept[0].message
    );
}

#[cfg(windows)]
#[test]
fn a_block_freed_twice_leaves_a_crash_log() {
    let died = dies_by("heap corruption");
    assert_eq!(died.status.code(), Some(0xC000_0374_u32.cast_signed()));
    let (unclosed, kept) = died.next_start(&|| None);
    assert_eq!((unclosed, kept.len()), (0, 1), "{}", died.text());
    check_native(&died, &kept[0]);
    assert!(
        kept[0]
            .message
            .starts_with("native crash: exception 0xc0000374 (heap corruption) in ntdll.dll+0x"),
        "{}",
        kept[0].message
    );
}

/// What a run that no handler saw leaves: its run file, which the next
/// start turns into one crash log.
fn check_unclosed(died: &Died, system: &dyn Fn() -> Option<SystemRecord>) -> KeptCrash {
    assert_eq!(died.crashes().logs().unwrap(), Vec::<PathBuf>::new());
    let (unclosed, mut kept) = died.next_start(system);
    assert_eq!((unclosed, kept.len()), (1, 1), "{}", died.text());
    let kept = kept.pop().unwrap();
    assert_eq!(kept.kind, CrashKind::Unclosed);
    assert_eq!(kept.version, "9.9.9-test");
    assert_eq!(kept.log, LINE.trim_end());
    assert!(
        kept.message
            .starts_with(&format!("the run ended without closing: {DOING}")),
        "{}",
        kept.message
    );
    assert!(kept.backtrace.starts_with("last sign of life after "));
    let text = died.text();
    assert!(!text.contains("Private") && !text.contains(":\\"), "{text}");
    assert_eq!(died.next_start(&|| None).0, 0);
    kept
}

#[test]
fn a_killed_run_is_found_by_the_next_start() {
    let (mut child, dir) = child("sleep");
    let runs = RunFolder::new(dir.join(RUNS_DIR));
    // Once it said what it does, it sleeps.
    let said = |runs: &RunFolder| {
        let left = runs.left(None);
        left.first()
            .and_then(|run| run.doing)
            .is_some_and(|doing| doing.to_string() == DOING)
    };
    for _ in 0..600 {
        if said(&runs) {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(said(&runs), "the child never began");
    let pid = child.id();
    child.kill().unwrap();
    let status = child.wait().unwrap();
    let died = Died { dir, pid, status };
    let kept = check_unclosed(&died, &|| None);
    assert_eq!(
        kept.message,
        format!("the run ended without closing: {DOING}")
    );
}

/// On Windows an abort and a failed allocation are a fail fast, which
/// calls no handler of the process. Elsewhere they are a signal.
#[test]
fn an_abort_and_a_failed_allocation_are_told_of() {
    for how in ["abort", "failed allocation"] {
        let died = dies_by(how);
        assert!(!died.status.success());
        #[cfg(windows)]
        {
            assert_eq!(died.status.code(), Some(0xC000_0409_u32.cast_signed()));
            // What Windows wrote of it, when it wrote and lets it be read.
            let record = || {
                let left = died.runs().left(None);
                (0..20).find_map(|_| {
                    let found = SystemRecord::of_run(left.first()?);
                    if found.is_none() {
                        std::thread::sleep(Duration::from_millis(250));
                    }
                    found
                })
            };
            let record = record();
            println!("{how}: Windows recorded {record:?}");
            let kept = check_unclosed(&died, &|| record.clone());
            if let Some(record) = record {
                assert_eq!(record.code, Some(0xC000_0409));
                assert!(!record.module.contains('\\'));
                assert_eq!(
                    kept.message,
                    format!("the run ended without closing: {DOING} (fail fast)")
                );
                assert!(kept.location.contains("+0x"), "{}", kept.location);
            }
        }
        #[cfg(unix)]
        {
            let (unclosed, kept) = died.next_start(&|| None);
            assert_eq!((unclosed, kept.len()), (0, 1), "{}", died.text());
            assert_eq!(kept[0].kind, CrashKind::Native);
            assert!(
                kept[0]
                    .message
                    .starts_with("native crash: signal 6 (SIGABRT"),
                "{}",
                kept[0].message
            );
        }
    }
}

#[test]
fn a_run_that_closes_leaves_nothing() {
    let died = dies_by("close");
    assert!(died.status.success());
    assert_eq!(died.next_start(&|| None), (0, Vec::new()));
    assert!(!Path::new(&died.dir.join(RUNS_DIR))
        .read_dir()
        .unwrap()
        .any(|_| true));
}

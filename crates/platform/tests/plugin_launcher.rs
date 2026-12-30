//! The system's plugin launcher with real processes (ADR-0269): the job
//! a plugin runs in and its limits, a plugin stopped and reported past its
//! memory limit, and a plugin ended when the process that started it is
//! killed. The stand-in plugin is `src/bin/plugin_probe.rs`.

#![cfg(windows)]
#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use openrecord_application::ports::plugin_process::{
    LimitHit, PluginChild, PluginLaunch, PluginLauncher, PluginPipes, ProcessLimits,
};
use openrecord_platform::SystemPluginLauncher;
use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};

const PROBE: &str = env!("CARGO_BIN_EXE_openrecord-plugin-probe");

/// How long a test waits for something before it fails.
const PATIENCE: Duration = Duration::from_secs(30);

const MIB: u64 = 1024 * 1024;

/// The job's limit flags: kill on close, process memory, job memory and
/// die on unhandled exception.
const LIMIT_FLAGS: u32 = 0x2000 | 0x100 | 0x200 | 0x400;

/// The processor rate's control flags: enabled, hard cap.
const RATE_FLAGS: u32 = 0x1 | 0x4;

/// A working folder of the test's own, named `name`.
fn folder(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

fn launch(mode: &str, folder: &Path, limits: ProcessLimits) -> PluginPipes {
    launch_with(&[OsString::from(mode)], folder, limits)
}

fn launch_with(args: &[OsString], folder: &Path, limits: ProcessLimits) -> PluginPipes {
    let program = PathBuf::from(PROBE);
    SystemPluginLauncher
        .launch(&PluginLaunch {
            in_time: false,
            program: &program,
            args,
            working_dir: folder,
            limits,
        })
        .unwrap_or_else(|error| panic!("the launcher refused the probe: {error}"))
}

/// How the process of `child` ended, for a failure's message: a plugin the
/// system could not finish starting says why in its exit code alone.
fn how_it_ended(child: &mut dyn PluginChild) -> String {
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(5) {
        if let Some(code) = child.exit_code() {
            return format!("the probe ended with {code:#010x}");
        }
        thread::sleep(Duration::from_millis(5));
    }
    "the probe still runs".to_owned()
}

/// The first line the probe of `child` writes on `output`; fails with how
/// the probe ended when it wrote none.
fn first_line_of(
    child: &mut dyn PluginChild,
    output: Box<dyn Read + Send>,
) -> (String, mpsc::Receiver<usize>) {
    let (line, end) = first_line(output);
    assert!(!line.is_empty(), "no line: {}", how_it_ended(child));
    (line, end)
}

/// The first line `output` gives, waiting at most [`PATIENCE`].
fn first_line(output: Box<dyn Read + Send>) -> (String, mpsc::Receiver<usize>) {
    let (lines, line) = mpsc::channel();
    let (ends, end) = mpsc::channel();
    thread::spawn(move || {
        let mut reader = BufReader::new(output);
        let mut text = String::new();
        let _ = reader.read_line(&mut text);
        let _ = lines.send(text);
        // Then the bytes until the pipe closes.
        let mut rest = Vec::new();
        let read = reader.read_to_end(&mut rest).unwrap_or(0);
        let _ = ends.send(read);
    });
    let text = line.recv_timeout(PATIENCE).expect("no line from the probe");
    (text.trim_end().to_owned(), end)
}

fn field(line: &str, name: &str) -> u64 {
    let mut words = line.split(' ');
    while let Some(word) = words.next() {
        if word == name {
            return words.next().unwrap().parse().unwrap();
        }
    }
    panic!("no {name} in {line:?}");
}

#[test]
fn a_plugin_runs_in_a_job_with_its_limits_an_empty_environment_and_its_folder() {
    let limits = ProcessLimits {
        memory_bytes: 48 * MIB,
        processor_percent: 25,
    };
    let PluginPipes {
        input,
        output,
        mut child,
    } = launch("job", &folder("probe-job"), limits);
    let (line, end) = first_line_of(child.as_mut(), output);

    assert_eq!(field(&line, "memory"), 48 * MIB, "{line}");
    assert_eq!(field(&line, "job"), 48 * MIB, "{line}");
    let flags = u32::try_from(field(&line, "flags")).unwrap();
    assert_eq!(flags & LIMIT_FLAGS, LIMIT_FLAGS, "{line}");
    let words: Vec<&str> = line.split(' ').collect();
    let cpu = words.iter().position(|word| *word == "cpu").unwrap();
    let rate_flags: u32 = words[cpu + 1].parse().unwrap();
    let rate: u32 = words[cpu + 2].parse().unwrap();
    assert_eq!(rate_flags & RATE_FLAGS, RATE_FLAGS, "{line}");
    assert_eq!(rate, 2_500, "25 % in hundredths: {line}");
    assert_eq!(field(&line, "env"), 0, "{line}");
    assert!(line.ends_with("folder probe-job"), "{line}");
    assert_eq!(child.limit_hit(), None);

    // Closing its input ends it.
    drop(input);
    end.recv_timeout(PATIENCE).expect("the probe did not end");
    child.kill();
    assert_eq!(child.limit_hit(), None);
}

#[test]
fn a_plugin_writes_in_its_own_folder_only_and_holds_no_privilege() {
    let limits = ProcessLimits {
        memory_bytes: 48 * MIB,
        processor_percent: 25,
    };
    // A fresh folder, so the file is one the plugin made.
    let own = folder("probe-write");
    std::fs::remove_dir_all(&own).unwrap();
    std::fs::create_dir_all(&own).unwrap();
    let user = folder("probe-write-user");
    let kept = user.join("settings.json");
    std::fs::write(&kept, b"the user's").unwrap();

    let PluginPipes {
        input,
        output,
        mut child,
    } = launch_with(
        &[OsString::from("write"), kept.clone().into()],
        &own,
        limits,
    );
    let (line, end) = first_line_of(child.as_mut(), output);
    // The one privilege left passes through folders; every process has it.
    assert_eq!(line, "inside yes outside no privileges 1");
    assert_eq!(std::fs::read(own.join("written")).unwrap(), b"probe");
    assert_eq!(std::fs::read(&kept).unwrap(), b"the user's");
    drop(input);
    end.recv_timeout(PATIENCE).expect("the probe did not end");
    child.kill();
}

#[test]
fn a_plugin_refused_memory_past_its_limit_is_reported_and_stopped() {
    let limits = ProcessLimits {
        memory_bytes: 64 * MIB,
        processor_percent: 50,
    };
    let PluginPipes {
        input,
        output,
        mut child,
    } = launch("hog", &folder("probe-hog"), limits);
    let (line, end) = first_line_of(child.as_mut(), output);

    // The probe was refused before 64 MiB and lives on, waiting.
    let held = field(&line, "refused");
    assert!(held <= 64 * MIB, "{line}");
    let started = Instant::now();
    while child.limit_hit().is_none() {
        assert!(started.elapsed() < PATIENCE, "no limit hit reported");
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(child.limit_hit(), Some(LimitHit::Memory));
    assert!(
        end.try_recv().is_err(),
        "the probe ended on its own: it should wait"
    );

    // The host stops it: its pipe closes though its input is still open.
    child.kill();
    end.recv_timeout(PATIENCE)
        .expect("the probe was not stopped");
    assert_eq!(child.limit_hit(), Some(LimitHit::Memory));
    drop(input);
}

#[test]
fn a_plugin_that_aborts_past_its_limit_is_reported_once_it_ended() {
    let limits = ProcessLimits {
        memory_bytes: 64 * MIB,
        processor_percent: 50,
    };
    let PluginPipes {
        input,
        output,
        mut child,
    } = launch("hog-abort", &folder("probe-abort"), limits);
    let mut output = output;
    let mut rest = Vec::new();
    let (ends, end) = mpsc::channel();
    thread::spawn(move || {
        let _ = ends.send(output.read_to_end(&mut rest).unwrap_or(0));
    });
    end.recv_timeout(PATIENCE)
        .expect("the probe did not end past its limit");
    let ended = how_it_ended(child.as_mut());
    child.kill();
    assert_eq!(child.limit_hit(), Some(LimitHit::Memory), "{ended}");
    drop(input);
}

#[test]
fn a_plugin_ends_when_the_process_that_started_it_is_killed() {
    // The harness host starts the probe in `linger` mode, which sleeps two
    // minutes without reading: only the job can end it sooner.
    let mut host = Command::new(PROBE)
        .arg("host")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let (line, _end) = first_line(Box::new(host.stdout.take().unwrap()));
    let pid = u32::try_from(field(&line, "pid")).unwrap();

    // SAFETY: a plain call; the handle, if any, is closed below.
    let plugin =
        unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) }.expect("the plugin is not running");
    // SAFETY: the handle is open.
    let before = unsafe { WaitForSingleObject(plugin, 0) };
    assert_ne!(before, WAIT_OBJECT_0, "the plugin ended before its host");

    // As a crash would: no drop, no clean-up in the host.
    host.kill().unwrap();
    host.wait().unwrap();

    let patience = u32::try_from(PATIENCE.as_millis()).unwrap();
    // SAFETY: the handle is open.
    let after = unsafe { WaitForSingleObject(plugin, patience) };
    // SAFETY: the handle is open and closed once.
    unsafe { CloseHandle(plugin) }.unwrap();
    assert_eq!(after, WAIT_OBJECT_0, "the plugin outlived its host");
}

#[test]
fn a_plugin_whose_limit_is_too_small_to_start_ends_at_once_over_its_limit() {
    // 64 KiB, the least a manifest may ask: less than a process needs to
    // start. It ends before it writes anything, and the reason is told.
    let limits = ProcessLimits {
        memory_bytes: 64 * 1024,
        processor_percent: 50,
    };
    let PluginPipes {
        input,
        mut output,
        mut child,
    } = launch("job", &folder("probe-tiny"), limits);
    let (ends, end) = mpsc::channel();
    thread::spawn(move || {
        let mut rest = Vec::new();
        let read = output.read_to_end(&mut rest).map(|_| rest);
        let _ = ends.send(read);
    });
    let written = end
        .recv_timeout(PATIENCE)
        .expect("the probe did not end")
        .unwrap();
    assert!(written.is_empty(), "the probe started: {written:?}");
    child.kill();
    assert_eq!(child.limit_hit(), Some(LimitHit::Memory));
    drop(input);
}

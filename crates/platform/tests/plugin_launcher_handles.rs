//! A plugin process inherits its two pipes and nothing else (ADR-0269).
//!
//! The test makes the write end of a pipe inheritable, as a library might,
//! starts a process, and closes its own copy: the read end sees the end of
//! the pipe at once only if the process did not inherit a copy. A process
//! started by the standard library, which hands over every inheritable
//! handle, shows the test can see an inherited one.
//!
//! A separate test binary, with one test: no other process started here
//! may inherit the pipe.

#![cfg(windows)]
#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::ffi::OsString;
use std::io::{self, Read};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use openrecord_application::ports::plugin_process::{PluginLaunch, PluginLauncher, ProcessLimits};
use openrecord_platform::SystemPluginLauncher;
use windows::Win32::Foundation::{SetHandleInformation, HANDLE, HANDLE_FLAG_INHERIT};

const PROBE: &str = env!("CARGO_BIN_EXE_openrecord-plugin-probe");

/// How long the test waits for the end of the pipe before it fails.
const PATIENCE: Duration = Duration::from_secs(30);

/// How long the end must not come while a process holds a copy.
const HELD: Duration = Duration::from_millis(500);

/// A pipe whose write end is inheritable, and a channel that says when its
/// read end sees the end of the pipe.
fn inheritable_pipe() -> (io::PipeWriter, mpsc::Receiver<()>) {
    let (mut reader, writer) = io::pipe().unwrap();
    // SAFETY: the handle is open for the call.
    unsafe {
        SetHandleInformation(
            HANDLE(writer.as_raw_handle()),
            HANDLE_FLAG_INHERIT.0,
            HANDLE_FLAG_INHERIT,
        )
    }
    .unwrap();
    let (ends, end) = mpsc::channel();
    thread::spawn(move || {
        let mut rest = Vec::new();
        let _ = reader.read_to_end(&mut rest);
        let _ = ends.send(());
    });
    (writer, end)
}

#[test]
fn a_plugin_inherits_only_its_pipes() {
    // The control: the standard library hands the pipe to its process.
    let (writer, end) = inheritable_pipe();
    let mut inheriting = Command::new(PROBE)
        .arg("linger")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    drop(writer);
    assert!(
        end.recv_timeout(HELD).is_err(),
        "the control process did not inherit the pipe: the test sees nothing"
    );
    inheriting.kill().unwrap();
    inheriting.wait().unwrap();
    end.recv_timeout(PATIENCE)
        .expect("the pipe did not end with its holder");

    // The plugin launcher does not.
    let (writer, end) = inheritable_pipe();
    let program = PathBuf::from(PROBE);
    let args = [OsString::from("linger")];
    // A folder of its own: the launch opens it to low-integrity programs.
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("probe-handles");
    std::fs::create_dir_all(&folder).unwrap();
    let mut pipes = SystemPluginLauncher
        .launch(&PluginLaunch {
            in_time: false,
            program: &program,
            args: &args,
            working_dir: &folder,
            limits: ProcessLimits {
                memory_bytes: 64 * 1024 * 1024,
                processor_percent: 50,
            },
        })
        .unwrap();
    // The probe is running: it wrote its line.
    let mut first = [0u8; 4];
    if let Err(error) = pipes.output.read_exact(&mut first) {
        // It ends with the reason when the system could not start it.
        thread::sleep(HELD);
        let code = pipes.child.exit_code().map(|code| format!("{code:#010x}"));
        panic!("no line from the probe ({error}); it ended with {code:?}");
    }
    assert_eq!(&first, b"pid ");
    drop(writer);
    end.recv_timeout(PATIENCE)
        .expect("the plugin inherited a handle beyond its pipes");
    pipes.child.kill();
}

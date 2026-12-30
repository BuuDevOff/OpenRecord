//! A stand-in plugin process for the plugin launcher's tests (ADR-0269).
//! Not shipped: the release builds `openrecord-desktop` only.
//!
//! Its first argument picks what it does; it writes one line on its
//! standard output, then waits as the mode says.
//!
//! | Mode | What it does |
//! |---|---|
//! | `job` | writes the limits of the job it runs in, the number of its environment variables and its folder's name, then reads until its input closes |
//! | `hog` | allocates and touches memory 1 MiB at a time, without aborting when refused; writes `refused <bytes held>` (or `unrefused` past 1 GiB), then reads until its input closes |
//! | `hog-abort` | allocates and touches memory 1 MiB at a time, up to 1 GiB; a refusal aborts it, as Rust's allocator does |
//! | `write` | tries to make a file named `written` in its folder, then at the path of its second argument; writes `inside <yes or no> outside <yes or no> privileges <how many>`, then reads until its input closes |
//! | `linger` | writes `pid <its id>`, then sleeps two minutes without reading |
//! | `page` | stands in for a browser source's process (ADR-0313): speaks its protocol and paints a page whose left half is red, whose right half is clear |
//! | `--browser-source-host` | is that process: draws the page with what the system has for it |
//! | `host` | starts itself in `linger` mode through the system's plugin launcher, writes the line its child wrote, or why there is none, then reads until its input closes |

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::process::ExitCode;

fn main() -> ExitCode {
    if let Some(code) = openrecord_platform::browser_source::run_host_step() {
        return ExitCode::from(u8::try_from(code).unwrap_or(u8::MAX));
    }
    let mode = std::env::args().nth(1).unwrap_or_default();
    run(&mode)
}

#[cfg(windows)]
fn run(mode: &str) -> ExitCode {
    use std::io::{self, BufRead, BufReader};
    use std::time::Duration;

    let wait_for_input = || {
        let _ = io::copy(&mut io::stdin().lock(), &mut io::sink());
        ExitCode::SUCCESS
    };
    match mode {
        "job" => {
            println!("{}", windows::job_report());
            wait_for_input()
        }
        "hog" => {
            println!("{}", hog());
            wait_for_input()
        }
        "hog-abort" => {
            hog_abort();
            ExitCode::FAILURE
        }
        "write" => {
            let could_write = |path: &std::path::Path| match std::fs::write(path, b"probe") {
                Ok(()) => "yes",
                Err(_) => "no",
            };
            let outside = std::env::args_os().nth(2).unwrap_or_default();
            println!(
                "inside {} outside {} privileges {}",
                could_write(std::path::Path::new("written")),
                could_write(std::path::Path::new(&outside)),
                windows::privileges(),
            );
            wait_for_input()
        }
        "page" => painted_page(),
        "linger" => {
            println!("pid {}", std::process::id());
            std::thread::sleep(Duration::from_secs(120));
            ExitCode::SUCCESS
        }
        "host" => {
            use openrecord_application::ports::plugin_process::{
                PluginLaunch, PluginLauncher, ProcessLimits,
            };
            use openrecord_platform::SystemPluginLauncher;

            let Ok(program) = std::env::current_exe() else {
                return ExitCode::FAILURE;
            };
            // One of its own: the launch opens it to low-integrity programs.
            let folder = std::env::temp_dir().join("openrecord-plugin-probe");
            if std::fs::create_dir_all(&folder).is_err() {
                return ExitCode::FAILURE;
            }
            let args = ["linger".into()];
            let launched = SystemPluginLauncher.launch(&PluginLaunch {
                in_time: false,
                program: &program,
                args: &args,
                working_dir: &folder,
                limits: ProcessLimits {
                    memory_bytes: 64 * MIB as u64,
                    processor_percent: 50,
                },
            });
            let mut pipes = match launched {
                Ok(pipes) => pipes,
                Err(error) => {
                    println!("the launcher refused the probe: {error}");
                    return ExitCode::FAILURE;
                }
            };
            let mut line = String::new();
            let _ = BufReader::new(&mut pipes.output).read_line(&mut line);
            if line.is_empty() {
                // Its pipe closed: it ended, or is about to.
                std::thread::sleep(Duration::from_millis(500));
                let code = pipes.child.exit_code().map(|code| format!("{code:#010x}"));
                println!("no line from the probe; it ended with {code:?}");
                return ExitCode::FAILURE;
            }
            print!("{line}");
            // Holds the child until killed: its drop would end it, and
            // the test checks the system ends it without one.
            let code = wait_for_input();
            drop(pipes);
            code
        }
        _ => ExitCode::from(2),
    }
}

/// Draw a page that is no page, over the real protocol.
#[cfg(windows)]
fn painted_page() -> ExitCode {
    use std::time::Instant;

    use openrecord_platform::browser_source::host::{serve, PageNews, PageView};

    struct HalfRed {
        width: usize,
        height: usize,
        painted: bool,
    }

    impl PageView for HalfRed {
        fn turn(&mut self, until: Instant, rows: &mut Vec<u8>, news: &mut Vec<PageNews>) -> bool {
            std::thread::sleep(until.saturating_duration_since(Instant::now()));
            if std::mem::replace(&mut self.painted, true) {
                return false;
            }
            let half = self.width / 2;
            let mut line = [0, 0, 255, 255].repeat(half);
            line.extend([0; 4].repeat(self.width - half));
            *rows = line.repeat(self.height);
            news.push(PageNews::Loaded);
            true
        }

        fn reload(&mut self) {
            self.painted = false;
        }
    }

    let served = serve(std::io::stdin(), std::io::stdout().lock(), &mut |opening| {
        Ok(Box::new(HalfRed {
            width: opening.width as usize,
            height: opening.height as usize,
            painted: false,
        }))
    });
    if served.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

#[cfg(not(windows))]
fn run(_mode: &str) -> ExitCode {
    ExitCode::from(2)
}

#[cfg(windows)]
const MIB: usize = 1024 * 1024;

/// Stop asking past this, so a probe run without a limit stays small.
#[cfg(windows)]
const CAP: usize = 1024 * MIB;

/// Allocate and touch 1 MiB blocks until one is refused.
#[cfg(windows)]
fn hog() -> String {
    let mut held: Vec<Vec<u8>> = Vec::new();
    let mut total = 0usize;
    while total < CAP {
        let mut block = Vec::new();
        if block.try_reserve_exact(MIB).is_err() || held.try_reserve(1).is_err() {
            // Free a block, so the line can be written.
            drop(held.pop());
            return format!("refused {total}");
        }
        block.resize(MIB, 1);
        total += MIB;
        held.push(block);
    }
    String::from("unrefused")
}

/// Allocate and touch 1 MiB blocks; a refusal aborts the process.
#[cfg(windows)]
fn hog_abort() {
    let mut held: Vec<Vec<u8>> = Vec::new();
    let mut total = 0usize;
    while total < CAP {
        held.push(vec![1u8; MIB]);
        total += MIB;
    }
    std::hint::black_box(&held);
}

#[cfg(windows)]
mod windows {
    use std::ffi::c_void;
    use std::mem::size_of;

    /// The size of a `T`, as the call takes it: these structures are
    /// small.
    fn byte_size<T>() -> u32 {
        u32::try_from(size_of::<T>()).unwrap_or(u32::MAX)
    }

    use ::windows::Win32::System::JobObjects::{
        JobObjectCpuRateControlInformation, JobObjectExtendedLimitInformation,
        QueryInformationJobObject, JOBOBJECT_CPU_RATE_CONTROL_INFORMATION,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    };

    /// How many privileges this process holds, `None` as `unknown`.
    pub(super) fn privileges() -> String {
        use ::windows::Win32::Foundation::{CloseHandle, HANDLE};
        use ::windows::Win32::Security::{GetTokenInformation, TokenPrivileges, TOKEN_QUERY};
        use ::windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

        let mut token = HANDLE::default();
        // The count, then the privileges: room for far more than exist.
        let mut held = [0_u32; 512];
        let mut size = 0;
        // SAFETY: the pseudo handle needs no closing; the buffer is
        // aligned and its size is given; the token is closed once.
        let read = unsafe {
            OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token).and_then(|()| {
                let read = GetTokenInformation(
                    token,
                    TokenPrivileges,
                    Some(held.as_mut_ptr().cast::<c_void>()),
                    byte_size::<[u32; 512]>(),
                    &raw mut size,
                );
                let _ = CloseHandle(token);
                read
            })
        };
        read.map_or_else(|_| String::from("unknown"), |()| held[0].to_string())
    }

    /// `memory <process limit> job <job limit> flags <limit flags> cpu
    /// <control flags> <rate> env <variables> folder <name>`, or `nojob`.
    pub(super) fn job_report() -> String {
        let mut extended = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        // SAFETY: no job handle names the job of this process; the buffer
        // is the structure the class names, written for its whole size.
        let limits = unsafe {
            QueryInformationJobObject(
                None,
                JobObjectExtendedLimitInformation,
                (&raw mut extended).cast::<c_void>(),
                byte_size::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>(),
                None,
            )
        };
        let mut rate = JOBOBJECT_CPU_RATE_CONTROL_INFORMATION::default();
        // SAFETY: as above, for the processor rate's structure.
        let cpu = unsafe {
            QueryInformationJobObject(
                None,
                JobObjectCpuRateControlInformation,
                (&raw mut rate).cast::<c_void>(),
                byte_size::<JOBOBJECT_CPU_RATE_CONTROL_INFORMATION>(),
                None,
            )
        };
        if limits.is_err() || cpu.is_err() {
            return String::from("nojob");
        }
        // SAFETY: every member of the union is a `u32`; `CpuRate` is the
        // one a hard cap uses.
        let cpu_rate = unsafe { rate.Anonymous.CpuRate };
        let folder = std::env::current_dir()
            .ok()
            .and_then(|folder| {
                folder
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
            })
            .unwrap_or_default();
        format!(
            "memory {} job {} flags {} cpu {} {} env {} folder {}",
            extended.ProcessMemoryLimit,
            extended.JobMemoryLimit,
            extended.BasicLimitInformation.LimitFlags.0,
            rate.ControlFlags.0,
            cpu_rate,
            std::env::vars_os().count(),
            folder,
        )
    }
}

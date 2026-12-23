//! The Instant Delay ring file I/O benchmark (`TASK.md` 17.3b, ADR-0242):
//! cached against unbuffered writes, the writer's own thread against an
//! I/O thread and overlapped writes, and a low I/O priority hint, each
//! measured for block write and read times, the frame times of the writer and of an idle 60 Hz
//! loop, the system file cache, and a competing reader's throughput.
//! Results and method: `docs/benchmarks/delay-ring-io.md`.
//!
//! ```text
//! cargo run --release -p openrecord-tests --example delay_ring_io -- <command>
//!
//!   matrix --folder DIR [options]   every variant, alternating order, each
//!                                   trial in a new process; JSON lines on
//!                                   stdout (or --out FILE), then a table
//!       --variants a,b              default: none,cached,unbuffered,
//!                                   unbuffered+thread,unbuffered+low
//!       --trials N                  default 5
//!   trial --folder DIR --variant V [options]
//!                                   one trial; one JSON line
//!
//!   options: --seconds N (30) --mbps N (100) --ring-mib N (256)
//!            --delay N (10) --compete
//! ```
//!
//! A variant is `none` (no file: the floor), `cached` or `unbuffered`,
//! then `+thread` (an I/O thread writes the blocks) and `+low` (low I/O
//! priority hint on the file), or `+overlapped` (the writer starts
//! overlapped writes and looks at each frame which ended). `matrix` makes its own folder inside DIR
//! and deletes it with every file in it at the end; with `--compete` it
//! first writes a 1 GiB file there for the competing reader. Nothing
//! written names a user, a path or a device.

#![warn(clippy::undocumented_unsafe_blocks)]

mod overlapped;
mod system;
mod workload;

use std::fmt::Write as _;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::Duration;

use serde_json::Value;
use workload::{Aligned, Options, RemoveFile, Variant, BLOCK, COMPETE_BYTES};

const DEFAULT_VARIANTS: &str = "none,cached,unbuffered,unbuffered+thread,unbuffered+low";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("matrix") => matrix(&args[1..]),
        Some("trial") => single(&args[1..]),
        _ => Err("usage: delay_ring_io matrix|trial --folder DIR [options]".to_owned()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

/// The value after `--name`, if given.
fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter()
        .position(|arg| arg == name)
        .and_then(|at| args.get(at + 1))
        .map(String::as_str)
}

fn number(args: &[String], name: &str, default: u64) -> Result<u64, String> {
    flag(args, name).map_or(Ok(default), |value| {
        value
            .parse()
            .map_err(|_| format!("{name} takes a whole number"))
    })
}

fn options(args: &[String], folder: PathBuf) -> Result<Options, String> {
    Ok(Options {
        folder,
        seconds: number(args, "--seconds", 30)?,
        mbps: number(args, "--mbps", 100)?,
        ring_mib: number(args, "--ring-mib", 256)?,
        delay: number(args, "--delay", 10)?,
        compete: args.iter().any(|arg| arg == "--compete"),
    })
}

fn single(args: &[String]) -> Result<(), String> {
    let folder = flag(args, "--folder").ok_or("--folder is needed")?;
    let variant = flag(args, "--variant")
        .and_then(Variant::parse)
        .ok_or("--variant takes none, cached or unbuffered, then +thread, +low or +overlapped")?;
    let options = options(args, PathBuf::from(folder))?;
    let result = workload::trial(variant, &options)?;
    println!("{result}");
    Ok(())
}

/// Deletes the matrix's folder and everything in it when dropped.
struct RemoveFolder(PathBuf);

impl Drop for RemoveFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Write the competing reader's file: 1 GiB of data, around the cache.
fn write_compete(folder: &Path) -> Result<RemoveFile, String> {
    let path = workload::compete_path(folder);
    let file = system::open(&path, true, true)
        .map_err(|error| format!("the competing file: {:?}", error.kind()))?;
    let remove = RemoveFile(path);
    let mut block = Aligned::new(BLOCK);
    block.bytes_mut().fill(0xa5);
    let mut offset = 0;
    while offset < COMPETE_BYTES {
        system::write_all_at(&file, offset, block.bytes())
            .map_err(|error| format!("the competing file: {:?}", error.kind()))?;
        offset += BLOCK as u64;
    }
    Ok(remove)
}

/// How many `rustc` processes run now: other builds on the machine.
fn rustc_processes() -> Option<usize> {
    if !cfg!(windows) {
        return None;
    }
    let output = Command::new("tasklist")
        .args(["/FI", "IMAGENAME eq rustc.exe", "/NH"])
        .output()
        .ok()?;
    Some(
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter(|line| line.starts_with("rustc.exe"))
            .count(),
    )
}

fn matrix(args: &[String]) -> Result<(), String> {
    let parent = flag(args, "--folder").ok_or("--folder is needed")?;
    let folder = Path::new(parent).join(format!("delay-ring-io-{}", std::process::id()));
    fs::create_dir(&folder).map_err(|error| format!("the work folder: {:?}", error.kind()))?;
    let _remove = RemoveFolder(folder.clone());
    let options = options(args, folder.clone())?;
    let trials = number(args, "--trials", 5)?;
    let variants: Vec<Variant> = flag(args, "--variants")
        .unwrap_or(DEFAULT_VARIANTS)
        .split(',')
        .map(|name| Variant::parse(name).ok_or(format!("unknown variant {name}")))
        .collect::<Result<_, _>>()?;
    let _compete = if options.compete {
        Some(write_compete(&folder)?)
    } else {
        None
    };
    let mut out: Box<dyn std::io::Write> = match flag(args, "--out") {
        Some(path) => {
            Box::new(fs::File::create(path).map_err(|error| format!("--out: {:?}", error.kind()))?)
        }
        None => Box::new(std::io::stdout()),
    };
    let exe = std::env::current_exe().map_err(|error| format!("{:?}", error.kind()))?;
    let mut results = Vec::new();
    for trial in 0..trials {
        // Alternating order: each variant runs at another place each time.
        let shift = usize::try_from(trial).unwrap_or(0) % variants.len();
        for variant in variants[shift..].iter().chain(&variants[..shift]) {
            let rustc = rustc_processes();
            let mut command = Command::new(&exe);
            command
                .arg("trial")
                .arg("--folder")
                .arg(&folder)
                .arg("--variant")
                .arg(variant.name());
            for name in ["--seconds", "--mbps", "--ring-mib", "--delay"] {
                if let Some(value) = flag(args, name) {
                    command.args([name, value]);
                }
            }
            if options.compete {
                command.arg("--compete");
            }
            let output = command
                .output()
                .map_err(|error| format!("a trial could not start: {:?}", error.kind()))?;
            let text = String::from_utf8_lossy(&output.stdout);
            let mut result: Value = text
                .lines()
                .last()
                .and_then(|line| serde_json::from_str(line).ok())
                .ok_or_else(|| {
                    format!(
                        "trial {trial} of {} failed: {}",
                        variant.name(),
                        String::from_utf8_lossy(&output.stderr)
                    )
                })?;
            result["trial"] = trial.into();
            result["rustc_processes"] = rustc.into();
            writeln!(out, "{result}").map_err(|error| format!("{:?}", error.kind()))?;
            results.push(result);
            // Let the system write back and settle between trials.
            std::thread::sleep(Duration::from_secs(2));
        }
    }
    eprintln!("{}", table(&variants, &results));
    Ok(())
}

/// The metrics of the table: a name and where the value is in a result.
const METRICS: [(&str, &str); 21] = [
    ("block write p50 (µs), later laps", "/write/steady/p50"),
    ("block write p99 (µs), later laps", "/write/steady/p99"),
    ("block write max (µs), later laps", "/write/steady/max"),
    ("block write p99 (µs), first lap", "/write/first_lap/p99"),
    (
        "overlapped write call p99 (µs), later laps",
        "/write/submit/p99",
    ),
    ("writer frame work p50 (µs)", "/writer/work_us/p50"),
    ("writer frame work p99 (µs)", "/writer/work_us/p99"),
    ("writer frame work p99.9 (µs)", "/writer/work_us/p999"),
    ("writer frame work max (µs)", "/writer/work_us/max"),
    ("writer frames over 16.7 ms", "/writer/frames_over_budget"),
    ("writer stalls on buffers", "/writer/stalls"),
    ("idle 60 Hz loop late p99 (µs)", "/render/late_us/p99"),
    ("idle 60 Hz loop late p99.9 (µs)", "/render/late_us/p999"),
    ("idle 60 Hz loop late max (µs)", "/render/late_us/max"),
    ("cursor block read p50 (µs)", "/read/block_us/p50"),
    ("cursor block read p99 (µs)", "/read/block_us/p99"),
    ("system cache peak growth (MiB)", "/cache/peak_growth_mib"),
    (
        "system cache growth after delete (MiB)",
        "/cache/after_delete_growth_mib",
    ),
    ("competing reader (MB/s)", "/competitor/mb_per_s"),
    ("competing read p99 (µs)", "/competitor/read_us/p99"),
    ("system CPU mean (%)", "/system_cpu/mean"),
];

/// A Markdown table: for each metric and variant, the median of the
/// trials and their range.
fn table(variants: &[Variant], results: &[Value]) -> String {
    let mut text = String::from("| metric |");
    for variant in variants {
        let _ = write!(text, " {} |", variant.name());
    }
    text.push_str("\n|---|");
    text.push_str(&"---|".repeat(variants.len()));
    for (name, pointer) in METRICS {
        let _ = write!(text, "\n| {name} |");
        for variant in variants {
            let mut values: Vec<f64> = results
                .iter()
                .filter(|result| result["variant"] == variant.name().as_str())
                .filter_map(|result| result.pointer(pointer).and_then(Value::as_f64))
                .collect();
            if values.is_empty() {
                text.push_str(" - |");
                continue;
            }
            values.sort_by(f64::total_cmp);
            let median = values[values.len() / 2];
            let _ = write!(
                text,
                " {median:.0} [{:.0}–{:.0}] |",
                values[0],
                values[values.len() - 1]
            );
        }
    }
    text
}

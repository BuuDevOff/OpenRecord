//! `watch`, `attach-log`, `report` and `check`: another process measured
//! from outside with the harness's own sampler, what its log counted, and
//! the tables and budgets made from the results (ADR-0326).
//!
//! The same counters read the same way for Open Record and OBS Studio:
//! the process is only read, never started, stopped or written to.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::{environment, number, parse_protocol, results, value, Protocol};

/// The budgets of the repository, read when `check` names no other file.
const BUDGETS: &str = include_str!("../../../docs/benchmarks/budgets.json");

struct Watched {
    pid: u32,
    application: String,
    scenario: String,
    run: u64,
    out: PathBuf,
    protocol: Protocol,
}

fn parse(args: &[String]) -> Result<Watched, String> {
    let (mut pid, mut application, mut scenario, mut run, mut out) = (None, None, None, 1, None);
    // The protocol's own length, unless the arguments say otherwise.
    let mut all = vec![
        "--seconds".to_owned(),
        "300".to_owned(),
        "--warmup".to_owned(),
        "30".to_owned(),
    ];
    all.extend_from_slice(args);
    let protocol = parse_protocol(&all, |flag, rest| {
        match flag {
            "--pid" => {
                pid = Some(
                    u32::try_from(number(value(rest, flag)?, flag)?)
                        .map_err(|error| error.to_string())?,
                );
            }
            "--application" => application = Some(value(rest, flag)?.to_owned()),
            "--scenario" => scenario = Some(value(rest, flag)?.to_owned()),
            "--run" => run = number(value(rest, flag)?, flag)?,
            "--out" => out = Some(PathBuf::from(value(rest, flag)?)),
            _ => return Ok(false),
        }
        Ok(true)
    })?;
    Ok(Watched {
        pid: pid.ok_or("watch needs --pid")?,
        application: application.ok_or("watch needs --application")?,
        scenario: scenario.ok_or("watch needs --scenario")?,
        run,
        out: out.ok_or("watch needs --out")?,
        protocol,
    })
}

/// Letters, digits, dots and dashes: a name that is safe in a file name.
fn slug(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect()
}

/// Sample `pid` for the warm-up and the measured time.
#[cfg(windows)]
fn sample(pid: u32, protocol: &Protocol) -> Result<Vec<Value>, String> {
    use std::time::{Duration, Instant};

    use openrecord_platform::SystemResourceMonitor;

    let open = || {
        SystemResourceMonitor::for_process(pid)
            .ok_or_else(|| format!("process {pid} does not run, or cannot be read"))
    };
    let alive = open()?;
    let warmup = Duration::from_secs(protocol.warmup);
    let sampler = crate::sampler::Sampler::reading(open()?, protocol.interval, warmup);
    let end =
        Instant::now() + warmup + Duration::from_secs(protocol.seconds) + protocol.interval / 2;
    while Instant::now() < end {
        if !alive.is_running() {
            return Err(format!(
                "process {pid} ended before the {} s were over: nothing is written",
                protocol.warmup + protocol.seconds
            ));
        }
        std::thread::sleep(
            end.saturating_duration_since(Instant::now())
                .min(Duration::from_millis(250)),
        );
    }
    Ok(sampler.finish())
}

#[cfg(not(windows))]
fn sample(_pid: u32, _protocol: &Protocol) -> Result<Vec<Value>, String> {
    Err("watch reads another process on Windows only".into())
}

fn write_json(path: &Path, value: &Value) -> Result<(), String> {
    let text = serde_json::to_string_pretty(value).map_err(|error| error.to_string())?;
    std::fs::write(path, text + "\n")
        .map_err(|error| format!("cannot write {}: {error}", path.display()))
}

fn read_json(path: &Path) -> Result<Value, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))
}

/// Every JSON result of a folder, in the order of the file names.
fn read_folder(folder: &Path) -> Result<Vec<Value>, String> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(folder)
        .map_err(|error| format!("cannot read {}: {error}", folder.display()))?
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "json")
        })
        .collect();
    paths.sort();
    paths.iter().map(|path| read_json(path)).collect()
}

/// `watch`: one run of one application in one scenario, as one JSON file.
pub fn watch(args: &[String]) -> Result<(), String> {
    let watched = parse(args)?;
    let protocol = &watched.protocol;
    eprintln!(
        "bench: watching {} for {} s after {} s of warm-up; leave the machine alone",
        watched.application, protocol.seconds, protocol.warmup
    );
    let samples = sample(watched.pid, protocol)?;
    #[allow(clippy::cast_precision_loss)] // a processor count
    let cores = environment::logical_processors() as f64;
    let trial = json!({ "samples": samples });
    let resources = results::resources([&trial], cores);
    let result = json!({
        "harness": "openrecord-tests example bench, watch (ADR-0326)",
        "application": watched.application,
        "scenario": watched.scenario,
        "run": watched.run,
        "protocol": {
            "measured_seconds": protocol.seconds,
            "warmup_seconds": protocol.warmup,
            "sample_interval_ms":
                u64::try_from(protocol.interval.as_millis()).unwrap_or(u64::MAX),
            "sampled": "from another process, with the counters of the app's own monitor (ADR-0015)",
        },
        "environment": environment::collect(),
        "summary": { "resources": resources },
        "media": Value::Null,
        "samples": trial["samples"],
    });
    std::fs::create_dir_all(&watched.out)
        .map_err(|error| format!("cannot create the results folder: {error}"))?;
    let path = watched.out.join(format!(
        "{}_{}_run{}.json",
        slug(&watched.scenario),
        slug(&watched.application),
        watched.run
    ));
    write_json(&path, &result)?;
    println!("{}", path.display());
    Ok(())
}

/// `attach-log`: what the application's own log counted, added to a run.
/// Only the counts are kept, never a line of the log: it can hold paths.
pub fn attach_log(run: &Path, log: &Path) -> Result<(), String> {
    let bytes =
        std::fs::read(log).map_err(|error| format!("cannot read {}: {error}", log.display()))?;
    let text = String::from_utf8_lossy(&bytes);
    let mut result = read_json(run)?;
    let app = results::app_log(&text);
    let obs = results::obs_log(&text);
    let counts = [app, obs]
        .into_iter()
        .find(|counts| counts["frames_encoded"].is_number())
        .ok_or(
            "this log counts no frame: stop the recording or the stream before attaching it, \
             and give the app's own output or the newest file of OBS's logs folder",
        )?;
    result["media"] = counts;
    write_json(run, &result)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&result["media"]).map_err(|error| error.to_string())?
    );
    Ok(())
}

/// `report`: the runs of a folder side by side.
pub fn report(folder: &Path) -> Result<(), String> {
    let runs: Vec<Value> = read_folder(folder)?
        .into_iter()
        .filter(|run| run["application"].is_string())
        .collect();
    if runs.is_empty() {
        return Err(format!("{} holds no run of `watch`", folder.display()));
    }
    let text = results::comparison(&runs);
    std::fs::write(folder.join("report.md"), &text)
        .map_err(|error| format!("cannot write the report: {error}"))?;
    println!("{text}");
    Ok(())
}

/// `check`: the results of `run` against the budgets. An error when one
/// is over, so a script stops there.
pub fn check(args: &[String]) -> Result<(), String> {
    let (folder, rest) = args
        .split_first()
        .ok_or("check needs the folder of the results")?;
    let mut budgets: Value =
        serde_json::from_str(BUDGETS).map_err(|error| format!("the budgets: {error}"))?;
    let mut baseline = Vec::new();
    let mut rest = rest.iter();
    while let Some(flag) = rest.next() {
        let path = PathBuf::from(value(&mut rest, flag)?);
        match flag.as_str() {
            "--budgets" => budgets = read_json(&path)?,
            "--baseline" => baseline = read_folder(&path)?,
            _ => return Err(format!("unknown option {flag}")),
        }
    }
    let verdicts: Vec<results::Verdict> = read_folder(folder.as_ref())?
        .iter()
        .flat_map(|result| {
            let before = baseline
                .iter()
                .find(|before| before["scenario"] == result["scenario"]);
            results::verdicts(&budgets, result, before)
        })
        .collect();
    if verdicts.is_empty() {
        return Err("no result here has a budget".into());
    }
    println!("{}", results::verdicts_markdown(&verdicts));
    let over = verdicts
        .iter()
        .filter(|verdict| verdict.kept == Some(false))
        .count();
    if over > 0 {
        return Err(format!("{over} figure(s) over budget"));
    }
    Ok(())
}

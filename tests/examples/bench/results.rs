//! What the harness makes of raw results, without running anything
//! (ADR-0326): the summary of resource samples, the counts the app and
//! OBS write in their logs, the budgets a result is checked against, and
//! the tables that put several applications side by side.
//!
//! Pure: `tests/tests/bench_results.rs` includes this file and checks it
//! in every test run, and so does the streaming crate's
//! `benchmark_log` test, against the lines the app really logs.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde_json::{json, Map, Value};

use crate::stats::{summarize, Summary};

const MIB: f64 = 1024.0 * 1024.0;

/// A run whose machine was busier than this outside the measured process,
/// in percent of the machine, is redone (`docs/benchmarks.md`).
pub const QUIET_MACHINE_PERCENT: f64 = 5.0;

/// A resource figure taken from each sample.
pub struct Resource {
    pub name: &'static str,
    read: fn(&Value, f64) -> Option<f64>,
}

fn mib(value: &Value) -> Option<f64> {
    value.as_f64().map(|bytes| bytes / MIB)
}

/// Every resource figure a sample holds.
pub const RESOURCES: [Resource; 13] = [
    Resource {
        name: "process_cpu_percent_of_one_core",
        read: |sample, cores| {
            sample["process_cpu_percent"]
                .as_f64()
                .map(|percent| percent * cores)
        },
    },
    Resource {
        name: "process_cpu_percent_of_machine",
        read: |sample, _| sample["process_cpu_percent"].as_f64(),
    },
    Resource {
        name: "system_cpu_percent_of_machine",
        read: |sample, _| sample["system_cpu_percent"].as_f64(),
    },
    Resource {
        name: "other_cpu_percent_of_machine",
        read: |sample, _| {
            let system = sample["system_cpu_percent"].as_f64()?;
            let process = sample["process_cpu_percent"].as_f64()?;
            Some((system - process).max(0.0))
        },
    },
    Resource {
        name: "working_set_mib",
        read: |sample, _| mib(&sample["working_set_bytes"]),
    },
    Resource {
        name: "private_mib",
        read: |sample, _| mib(&sample["private_bytes"]),
    },
    Resource {
        name: "process_gpu_busiest_engine_percent",
        read: |sample, _| sample["process_gpu_percent"].as_f64(),
    },
    Resource {
        name: "process_gpu_3d_percent",
        read: |sample, _| sample["process_gpu_engines"]["3d"].as_f64(),
    },
    Resource {
        name: "process_gpu_copy_percent",
        read: |sample, _| sample["process_gpu_engines"]["copy"].as_f64(),
    },
    Resource {
        name: "process_gpu_video_encode_percent",
        read: |sample, _| sample["process_gpu_engines"]["video_encode"].as_f64(),
    },
    Resource {
        name: "process_gpu_video_decode_percent",
        read: |sample, _| sample["process_gpu_engines"]["video_decode"].as_f64(),
    },
    Resource {
        name: "system_gpu_busiest_engine_percent",
        read: |sample, _| sample["system_gpu_percent"].as_f64(),
    },
    Resource {
        name: "process_video_memory_mib",
        read: |sample, _| mib(&sample["process_gpu_memory_bytes"]),
    },
];

pub fn summary_json(summary: Option<Summary>) -> Value {
    summary.map_or(Value::Null, |summary| {
        json!({
            "count": summary.count,
            "min": summary.min,
            "p50": summary.p50,
            "p95": summary.p95,
            "p99": summary.p99,
            "max": summary.max,
            "mean": summary.mean,
            "variance": summary.variance,
            "std_dev": summary.std_dev,
        })
    })
}

/// The measured samples of a trial (warm-up left out).
fn measured(trial: &Value) -> impl Iterator<Item = &Value> {
    trial["samples"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|sample| sample["warmup"] == json!(false))
}

/// Every resource figure over `trials`: the pooled samples, the trials'
/// means, and how much the working set grew inside each trial. `cores`
/// logical processors.
pub fn resources<'a>(
    trials: impl IntoIterator<Item = &'a Value>,
    cores: f64,
) -> Map<String, Value> {
    let trials: Vec<&Value> = trials.into_iter().collect();
    let mut out = Map::new();
    for resource in &RESOURCES {
        let per_trial: Vec<Vec<f64>> = trials
            .iter()
            .map(|trial| {
                measured(trial)
                    .filter_map(|sample| (resource.read)(sample, cores))
                    .collect()
            })
            .collect();
        let pooled: Vec<f64> = per_trial.iter().flatten().copied().collect();
        let means: Vec<f64> = per_trial
            .iter()
            .filter_map(|values| summarize(values).map(|summary| summary.mean))
            .collect();
        out.insert(
            resource.name.to_owned(),
            json!({
                "samples": summary_json(summarize(&pooled)),
                "trial_means": summary_json(summarize(&means)),
            }),
        );
    }
    let growth: Vec<f64> = trials
        .iter()
        .filter_map(|trial| {
            let sizes: Vec<f64> = measured(trial)
                .filter_map(|sample| sample["working_set_bytes"].as_f64())
                .collect();
            Some((sizes.last()? - sizes.first()?) / MIB)
        })
        .collect();
    out.insert(
        "working_set_growth_mib".into(),
        json!({ "trials": summary_json(summarize(&growth)) }),
    );
    out
}

// --- the applications' logs ------------------------------------------------

/// The `name=value` fields of a log line after `message`, those that are
/// numbers. `None` when the line does not hold the message.
fn fields(line: &str, message: &str) -> Option<BTreeMap<String, f64>> {
    let rest = &line[line.find(message)? + message.len()..];
    Some(
        rest.split_whitespace()
            .filter_map(|token| {
                let (name, value) = token.split_once('=')?;
                Some((name.to_owned(), value.parse().ok()?))
            })
            .collect(),
    )
}

/// What Open Record counted, from the lines it logs when a pipeline and a
/// stream end: one entry for each pipeline that stopped, one for each
/// destination, and their totals under the names the tables use.
pub fn app_log(text: &str) -> Value {
    let all = |message: &str| -> Vec<BTreeMap<String, f64>> {
        text.lines()
            .filter_map(|line| fields(line, message))
            .filter(|fields| !fields.is_empty())
            .collect()
    };
    // A recording on a pipeline of its own logs its counts under its own
    // message, with the same names.
    let mut pipelines = all("program pipeline stopped");
    pipelines.extend(all("recording pipeline counts"));
    let destinations = all("stream destination counts");
    let total = |entries: &[BTreeMap<String, f64>], name: &str| -> Option<f64> {
        let values: Vec<f64> = entries
            .iter()
            .filter_map(|entry| entry.get(name).copied())
            .collect();
        (!values.is_empty()).then(|| values.iter().sum())
    };
    let worst = |name: &str| -> Option<f64> {
        pipelines
            .iter()
            .filter_map(|entry| entry.get(name).copied())
            .reduce(f64::max)
            .map(|micros| micros / 1e3)
    };
    json!({
        "from": "the app's log",
        "frames_encoded": total(&pipelines, "encoded"),
        "frames_duplicated": total(&pipelines, "repeated"),
        "frames_missed_rendering": total(&pipelines, "slots_skipped"),
        "frames_skipped_encoding": total(&pipelines, "skipped_busy"),
        "encode_latency_p50_ms": worst("encode_p50_us"),
        "encode_latency_p95_ms": worst("encode_p95_us"),
        "encode_latency_p99_ms": worst("encode_p99_us"),
        "frames_dropped_network": total(&destinations, "dropped_frames"),
        "bytes_sent": total(&destinations, "bytes_sent"),
        "pipelines": pipelines,
        "destinations": destinations,
    })
}

/// The first whole number after `message` in `line`.
fn number_after(line: &str, message: &str) -> Option<f64> {
    let rest = &line[line.find(message)? + message.len()..];
    let digits: String = rest
        .trim_start()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

/// What OBS Studio counted, from the lines it logs when an output and the
/// video stop. Each output repeats the frames that were drawn, late or
/// encoded while it ran, so a recording and a stream at once say them
/// twice: those are the longest output's. What the network dropped is each
/// stream's own, and summed.
pub fn obs_log(text: &str) -> Value {
    let found = |message: &str| -> Vec<f64> {
        text.lines()
            .filter_map(|line| number_after(line, message))
            .collect()
    };
    let sum = |message: &str| -> Option<f64> {
        let found = found(message);
        (!found.is_empty()).then(|| found.iter().sum())
    };
    let largest = |message: &str| found(message).into_iter().reduce(f64::max);
    // OBS logs its version first: "OBS 33.0.3 (64-bit, windows)".
    let version = text.lines().find_map(|line| {
        let rest = &line[line.find("OBS ")? + 4..];
        rest.starts_with(|c: char| c.is_ascii_digit())
            .then(|| rest.split_whitespace().next().map(str::to_owned))
            .flatten()
    });
    json!({
        "from": "the OBS log",
        "obs_version": version,
        "frames_encoded": largest("Total frames output:"),
        "frames_drawn": largest("Total drawn frames:"),
        "frames_missed_rendering":
            largest("Number of lagged frames due to rendering lag/stalls:")
                .or_else(|| sum("Total drawn frames:").map(|_| 0.0)),
        "frames_skipped_encoding":
            sum("number of skipped frames due to encoding lag:")
                .or_else(|| sum("Total frames output:").map(|_| 0.0)),
        "frames_dropped_network":
            sum("Number of dropped frames due to insufficient bandwidth/connection stalls:"),
    })
}

// --- budgets ---------------------------------------------------------------

/// How one budget came out for one result.
#[derive(Debug, Clone, PartialEq)]
pub struct Verdict {
    pub scenario: String,
    pub figure: String,
    /// The measured value; `None` when the result does not hold it.
    pub value: Option<f64>,
    /// The limit in words, such as `at most 16.7`.
    pub limit: String,
    /// `None` when there was nothing to compare.
    pub kept: Option<bool>,
}

/// The figure `path` of a scenario's result: `media.<name>` is the median
/// across trials of a media figure, `resource.<name>` the median of the
/// pooled samples of a resource, and `growth` the largest working set
/// growth of a trial, in MiB.
pub fn figure(result: &Value, path: &str) -> Option<f64> {
    let summary = &result["summary"];
    if let Some(name) = path.strip_prefix("media.") {
        return summary["media_across_trials"][name]["p50"].as_f64();
    }
    if let Some(name) = path.strip_prefix("resource.") {
        return summary["resources"][name]["samples"]["p50"].as_f64();
    }
    (path == "growth")
        .then(|| summary["resources"]["working_set_growth_mib"]["trials"]["max"].as_f64())
        .flatten()
}

/// Check `result` against every budget of `budgets` that names its
/// scenario (`*` at the end of a budget's scenario stands for any
/// ending). A budget with `times_baseline` is checked against the same
/// figure of `baseline`, the result of the same scenario in the baseline
/// run, and has no verdict without one.
pub fn verdicts(budgets: &Value, result: &Value, baseline: Option<&Value>) -> Vec<Verdict> {
    let scenario = result["scenario"].as_str().unwrap_or_default();
    let applies = |pattern: &str| {
        pattern
            .strip_suffix('*')
            .map_or(pattern == scenario, |start| scenario.starts_with(start))
    };
    let mut out = Vec::new();
    for budget in budgets["budgets"].as_array().into_iter().flatten() {
        let named = budget["scenarios"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|pattern| pattern.as_str().is_some_and(applies));
        let Some(path) = budget["figure"].as_str().filter(|_| named) else {
            continue;
        };
        let value = figure(result, path);
        let (limit, kept) = if let Some(most) = budget["at_most"].as_f64() {
            (format!("at most {most}"), value.map(|value| value <= most))
        } else if let Some(least) = budget["at_least"].as_f64() {
            (
                format!("at least {least}"),
                value.map(|value| value >= least),
            )
        } else {
            let times = budget["times_baseline"].as_f64().unwrap_or(1.0);
            let before = baseline.and_then(|baseline| figure(baseline, path));
            (
                before.map_or_else(
                    || format!("at most {times} times the baseline"),
                    |before| format!("at most {times} times the baseline's {before:.2}"),
                ),
                value
                    .zip(before)
                    .map(|(value, before)| value <= before * times),
            )
        };
        out.push(Verdict {
            scenario: scenario.to_owned(),
            figure: path.to_owned(),
            value,
            limit,
            kept,
        });
    }
    out
}

/// The verdicts as a Markdown table.
pub fn verdicts_markdown(verdicts: &[Verdict]) -> String {
    let mut text =
        String::from("| Scenario | Figure | Measured | Budget | |\n|---|---|---|---|---|\n");
    for verdict in verdicts {
        let _ = writeln!(
            text,
            "| `{}` | `{}` | {} | {} | {} |",
            verdict.scenario,
            verdict.figure,
            verdict
                .value
                .map_or_else(|| "–".to_owned(), |value| format!("{value:.2}")),
            verdict.limit,
            match verdict.kept {
                Some(true) => "kept",
                Some(false) => "**OVER**",
                None => "not compared",
            }
        );
    }
    text
}

// --- quality at one bitrate ------------------------------------------------

/// The score an encoder has at `kbps`, read between the two measured
/// bitrates around it on a logarithmic scale, as rate and distortion
/// curves are drawn. `None` outside the measured ones: nothing is
/// extrapolated.
pub fn score_at(points: &[(f64, f64)], kbps: f64) -> Option<f64> {
    let mut sorted = points.to_vec();
    sorted.sort_by(|a, b| a.0.total_cmp(&b.0));
    if let Some(exact) = sorted.iter().find(|point| (point.0 - kbps).abs() < 1e-9) {
        return Some(exact.1);
    }
    let pair = sorted
        .windows(2)
        .find(|pair| pair[0].0 < kbps && kbps < pair[1].0)?;
    let (low, high) = (pair[0], pair[1]);
    let share = (kbps / low.0).ln() / (high.0 / low.0).ln();
    Some(low.1 + share * (high.1 - low.1))
}

// --- several applications side by side --------------------------------------

/// The rows of the comparison: what to call the figure, and where it is
/// in a run's summary.
const COMPARED: [(&str, &str); 14] = [
    (
        "Process CPU, % of one core",
        "process_cpu_percent_of_one_core",
    ),
    (
        "System CPU outside it, % of the machine",
        "other_cpu_percent_of_machine",
    ),
    ("Working set, MiB", "working_set_mib"),
    ("Private bytes, MiB", "private_mib"),
    ("GPU 3D engine, %", "process_gpu_3d_percent"),
    ("GPU copy engine, %", "process_gpu_copy_percent"),
    (
        "GPU video encode engine, %",
        "process_gpu_video_encode_percent",
    ),
    ("Video memory, MiB", "process_video_memory_mib"),
    ("Frames encoded", "media.frames_encoded"),
    (
        "Frames missed in rendering",
        "media.frames_missed_rendering",
    ),
    (
        "Frames skipped in encoding",
        "media.frames_skipped_encoding",
    ),
    (
        "Frames dropped by the network",
        "media.frames_dropped_network",
    ),
    ("Encode latency p50, ms", "media.encode_latency_p50_ms"),
    ("Encode latency p99, ms", "media.encode_latency_p99_ms"),
];

/// One run's value for a row: the mean of a resource over the run, or a
/// count of its log.
fn run_value(run: &Value, path: &str) -> Option<f64> {
    path.strip_prefix("media.").map_or_else(
        || run["summary"]["resources"][path]["samples"]["mean"].as_f64(),
        |name| run["media"][name].as_f64(),
    )
}

/// The runs `watch` recorded, side by side: for each scenario, one column
/// per application, each cell the mean over its runs with their minimum,
/// maximum and variance; then what must be redone.
pub fn comparison(runs: &[Value]) -> String {
    let mut scenarios: BTreeMap<&str, BTreeMap<&str, Vec<&Value>>> = BTreeMap::new();
    for run in runs {
        let scenario = run["scenario"].as_str().unwrap_or("?");
        let application = run["application"].as_str().unwrap_or("?");
        scenarios
            .entry(scenario)
            .or_default()
            .entry(application)
            .or_default()
            .push(run);
    }
    let mut text = String::new();
    let mut problems = Vec::new();
    for (scenario, applications) in &scenarios {
        let _ = writeln!(text, "\n### {scenario}\n");
        let _ = write!(text, "| Mean of the runs (min–max; variance) |");
        for (application, runs) in applications {
            let _ = write!(text, " {application}, {} runs |", runs.len());
            if runs.len() < 3 {
                problems.push(format!(
                    "{scenario}, {application}: {} runs, the protocol asks for 3",
                    runs.len()
                ));
            }
        }
        let _ = writeln!(text, "\n|---|{}", "---|".repeat(applications.len()));
        for (label, path) in COMPARED {
            let _ = write!(text, "| {label} |");
            for runs in applications.values() {
                let values: Vec<f64> = runs.iter().filter_map(|run| run_value(run, path)).collect();
                let _ = match summarize(&values) {
                    Some(summary) => write!(
                        text,
                        " {:.2} ({:.2}–{:.2}; {:.2}) |",
                        summary.mean, summary.min, summary.max, summary.variance
                    ),
                    None => write!(text, " – |"),
                };
            }
            text.push('\n');
        }
        for (application, runs) in applications {
            for run in runs {
                let other = run_value(run, "other_cpu_percent_of_machine");
                if other.is_none_or(|other| other > QUIET_MACHINE_PERCENT) {
                    problems.push(format!(
                        "{scenario}, {application}, run {}: {} outside the measured process; \
                         redo it on a quiet machine",
                        run["run"],
                        other.map_or_else(
                            || "no CPU figure".to_owned(),
                            |other| format!("{other:.1} % of the machine")
                        ),
                    ));
                }
            }
        }
        if applications.len() < 2 {
            problems.push(format!(
                "{scenario}: one application only, nothing is compared"
            ));
        }
    }
    if !problems.is_empty() {
        let _ = writeln!(
            text,
            "\nBefore any sentence is written from these figures:\n"
        );
        for problem in problems {
            let _ = writeln!(text, "- {problem}");
        }
    }
    text
}

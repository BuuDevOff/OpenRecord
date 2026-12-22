//! The results of a scenario: its raw trials and their summary, as JSON
//! and as a Markdown table.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use openrecord_tests::bench::summarize;
use serde_json::{json, Map, Value};

use crate::environment::logical_processors;
use crate::results::{self, summary_json, RESOURCES};
use crate::scenarios::Scenario;
use crate::Protocol;

/// Every number of `value`, flattened to dotted keys.
fn numbers(prefix: &str, value: &Value, out: &mut BTreeMap<String, f64>) {
    match value {
        Value::Number(number) => {
            if let Some(number) = number.as_f64() {
                out.insert(prefix.to_owned(), number);
            }
        }
        Value::Object(map) => {
            for (key, inner) in map {
                let key = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{prefix}.{key}")
                };
                numbers(&key, inner, out);
            }
        }
        _ => {}
    }
}

/// The raw trials of a scenario with their summary.
pub fn scenario_result(
    scenario: &Scenario,
    protocol: &Protocol,
    environment: &Value,
    trials: &[Value],
) -> Value {
    #[allow(clippy::cast_precision_loss)] // a processor count
    let cores = logical_processors() as f64;
    let resources = results::resources(trials, cores);

    // Each media figure across trials.
    let mut media_values: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    for trial in trials {
        let mut flat = BTreeMap::new();
        numbers("", &trial["media"], &mut flat);
        for (key, value) in flat {
            media_values.entry(key).or_default().push(value);
        }
    }
    let media: Map<String, Value> = media_values
        .into_iter()
        .map(|(key, values)| (key, summary_json(summarize(&values))))
        .collect();

    json!({
        "harness": "openrecord-tests example bench (ADR-0221, ADR-0281, ADR-0326)",
        "scenario": scenario.name,
        "stands_for": scenario.stands_for,
        "description": scenario.description,
        "protocol": {
            "trials": protocol.trials,
            "measured_seconds": protocol.seconds,
            "warmup_seconds": protocol.warmup,
            "sample_interval_ms": u64::try_from(protocol.interval.as_millis()).unwrap_or(u64::MAX),
            "each_trial": "a new process; samples during the warm-up are kept but not summarized",
        },
        "environment": environment,
        "summary": {
            "resources": resources,
            "media_across_trials": media,
        },
        "trials": trials,
    })
}

fn cell(value: &Value) -> String {
    value
        .as_f64()
        .map_or_else(|| "–".to_owned(), |number| format!("{number:.2}"))
}

/// A Markdown report of every scenario's summary.
pub fn markdown(environment: &Value, protocol: &Protocol, results: &[Value]) -> String {
    let mut text = String::new();
    let gpus: Vec<String> = environment["gpus"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|gpu| {
            format!(
                "{} (driver {}, {} DXGI entries)",
                gpu["model"].as_str().unwrap_or("?"),
                gpu["driver"].as_str().unwrap_or("?"),
                gpu["dxgi_entries"]
            )
        })
        .collect();
    let _ = writeln!(
        text,
        "OS: {} | CPU: {} ({} logical) | GPU: {} | app {} at {} ({}, tracked changes: {}) | {}",
        environment["os"].as_str().unwrap_or("?"),
        environment["cpu_model"].as_str().unwrap_or("?"),
        environment["logical_processors"],
        if gpus.is_empty() {
            "?".into()
        } else {
            gpus.join(", ")
        },
        environment["app_version"].as_str().unwrap_or("?"),
        environment["commit"].as_str().unwrap_or("?"),
        environment["build"].as_str().unwrap_or("?"),
        environment["tracked_changes"],
        environment["rustc"].as_str().unwrap_or("?"),
    );
    let _ = writeln!(
        text,
        "\n{} trials per scenario, each a new process: {} s warm-up, then {} s measured, a sample every {} ms.",
        protocol.trials,
        protocol.warmup,
        protocol.seconds,
        protocol.interval.as_millis()
    );
    for result in results {
        let _ = writeln!(
            text,
            "\n### `{}`\n",
            result["scenario"].as_str().unwrap_or("?")
        );
        let _ = writeln!(
            text,
            "| Figure | p50 | p95 | p99 | mean | std dev | trial means min–max | variance of trial means |"
        );
        let _ = writeln!(text, "|---|---|---|---|---|---|---|---|");
        let resources = &result["summary"]["resources"];
        for resource in &RESOURCES {
            let samples = &resources[resource.name]["samples"];
            let means = &resources[resource.name]["trial_means"];
            let _ = writeln!(
                text,
                "| {} | {} | {} | {} | {} | {} | {}–{} | {} |",
                resource.name,
                cell(&samples["p50"]),
                cell(&samples["p95"]),
                cell(&samples["p99"]),
                cell(&samples["mean"]),
                cell(&samples["std_dev"]),
                cell(&means["min"]),
                cell(&means["max"]),
                cell(&means["variance"]),
            );
        }
        let growth = &resources["working_set_growth_mib"]["trials"];
        let _ = writeln!(
            text,
            "\nWorking set growth over the measured window, per trial: {} to {} MiB (median {}).",
            cell(&growth["min"]),
            cell(&growth["max"]),
            cell(&growth["p50"]),
        );
        if let Some(media) = result["summary"]["media_across_trials"].as_object() {
            if !media.is_empty() {
                let _ = writeln!(
                    text,
                    "\n| Media figure, one value per trial | median | min | max | variance |"
                );
                let _ = writeln!(text, "|---|---|---|---|---|");
                for (key, summary) in media {
                    let _ = writeln!(
                        text,
                        "| {key} | {} | {} | {} | {} |",
                        cell(&summary["p50"]),
                        cell(&summary["min"]),
                        cell(&summary["max"]),
                        cell(&summary["variance"]),
                    );
                }
            }
        }
    }
    text
}

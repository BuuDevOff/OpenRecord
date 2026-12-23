//! What the benchmark harness makes of raw results (ADR-0326): resource
//! summaries, the counts read from OBS's log, budgets and the side by
//! side report, on the results committed under `docs/benchmarks/` and on
//! small made-up runs. Nothing is measured here. The counts read from the
//! app's log are checked where the app's lines are really logged, in the
//! streaming crate's `one_encoder_record_live` test.

// `summary_json` and others are used by the harness only.
#[allow(dead_code)]
#[path = "../examples/bench/results.rs"]
mod results;

use openrecord_tests::bench as stats;
use serde_json::{json, Value};

fn committed(name: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../docs/benchmarks")
        .join(name);
    let text = std::fs::read_to_string(&path).expect("a committed result");
    serde_json::from_str(&text).expect("JSON")
}

fn sample(warmup: bool, process: f64, system: f64, mib: f64) -> Value {
    json!({
        "warmup": warmup,
        "process_cpu_percent": process,
        "system_cpu_percent": system,
        "working_set_bytes": mib * 1024.0 * 1024.0,
        "process_gpu_engines": { "3d": 20.0, "copy": 1.0, "video_encode": 30.0 },
    })
}

#[test]
fn resources_leave_the_warm_up_out_and_tell_the_process_from_the_rest() {
    let trial = json!({ "samples": [
        sample(true, 90.0, 95.0, 10.0),
        sample(false, 2.0, 5.0, 100.0),
        sample(false, 4.0, 6.0, 108.0),
    ]});
    let figures = Value::Object(results::resources([&trial], 16.0));
    let mean = |name: &str| figures[name]["samples"]["mean"].as_f64().unwrap();
    assert!((mean("process_cpu_percent_of_one_core") - 48.0).abs() < 1e-9);
    assert!((mean("other_cpu_percent_of_machine") - 2.5).abs() < 1e-9);
    assert!((mean("process_gpu_video_encode_percent") - 30.0).abs() < 1e-9);
    // Not sampled: no figure, never a zero.
    assert_eq!(
        figures["process_gpu_video_decode_percent"]["samples"],
        Value::Null
    );
    assert_eq!(figures["private_mib"]["samples"], Value::Null);
    let growth = &figures["working_set_growth_mib"]["trials"];
    assert!((growth["max"].as_f64().unwrap() - 8.0).abs() < 1e-9);
}

/// The lines OBS Studio writes when a recording and a stream stop, with
/// the format strings of its `obs.dll` (32.2.2).
const OBS_LOG: &str = "\
10:00:00.100: OBS 33.0.3 (64-bit, windows)
10:05:00.200: Output 'adv_file_output': stopping
10:05:00.200: Output 'adv_file_output': Total frames output: 17998
10:05:00.200: Output 'adv_file_output': Total drawn frames: 18000 (18004 attempted)
10:05:00.200: Output 'adv_file_output': Number of lagged frames due to rendering lag/stalls: 4 (0.0%)
10:05:00.300: Output 'adv_stream': Number of dropped frames due to insufficient bandwidth/connection stalls: 12 (0.1%)
10:05:00.400: Video stopped, number of skipped frames due to encoding lag: 2/18000 (0.0%)
";

#[test]
fn the_obs_log_gives_its_version_and_every_kind_of_lost_frame() {
    let counts = results::obs_log(OBS_LOG);
    assert_eq!(counts["obs_version"], "33.0.3");
    assert_eq!(counts["frames_encoded"], 17998.0);
    assert_eq!(counts["frames_drawn"], 18000.0);
    assert_eq!(counts["frames_missed_rendering"], 4.0);
    assert_eq!(counts["frames_skipped_encoding"], 2.0);
    assert_eq!(counts["frames_dropped_network"], 12.0);
}

#[test]
fn a_recording_and_a_stream_at_once_do_not_count_obs_frames_twice() {
    let both = OBS_LOG.replace(
        "10:05:00.300: Output 'adv_stream': Number of dropped",
        "10:05:00.300: Output 'adv_stream': Total frames output: 17000
10:05:00.300: Output 'adv_stream': Total drawn frames: 17002
10:05:00.300: Output 'adv_stream': Number of lagged frames due to rendering lag/stalls: 3 (0.0%)
10:05:00.300: Output 'second_stream': Number of dropped frames due to insufficient bandwidth/connection stalls: 5 (0.1%)
10:05:00.300: Output 'adv_stream': Number of dropped",
    );
    let counts = results::obs_log(&both);
    assert_eq!(counts["frames_encoded"], 17998.0);
    assert_eq!(counts["frames_drawn"], 18000.0);
    assert_eq!(counts["frames_missed_rendering"], 4.0);
    // Each stream's own loss.
    assert_eq!(counts["frames_dropped_network"], 17.0);
}

#[test]
fn obs_logs_no_line_for_a_loss_that_did_not_happen_and_another_log_counts_nothing() {
    let clean: String = OBS_LOG
        .lines()
        .filter(|line| !line.contains("Number of") && !line.contains("skipped"))
        .collect::<Vec<_>>()
        .join("\n");
    let counts = results::obs_log(&clean);
    assert_eq!(counts["frames_missed_rendering"], 0.0);
    assert_eq!(counts["frames_skipped_encoding"], 0.0);
    // No stream in this log: not known, not zero.
    assert_eq!(counts["frames_dropped_network"], Value::Null);
    assert_eq!(
        results::obs_log("nothing here")["frames_encoded"],
        Value::Null
    );
    assert_eq!(results::app_log(OBS_LOG)["frames_encoded"], Value::Null);
}

fn budgets() -> Value {
    committed("budgets.json")
}

#[test]
fn every_budget_names_a_figure_and_one_limit() {
    let budgets = budgets();
    let list = budgets["budgets"].as_array().unwrap();
    assert_ne!(list.len(), 0);
    for budget in list {
        assert!(
            budget["figure"].is_string() && budget["why"].is_string(),
            "{budget}"
        );
        assert!(
            !budget["scenarios"].as_array().unwrap().is_empty(),
            "{budget}"
        );
        let limits = ["at_most", "at_least", "times_baseline"]
            .iter()
            .filter(|limit| budget[**limit].is_number())
            .count();
        assert_eq!(limits, 1, "{budget}");
    }
}

/// The committed runs were made on a saturated machine: the budgets find
/// that, and find every figure they name.
#[test]
fn the_committed_results_are_checked_figure_by_figure() {
    let budgets = budgets();
    let preview = committed("harness-2026-12-22-round11/run-1/preview-warp.json");
    let verdicts = results::verdicts(&budgets, &preview, None);
    let of = |figure: &str| {
        verdicts
            .iter()
            .find(|verdict| verdict.figure == figure)
            .unwrap_or_else(|| panic!("no verdict on {figure}"))
    };
    assert_eq!(
        of("media.renders_per_second").kept,
        Some(false),
        "28.50 a second"
    );
    assert_eq!(of("growth").kept, Some(true));
    let cpu = of("resource.process_cpu_percent_of_one_core");
    assert!(cpu.value.is_some());
    assert_eq!(cpu.kept, None, "no baseline yet: nothing is compared");

    let audio = committed("harness-2026-12-22-round11/run-2/audio-engine-8-tracks.json");
    let verdicts = results::verdicts(&budgets, &audio, None);
    let underruns = verdicts
        .iter()
        .find(|verdict| verdict.figure == "media.source_underrun_blocks")
        .unwrap();
    assert_eq!((underruns.value, underruns.kept), (Some(12.0), Some(false)));
    let table = results::verdicts_markdown(&verdicts);
    assert!(table.contains("**OVER**") && table.contains("kept") && table.contains("not compared"));
}

#[test]
fn a_baseline_sets_the_budgets_that_follow_it() {
    let budgets = budgets();
    let result = |cpu: f64| {
        json!({
            "scenario": "record-nvenc-1080p60",
            "summary": { "resources": {
                "process_cpu_percent_of_one_core": { "samples": { "p50": cpu } }
            }}
        })
    };
    let kept = |now: f64, before: f64| {
        results::verdicts(&budgets, &result(now), Some(&result(before)))
            .into_iter()
            .find(|verdict| verdict.figure == "resource.process_cpu_percent_of_one_core")
            .unwrap()
            .kept
    };
    assert_eq!(kept(23.0, 20.0), Some(true));
    assert_eq!(kept(25.0, 20.0), Some(false));
}

fn run(application: &str, index: u64, cpu: f64, other: f64) -> Value {
    json!({
        "application": application,
        "scenario": "S-02",
        "run": index,
        "summary": { "resources": {
            "process_cpu_percent_of_one_core": { "samples": { "mean": cpu } },
            "other_cpu_percent_of_machine": { "samples": { "mean": other } },
        }},
        "media": { "frames_encoded": 18000.0 },
    })
}

#[test]
fn the_report_compares_the_runs_and_names_those_to_redo() {
    let mut runs: Vec<Value> = (1..=3)
        .flat_map(|index| {
            #[allow(clippy::cast_precision_loss)] // 1 to 3
            let cpu = 10.0 + index as f64;
            [
                run("OBS Studio 33.0.3", index, cpu * 2.0, 1.0),
                run("Open Record", index, cpu, 2.0),
            ]
        })
        .collect();
    let text = results::comparison(&runs);
    assert!(text.contains("### S-02"), "{text}");
    assert!(
        text.contains(
            "| Process CPU, % of one core | 24.00 (22.00–26.00; 4.00) | 12.00 (11.00–13.00; 1.00) |"
        ),
        "{text}"
    );
    assert!(!text.contains("redo it"), "{text}");

    // A busy machine, and a run missing.
    runs[0] = run("OBS Studio 33.0.3", 1, 22.0, 30.0);
    runs.pop();
    let text = results::comparison(&runs);
    assert!(
        text.contains("OBS Studio 33.0.3, run 1: 30.0 % of the machine"),
        "{text}"
    );
    assert!(
        text.contains("Open Record: 2 runs, the protocol asks for 3"),
        "{text}"
    );
}

#[test]
fn scores_are_compared_at_one_bitrate_only_between_measured_ones() {
    // Halfway between 1000 and 4000 on a logarithmic scale is 2000.
    let points = [(4000.0, 40.0), (1000.0, 30.0)];
    let at = |kbps| results::score_at(&points, kbps);
    assert!((at(2000.0).unwrap() - 35.0).abs() < 1e-9);
    assert_eq!((at(1000.0), at(4000.0)), (Some(30.0), Some(40.0)));
    // Never guessed outside what was measured.
    assert_eq!((at(999.0), at(4001.0)), (None, None));
    assert_eq!(results::score_at(&points[..1], 4000.0), Some(40.0));
    assert_eq!(results::score_at(&[], 1000.0), None);
}

/// The OBS profile the owner's script fills in is the encoder of the
/// app's own NVENC runs: the two are compared at the same settings.
#[test]
fn the_obs_profile_holds_the_settings_of_the_protocol() {
    let folder =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools/bench/obs-profile");
    let read = |name: &str| std::fs::read_to_string(folder.join(name)).expect("a template");
    for name in ["recordEncoder.json", "streamEncoder.json"] {
        let encoder: Value =
            serde_json::from_str(&read(name).replace("@KBPS@", "12000")).expect("JSON");
        assert_eq!(
            encoder,
            json!({
                "rate_control": "CBR", "bitrate": 12000, "keyint_sec": 2, "preset": "p4",
                "tune": "ll", "multipass": "disabled", "profile": "high", "lookahead": false,
                "adaptive_quantization": true, "bf": 0,
            }),
            "{name}"
        );
    }
    let ini = read("basic.ini");
    for line in [
        "FPSCommon=60",
        "ColorSpace=709",
        "RecFormat2=fragmented_mp4",
    ] {
        assert!(ini.lines().any(|found| found == line), "{line}");
    }
    assert!(ini.contains("Encoder=obs_nvenc_h264_tex"));
    // One encoder for a recording and a stream at once, as in Open Record.
    assert!(ini.contains("RecEncoder=@RECORD_ENCODER@"));
    let script = std::fs::read_to_string(folder.join("../obs-profiles.ps1")).expect("the script");
    assert!(
        script.contains("if ($Scenarios[$name].Streams) { 'none' } else { 'obs_nvenc_h264_tex' }")
    );
}

/// PowerShell looks a block's variables up where the block is called, and
/// their names ignore case: a parameter `$Log` of the function that calls
/// it hid the `$log` of the step, and the app's log went to a file named
/// after the block.
#[test]
fn no_parameter_hides_a_variable_the_steps_set() {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools/bench/owner-run.ps1");
    let script = std::fs::read_to_string(path)
        .expect("the script")
        .to_ascii_lowercase();
    let (functions, steps) = script.split_once("switch ($step) {").expect("the steps");
    let parameters = functions
        .split_once("function measure-application(")
        .and_then(|(_, rest)| rest.split_once(") {"))
        .map(|(parameters, _)| parameters)
        .expect("the function that calls the steps' blocks");
    let names: Vec<&str> = parameters
        .split(',')
        .filter_map(|parameter| parameter.rsplit('$').next())
        .collect();
    assert_eq!(names.len(), 3, "{names:?}");
    for name in names {
        assert!(!steps.contains(&format!("${name} = ")), "${name}");
    }
}

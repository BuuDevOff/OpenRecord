use openrecord_application::services::breadcrumbs::Step;
use openrecord_domain::audio_routing::InputKind;

use super::*;
use crate::crash_log::CrashKind;
use crate::run_file::RUNS_DIR;

/// An event 1000 as Windows 11 renders it, with a made-up program.
const ERROR_1000: &str = "<Event xmlns='http://schemas.microsoft.com/win/2004/08/events/event'>\
<System><Provider Name='Application Error' Guid='{a0e9b465-b939-57d7-b27d-95d8e925ff57}'/>\
<EventID>1000</EventID><Version>0</Version><Level>2</Level>\
<TimeCreated SystemTime='2026-12-31T08:00:00.0000000Z'/><Channel>Application</Channel>\
<Computer>JANES-PC</Computer><Security UserID='S-1-5-21-1-2-3-1001'/></System><EventData>\
<Data Name='AppName'>openrecord.exe</Data><Data Name='AppVersion'>1.0.0.0</Data>\
<Data Name='AppTimeStamp'>6953a1b2</Data><Data Name='ModuleName'>ntdll.dll</Data>\
<Data Name='ModuleVersion'>10.0.26100.1</Data><Data Name='ModuleTimeStamp'>4ab12345</Data>\
<Data Name='ExceptionCode'>c0000374</Data><Data Name='FaultingOffset'>0000000000103e89</Data>\
<Data Name='ProcessId'>0x1f4c</Data><Data Name='ProcessCreationTime'>0x1db5b0</Data>\
<Data Name='AppPath'>C:\\Users\\Jane Doe\\Open Record\\openrecord.exe</Data>\
<Data Name='ModulePath'>C:\\WINDOWS\\SYSTEM32\\ntdll.dll</Data>\
<Data Name='IntegratorReportId'>0e1f</Data><Data Name='PackageFullName'></Data>\
<Data Name='PackageRelativeAppId'></Data></EventData></Event>";

fn folders(name: &str) -> (RunFolder, CrashLogFolder) {
    let dir = std::env::temp_dir().join(format!(
        "openrecord-last-runs-{name}-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    (
        RunFolder::new(dir.join(RUNS_DIR)),
        CrashLogFolder::new(dir.join("crash-logs")),
    )
}

fn clean(runs: &RunFolder) {
    let _ = fs::remove_dir_all(runs.dir().parent().unwrap());
}

#[test]
fn only_three_values_of_this_programs_own_record_are_kept() {
    let record = SystemRecord::read(ERROR_1000, "OpenRecord.exe", 0x1f4c).unwrap();
    assert_eq!(
        record,
        SystemRecord {
            code: Some(0xC000_0374),
            module: "ntdll.dll".into(),
            offset: 0x10_3e89,
        }
    );
    // Another program, or another process of this one: nothing.
    assert_eq!(SystemRecord::read(ERROR_1000, "other.exe", 0x1f4c), None);
    assert_eq!(SystemRecord::read(ERROR_1000, "openrecord.exe", 7), None);
    // Without names, as older versions of Windows write it.
    let unnamed = ERROR_1000
        .replace(
            "<Data Name='ModuleName'>ntdll.dll",
            "<Data>C:\\Users\\Jane\\é.dll",
        )
        .split("<Data Name='")
        .map(|part| part.split_once("'>").map_or(part, |(_, value)| value))
        .collect::<Vec<_>>()
        .join("<Data>");
    let record = SystemRecord::read(&unnamed, "openrecord.exe", 0x1f4c).unwrap();
    assert_eq!(record.module, "?.dll");
    assert_eq!(record.offset, 0x10_3e89);
    let hang = "<Event><System><EventID Qualifiers='0'>1002</EventID></System><EventData>\
        <Data>openrecord.exe</Data><Data>1.0.0.0</Data><Data>1f4c</Data><Data>01db</Data>\
        <Data>4294967295</Data><Data>C:\\Users\\Jane\\openrecord.exe</Data></EventData></Event>";
    let record = SystemRecord::read(hang, "openrecord.exe", 0x1f4c).unwrap();
    assert_eq!((record.code, record.module.as_str()), (None, ""));
    assert_eq!(SystemRecord::read("<Event>", "openrecord.exe", 1), None);
    assert_eq!(SystemRecord::read("", "openrecord.exe", 1), None);
}

#[test]
fn a_run_left_without_a_crash_log_becomes_one_and_is_told_of_once() {
    let (runs, crashes) = folders("unclosed");
    let run = runs.begin("1.0.0-beta.1", 1_000, 42).unwrap();
    run.tail()
        .unwrap()
        .keep("INFO openrecord: the line before\n");
    run.doing(Breadcrumb::adding_audio_input(&InputKind::Application {
        executable: "Private Game.exe".into(),
    }));
    drop(run);
    let own = runs.begin("1.0.0-beta.1", 90_000, 43).unwrap();
    let system = |run: &LeftRun| SystemRecord::read(ERROR_1000, "openrecord.exe", run.pid + 7_970);
    assert_eq!(keep(&runs, &crashes, Some(own.own()), 99_000, &system), 1);
    let kept = crashes.since(0);
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].kind, CrashKind::Unclosed);
    assert_eq!(kept[0].unix_ms, 99_000);
    assert_eq!(kept[0].version, "1.0.0-beta.1");
    assert_eq!(
        kept[0].message,
        "the run ended without closing: adding-audio-input application-sound (heap corruption)"
    );
    assert_eq!(kept[0].location, "ntdll.dll+0x103e89");
    assert_eq!(kept[0].log, "INFO openrecord: the line before");
    assert!(kept[0].backtrace.starts_with("last sign of life after "));
    assert!(kept[0].backtrace.ends_with(
        "Windows recorded: exception 0xc0000374 (heap corruption) in ntdll.dll+0x103e89"
    ));
    let text = fs::read_to_string(&crashes.logs().unwrap()[0]).unwrap();
    assert!(!text.contains("Jane") && !text.contains("Private") && !text.contains("JANES"));
    // The next start finds nothing more of that run, and its own file
    // was left alone.
    assert_eq!(keep(&runs, &crashes, Some(own.own()), 99_500, &|_| None), 0);
    assert_eq!(crashes.since(0).len(), 1);
    assert_eq!(runs.left(None).len(), 1);
    clean(&runs);
}

#[test]
fn a_run_that_wrote_a_crash_log_is_not_told_of_twice() {
    let (runs, crashes) = folders("crashed");
    let run = runs.begin("1.0.0", 5_000, 77).unwrap();
    run.tail().unwrap().keep("WARN openrecord_audio: late\n");
    drop(run);
    let native = "Open Record crash log\nversion: 1.0.0\nsystem: windows x86_64\n\
        time (unix ms): 6000\nkind: native\ndoing: starting\nthread: audio\n\
        location: a.dll+0x10\nmessage: native crash: exception 0xc0000005 \
        (access violation, write at 0x0) in a.dll+0x10\nbacktrace:\n0: a.dll+0x10\n";
    crashes.write(native, 6_000, 77).unwrap();
    // A crash log of the same process number, from before this run.
    crashes.write(native, 4_000, 77).unwrap();
    assert_eq!(keep(&runs, &crashes, None, 9_000, &|_| None), 0);
    let kept = crashes.since(0);
    assert_eq!(kept.len(), 2);
    assert_eq!((kept[0].unix_ms, kept[0].log.as_str()), (4_000, ""));
    assert_eq!(kept[1].kind, CrashKind::Native);
    assert_eq!(kept[1].doing, Some(Breadcrumb::of(Step::Starting)));
    assert_eq!(kept[1].log, "WARN openrecord_audio: late");
    assert_eq!(kept[1].backtrace, "0: a.dll+0x10");
    assert_eq!(runs.left(None), Vec::new());
    clean(&runs);
}

#[test]
fn a_run_file_says_nothing_it_was_not_given() {
    let (runs, crashes) = folders("plain");
    drop(runs.begin("1.0.0", 1_000, 5).unwrap());
    assert_eq!(keep(&runs, &crashes, None, 2_000, &|_| None), 1);
    let kept = crashes.since(0).pop().unwrap();
    assert_eq!(kept.message, "the run ended without closing: starting");
    assert_eq!(kept.location, "(unknown)");
    assert_eq!(kept.doing, Some(Breadcrumb::default()));
    assert_eq!(kept.log, "");
    clean(&runs);
}

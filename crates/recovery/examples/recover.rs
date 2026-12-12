//! Scan a folder for recordings left by a crash and, when asked, copy
//! what can be kept to new files (ADR-0025).
//!
//! ```text
//! cargo run -p openrecord-recovery --example recover -- <folder> [--repair] [--confirmed-only]
//! ```
//!
//! Without `--repair` nothing is written. With it, every recording that
//! can be repaired (whole but not stopped cleanly, or cut or damaged) is
//! copied to `<name>.recovered.<ext>` next to it, and each copy is checked
//! against its recording byte for byte. With `--confirmed-only`, only the
//! part the journal confirms as saved to disk is copied.
//!
//! This example never removes a recording or a journal.

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use openrecord_application::cancellation::cancellation_pair;
use openrecord_application::ports::recovery::{RepairExtent, SessionScan};
use openrecord_application::services::recovery::{RecoveryService, RepairResult};
use openrecord_recovery::FileRecovery;

const USAGE: &str = "usage: recover <folder> [--repair] [--confirmed-only]

  <folder>          the folder holding the recordings (not its subfolders)
  --repair          copy what can be kept to <name>.recovered.<ext>
  --confirmed-only  with --repair, copy only what the journal confirms

Nothing is ever removed.";

fn main() -> ExitCode {
    let mut folder = None;
    let mut repair = false;
    let mut extent = RepairExtent::AllComplete;
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--repair" => repair = true,
            "--confirmed-only" => extent = RepairExtent::ConfirmedOnly,
            "-h" | "--help" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            _ if arg.starts_with('-') || folder.is_some() => {
                eprintln!("unexpected argument {arg:?}\n\n{USAGE}");
                return ExitCode::from(2);
            }
            _ => folder = Some(PathBuf::from(arg)),
        }
    }
    let Some(folder) = folder else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };

    let service = RecoveryService::new(Arc::new(FileRecovery::default()));
    let report = match service.scan(&folder, &[]) {
        Ok(report) => report,
        Err(error) => {
            eprintln!("The scan failed: {error}.");
            return ExitCode::FAILURE;
        }
    };
    print!("{report}");
    let sessions: Vec<&SessionScan> = report.repairable().collect();
    if !repair {
        if !sessions.is_empty() {
            println!(
                "\n{} {} can be copied to a new file: run again with --repair.",
                sessions.len(),
                if sessions.len() == 1 {
                    "recording"
                } else {
                    "recordings"
                }
            );
        }
        println!("\nNothing was written or removed.");
        return ExitCode::SUCCESS;
    }
    if sessions.is_empty() {
        println!("\nNothing to repair. Nothing was written or removed.");
        return ExitCode::SUCCESS;
    }

    println!();
    let (_canceller, cancel) = cancellation_pair();
    let results = service.repair(&sessions, extent, &cancel);
    for result in &results {
        println!("{result}");
        if let Ok(output) = &result.repair {
            println!("  Written: {}", output.output.display());
        }
    }
    println!(
        "\nNo recording or journal was removed: this example never discards. Keep or delete \
         the originals yourself once you have checked the copies."
    );
    if results.iter().all(RepairResult::succeeded) {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

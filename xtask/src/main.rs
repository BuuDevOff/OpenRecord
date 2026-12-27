//! Open Record repository automation.
//!
//! Usage:
//!
//! - `cargo run -p xtask -- check-architecture`
//! - `cargo run -p xtask -- check-secrets`
//! - `cargo run -p xtask -- treemap [--check]`
//! - `cargo run -p xtask -- app <folder>`
//! - `cargo run -p xtask -- camera-source [--next-to <executable or folder>]`
//! - `cargo run -p xtask -- sbom <target triple> <output file>`
//! - `cargo run -p xtask -- check-program <Windows program> ...`

#![forbid(unsafe_code)]

mod architecture;
mod camera_source;
mod metadata;
mod program;
mod sbom;
mod secrets;
mod treemap;

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "\
usage: cargo run -p xtask -- <command>

commands:
  check-architecture  check the crate layering (ADR-0002, ADR-0004)
  check-secrets       fail if a tracked file looks like a private key, a stream
                      key or a token (docs/security/fuzzing.md)
  treemap             write docs/progress/treemap.svg from TASK.md
  treemap --check     fail if docs/progress/treemap.svg is out of date
  app <folder>        build Open Record for release and put it in that folder,
                      on Windows with its camera component
  camera-source       build the Windows camera component (static C runtime) and
                      copy it into the debug and release build folders, next to
                      the app
  camera-source --next-to <executable or folder>
                      the same, copied next to that executable instead
  sbom <target triple> <output file>
                      write the CycloneDX bill of materials of the programs
                      shipped for that target (ADR-0325)
  check-program <Windows program> ...
                      fail if a program loads a library a clean Windows does not
                      have, or asks for more rights than the user's";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["check-architecture"] => check_architecture(),
        ["check-secrets"] => check_secrets(),
        ["treemap"] => treemap(false),
        ["treemap", "--check"] => treemap(true),
        ["app", folder] => camera_source::app(&repository_root(), Path::new(folder)),
        ["camera-source"] => camera_source::run(&repository_root(), None),
        ["camera-source", "--next-to", path] => {
            camera_source::run(&repository_root(), Some(Path::new(path)))
        }
        ["sbom", target, output] => write_sbom(target, Path::new(output)),
        ["check-program", programs @ ..] if !programs.is_empty() => check_programs(programs),
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

/// The repository root, one level above this crate.
fn repository_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn check_architecture() -> ExitCode {
    let manifest = repository_root().join("Cargo.toml");
    let packages = match metadata::load_workspace(&manifest) {
        Ok(packages) => packages,
        Err(error) => {
            eprintln!("error: {error}");
            return ExitCode::FAILURE;
        }
    };

    let violations = architecture::check(&packages);
    if violations.is_empty() {
        println!(
            "architecture check passed: {} workspace crates respect ADR-0002 and ADR-0004",
            packages.len()
        );
        return ExitCode::SUCCESS;
    }

    for violation in &violations {
        eprintln!("violation: {violation}");
    }
    eprintln!(
        "{} architecture violation(s); see docs/adr/0002-hexagonal-architecture.md",
        violations.len()
    );
    ExitCode::FAILURE
}

/// Scan the tracked files for private keys, stream keys and tokens.
fn check_secrets() -> ExitCode {
    let report = match secrets::scan_repository(&repository_root()) {
        Ok(report) => report,
        Err(error) => {
            eprintln!("error: {error}");
            return ExitCode::FAILURE;
        }
    };
    for finding in &report.findings {
        eprintln!("secret: {finding}");
    }
    for entry in &report.stale {
        eprintln!("stale allow list entry in xtask/src/secrets.rs: {entry}");
    }
    if report.findings.is_empty() && report.stale.is_empty() {
        println!(
            "secret scan passed: {} tracked text files hold no key or token",
            report.scanned
        );
        ExitCode::SUCCESS
    } else {
        eprintln!(
            "{} possible secret(s), {} stale allow list entry(ies); remove the secret \
             (and revoke it), or list a test fixture in xtask/src/secrets.rs",
            report.findings.len(),
            report.stale.len()
        );
        ExitCode::FAILURE
    }
}

/// Say what each of `programs` needs from Windows, and fail when one
/// cannot be shipped.
fn check_programs(programs: &[&str]) -> ExitCode {
    let mut refused = false;
    for path in programs {
        let needs = match program::read(Path::new(path)) {
            Ok(needs) => needs,
            Err(error) => {
                eprintln!("error: {error}");
                refused = true;
                continue;
            }
        };
        println!("{path}");
        println!("  loads {}", needs.libraries.join(", "));
        println!(
            "  application manifest: {}",
            if needs.manifest.is_some() {
                "yes"
            } else {
                "no"
            }
        );
        for problem in needs.problems() {
            eprintln!("  refused: {problem}");
            refused = true;
        }
    }
    if refused {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// Write the bill of materials of the programs shipped for `target`.
fn write_sbom(target: &str, output: &Path) -> ExitCode {
    let written = sbom::bill(&repository_root(), target)
        .and_then(|bill| Ok(fs::write(output, &bill).map(|()| bill.len())?));
    match written {
        Ok(bytes) => {
            println!("wrote {}: {bytes} bytes for {target}", output.display());
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Write the progress treemap, or with `check` only compare it with the
/// committed file.
fn treemap(check: bool) -> ExitCode {
    let root = repository_root();
    let task_md = match fs::read_to_string(root.join("TASK.md")) {
        Ok(text) => text,
        Err(error) => {
            eprintln!("error: cannot read TASK.md: {error}");
            return ExitCode::FAILURE;
        }
    };
    let sections = treemap::parse(&task_md);
    let svg = treemap::render(&sections);
    let output = root.join(treemap::OUTPUT);
    if check {
        return check_treemap(&output, &svg);
    }

    let written = output
        .parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| fs::write(&output, &svg));
    if let Err(error) = written {
        eprintln!("error: cannot write {}: {error}", treemap::OUTPUT);
        return ExitCode::FAILURE;
    }

    for section in &sections {
        println!(
            "{:>4}/{:<4} {:>3} %  {}",
            section.done,
            section.total,
            section.permille() / 10,
            section.title()
        );
    }
    let done: u32 = sections.iter().map(|section| section.done).sum();
    let total: u32 = sections.iter().map(|section| section.total).sum();
    let overall = treemap::permille(done, total);
    println!(
        "wrote {}: {done} of {total} checklist items done ({}.{} %)",
        treemap::OUTPUT,
        overall / 10,
        overall % 10
    );
    ExitCode::SUCCESS
}

fn check_treemap(output: &Path, svg: &str) -> ExitCode {
    let regenerate = "run `cargo run -p xtask -- treemap` and commit the result";
    match fs::read_to_string(output) {
        // Tolerate a CRLF checkout; `.gitattributes` asks for LF.
        Ok(committed) if committed.replace("\r\n", "\n") == svg => {
            println!("{} is up to date with TASK.md", treemap::OUTPUT);
            ExitCode::SUCCESS
        }
        Ok(_) => {
            eprintln!("{} is out of date; {regenerate}", treemap::OUTPUT);
            ExitCode::FAILURE
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {
            eprintln!("{} is missing; {regenerate}", treemap::OUTPUT);
            ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("error: cannot read {}: {error}", treemap::OUTPUT);
            ExitCode::FAILURE
        }
    }
}

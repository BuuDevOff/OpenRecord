//! Open Record repository automation.
//!
//! Usage: `cargo run -p xtask -- check-architecture`

#![forbid(unsafe_code)]

mod architecture;
mod metadata;

use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    if std::env::args().nth(1).as_deref() == Some("check-architecture") {
        return check_architecture();
    }
    eprintln!("usage: cargo run -p xtask -- check-architecture");
    ExitCode::from(2)
}

fn check_architecture() -> ExitCode {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("../Cargo.toml");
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

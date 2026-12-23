//! `openrecord-plugin-pack`: signs and packages a plugin for its author
//! (`docs/guide/plugin-sdk.md`).
//!
//! ```text
//! openrecord-plugin-pack new-key <seed file>
//! openrecord-plugin-pack pack <plugin.json> <seed file> <package folder> <program>...
//! openrecord-plugin-pack one-file <package folder> <file.orplugin>
//! ```
//!
//! `new-key` writes a new secret seed and prints its public key, the one
//! users put in `plugin-trust.json`. In `pack`, a program is a path, for
//! this system, or `<system>=<path>`, such as `linux-x86_64=out/notes`. A
//! component plugin has one, its `.wasm` file, for every system.
//! `one-file` writes a package made by `pack` as the one file users pick.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use openrecord_plugins::manifest::Target;
use openrecord_plugins::pack::{new_seed, one_file, pack};
use openrecord_plugins::signature::SigningKey;

const USAGE: &str = "usage:
  openrecord-plugin-pack new-key <seed file>
  openrecord-plugin-pack pack <plugin.json> <seed file> <package folder> <program>...
  openrecord-plugin-pack one-file <package folder> <file.orplugin>
A program is a path, for this system, or <system>=<path>.
A plugin whose kind is `component` has one, its component, for every system.";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let done = match args.as_slice() {
        ["new-key", seed] => new_key(Path::new(seed)),
        ["pack", description, seed, into, programs @ ..] if !programs.is_empty() => {
            package(description, seed, into, programs)
        }
        ["one-file", folder, into] => one_file(Path::new(folder), Path::new(into))
            .map(|()| (*into).to_owned())
            .map_err(|error| error.to_string()),
        _ => Err(USAGE.to_owned()),
    };
    match done {
        Ok(said) => {
            println!("{said}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

/// Write a new seed, never over a file: losing a key means asking every
/// user to trust another.
fn new_key(path: &Path) -> Result<String, String> {
    let failed = |error| format!("the seed was not written: {error}");
    let seed = new_seed().map_err(failed)?;
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .and_then(|mut file| file.write_all(&seed))
        .map_err(failed)?;
    Ok(format!(
        "public key: {}",
        SigningKey::from_seed(&seed).public_key().to_hex()
    ))
}

fn package(description: &str, seed: &str, into: &str, programs: &[&str]) -> Result<String, String> {
    let seed: [u8; 32] = std::fs::read(seed)
        .map_err(|error| format!("the seed was not read: {error}"))?
        .try_into()
        .map_err(|_| "a seed file holds 32 bytes".to_owned())?;
    let programs = programs
        .iter()
        .map(|program| program_of(program))
        .collect::<Result<Vec<_>, _>>()?;
    let key = SigningKey::from_seed(&seed);
    let folder = pack(Path::new(description), &programs, Path::new(into), &key)
        .map_err(|error| error.to_string())?;
    Ok(format!(
        "{}, signed with {}",
        folder.display(),
        key.public_key().to_hex()
    ))
}

/// `<system>=<path>`, or a path for this system.
fn program_of(text: &str) -> Result<(Target, PathBuf), String> {
    let named = text
        .split_once('=')
        .and_then(|(system, path)| Some((Target::parse(system)?, PathBuf::from(path))));
    match (named, Target::current()) {
        (Some(program), _) => Ok(program),
        (None, Some(target)) => Ok((target, PathBuf::from(text))),
        (None, None) => Err("name the program's system, such as linux-x86_64=<path>".to_owned()),
    }
}

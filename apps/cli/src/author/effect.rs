//! The files of an effect for the graphics card (ADR-0455, ADR-0468):
//! `effect.json` and the shaders it names, read as Open Record reads them.
//!
//! Nothing is drawn here. Each shader is read, checked and bounded by the code
//! that does it in the app; on Windows it is also translated for Direct3D 11.

use std::cell::RefCell;
use std::fs::File;
use std::io::Read;
use std::path::Path;

use openrecord_gpu::effect::EffectShader;
use openrecord_gpu::GpuError;
use openrecord_plugins::card_effect::{CardEffect, MAX_EFFECT_BYTES};

use crate::Failure;

/// The description of an effect in its folder and in its package.
pub const ENTRY: &str = "effect.json";

/// Its files, by their path in the package, the description first.
pub type Files = Vec<(String, Vec<u8>)>;

/// The bytes of `name`, which is no longer than Open Record takes.
fn read(folder: &Path, name: &str) -> Result<Vec<u8>, Failure> {
    let failed = |error| format!("{name} could not be read: {error}.");
    let mut path = folder.to_path_buf();
    path.extend(name.split('/'));
    let mut bytes = Vec::new();
    let file = File::open(path).map_err(failed)?;
    let mut file = file.take(MAX_EFFECT_BYTES + 1);
    file.read_to_end(&mut bytes).map_err(failed)?;
    if bytes.len() as u64 > MAX_EFFECT_BYTES {
        return Err(format!(
            "{name} is too long: {} KiB at most.",
            MAX_EFFECT_BYTES / 1024
        ));
    }
    Ok(bytes)
}

/// Whether `name`, a path in the package, leaves it.
fn leaves(name: &str) -> bool {
    name.contains(['\\', ':']) || name.split('/').any(|part| matches!(part, "" | "." | ".."))
}

/// The files of the effect in `folder`, checked.
pub fn files(folder: &Path) -> Result<Files, Failure> {
    let description = read(folder, ENTRY)?;
    let shaders = RefCell::new(Files::new());
    // Why a shader could not be read, which says more than that it was not.
    let why = RefCell::new(None);
    let effect = CardEffect::read_or_why(&description, |name| {
        let bytes = if leaves(name) {
            Err(format!(
                "{ENTRY} names `{name}`, which is not in the plugin."
            ))
        } else {
            read(folder, name)
        };
        match bytes {
            Ok(bytes) => {
                let mut shaders = shaders.borrow_mut();
                shaders.push((name.to_owned(), bytes.clone()));
                Some(bytes)
            }
            Err(error) => {
                why.replace(Some(error));
                None
            }
        }
    });
    if let Err(problem) = effect {
        return Err(why.into_inner().unwrap_or_else(|| match problem.line {
            Some(line) => format!("{ENTRY}:{line}: {}.", problem.what),
            None => format!("{ENTRY}: {}.", problem.what),
        }));
    }
    let shaders = shaders.into_inner();
    for (name, bytes) in &shaders {
        check(name, &String::from_utf8_lossy(bytes))?;
    }
    let mut files = vec![(ENTRY.to_owned(), description)];
    files.extend(shaders);
    Ok(files)
}

/// Have the shader `name` read as it will be before it is run.
fn check(name: &str, source: &str) -> Result<(), Failure> {
    let said = |error: GpuError| {
        let said = match error {
            GpuError::Invalid(said) => said,
            other => other.to_string(),
        };
        // `line 3: what`, the line being that of the file.
        let placed = said
            .strip_prefix("line ")
            .and_then(|at| at.split_once(": "));
        let (place, what) = match placed {
            Some((line, what)) if line.parse::<u32>().is_ok() => (format!("{name}:{line}"), what),
            _ => (name.to_owned(), said.as_str()),
        };
        format!("{place}: {}.", what.trim_end_matches('.'))
    };
    let shader = EffectShader::new(source).map_err(said)?;
    #[cfg(windows)]
    shader.hlsl().map_err(said)?;
    #[cfg(not(windows))]
    let _ = shader;
    Ok(())
}

#[cfg(test)]
#[path = "effect_tests.rs"]
mod tests;

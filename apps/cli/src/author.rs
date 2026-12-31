//! `or plugin new`, `key`, `check` and `pack`: what an author does, from an
//! empty folder to the file their users install.
//!
//! Checking and packing read the same [`Draft`], so what one accepts the
//! other makes.

mod effect;
mod modules;
mod script;
mod templates;

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use openrecord_domain::plugin::PluginKind;
use openrecord_plugins::manifest::Target;
use openrecord_plugins::pack::{new_seed, one_file, Draft, PackError};
use openrecord_plugins::signature::SigningKey;

pub use self::templates::new;

use self::templates::DESCRIPTION;
use crate::command::Project;
use crate::plugin::{permissions, row, say};
use crate::Failure;

/// How many bytes a secret key has.
const SEED_BYTES: usize = 32;

/// Make a secret key in the new file `path`.
pub fn key(path: &Path, out: &mut dyn Write) -> Result<(), Failure> {
    let failed = |error: std::io::Error| match error.kind() {
        std::io::ErrorKind::AlreadyExists => format!(
            "{} already exists. A key is never written over another file.",
            path.display()
        ),
        _ => format!("the key could not be written: {error}."),
    };
    let seed = new_seed().map_err(failed)?;
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
        .open(path)
        .and_then(|mut file| file.write_all(&seed))
        .map_err(failed)?;
    say(out, &format!("Your secret key is in {}.", path.display()));
    say(
        out,
        "Whoever has this file can sign plugins as you: keep it out of your\n\
         repository, and keep a copy.",
    );
    say(out, "");
    let public = SigningKey::from_seed(&seed).public_key().to_hex();
    say(out, &format!("Public key, which you can share: {public}"));
    Ok(())
}

fn read_key(path: &Path) -> Result<[u8; SEED_BYTES], Failure> {
    let bytes = fs::read(path)
        .map_err(|error| format!("the key {} could not be read: {error}.", path.display()))?;
    bytes.try_into().map_err(|_| {
        format!(
            "{} is not a secret key. Make one with `or plugin key <file>`.",
            path.display()
        )
    })
}

/// Say whether Open Record would accept the plugin of `project`.
pub fn check(project: &Project, out: &mut dyn Write) -> Result<(), Failure> {
    let draft = draft(project)?;
    describe(&draft, out);
    say(out, "Nothing wrong was found.");
    match draft.file().manifest().kind {
        PluginKind::Script => say(
            out,
            "The script was not run. TypeScript's types are for your editor or tsc to check.",
        ),
        PluginKind::Effect => say(
            out,
            "Its shaders were read as Open Record reads them. Nothing was drawn.",
        ),
        _ => {}
    }
    Ok(())
}

/// Make the file of the plugin of `project`, signed with the key in the file
/// `key`: `into`, or its usual name in the plugin's folder.
pub fn pack(
    project: &Project,
    key: &Path,
    into: Option<&Path>,
    out: &mut dyn Write,
) -> Result<(), Failure> {
    let seed = read_key(key)?;
    let draft = draft(project)?;
    if let Some((name, _)) = draft.contents().iter().find(|(_, held)| *held == seed) {
        return Err(format!(
            "{name} is your secret key. Move it out of the plugin: nothing was made."
        ));
    }
    let manifest = draft.file().manifest();
    let into = into.map_or_else(
        || {
            let name = format!("{}-{}.orplugin", manifest.id.as_str(), manifest.version);
            project.folder.join(name)
        },
        Path::to_path_buf,
    );
    let signed = Folder::new()?;
    let made = draft
        .write(&signed.0.join("package"), &SigningKey::from_seed(&seed))
        .and_then(|package| one_file(&package, &into));
    made.map_err(why_not)?;
    describe(&draft, out);
    say(out, &format!("Made {}", into.display()));
    say(
        out,
        "Install it in Open Record: Settings > Plugins > Install from a file.",
    );
    Ok(())
}

/// A folder that goes when it is no longer needed.
struct Folder(PathBuf);

impl Folder {
    /// A new one, with a name nobody can guess.
    fn new() -> Result<Self, Failure> {
        let failed = |error| format!("a temporary folder could not be made: {error}.");
        let name: String = new_seed()
            .map_err(failed)?
            .iter()
            .map(|byte| char::from(b'a' + byte % 26))
            .collect();
        let path = std::env::temp_dir().join(format!("openrecord-pack-{name}"));
        fs::create_dir(&path).map_err(failed)?;
        Ok(Self(path))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The plugin of `project`, as it would be packed.
fn draft(project: &Project) -> Result<Draft, Failure> {
    let description = project.folder.join(DESCRIPTION);
    let text = fs::read(&description).map_err(|_| {
        format!(
            "{} has no {DESCRIPTION} that can be read. Give the folder of your plugin.",
            project.folder.display()
        )
    })?;
    let kind = serde_json::from_slice::<serde_json::Value>(&text)
        .map_err(|error| format!("{DESCRIPTION} is not JSON: {error}."))?;
    if kind["kind"] == "script" {
        if !project.programs.is_empty() {
            return Err("a script has no program: leave --program out.".to_owned());
        }
        let script = script::script(&project.folder)?;
        let draft = Draft::of_script(&description, &script.entry, script.files).map_err(why_not)?;
        parse(&draft, &script.entry)?;
        return Ok(draft);
    }
    if kind["kind"] == "effect" {
        if !project.programs.is_empty() {
            return Err("an effect has no program: leave --program out.".to_owned());
        }
        let files = effect::files(&project.folder)?;
        return Draft::of_effect(&description, effect::ENTRY, files).map_err(why_not);
    }
    let programs = if project.programs.is_empty() {
        vec![built(&project.folder)?]
    } else {
        let mut programs = Vec::new();
        for (system, program) in &project.programs {
            programs.push((system.map_or_else(this_system, Ok)?, program.clone()));
        }
        programs
    };
    Draft::of_programs(&description, &programs).map_err(why_not)
}

/// Have the engine that will run the script `entry` of `draft` read it and
/// what it imports, as they are packed.
fn parse(draft: &Draft, entry: &str) -> Result<(), Failure> {
    let folder = Folder::new()?;
    // Signed with a key of nobody's: it is read here and thrown away.
    let key = SigningKey::from_seed(&[0; SEED_BYTES]);
    let package = draft
        .write(&folder.0.join("package"), &key)
        .map_err(why_not)?;
    openrecord_plugin_scripts::check(&package, entry).map_err(|error| format!("{error}."))
}

fn this_system() -> Result<Target, Failure> {
    Target::current()
        .ok_or_else(|| "name the system of the program: --program linux-x86_64=<file>.".to_owned())
}

/// The program that `cargo build --release` or `go build` made in `folder`.
fn built(folder: &Path) -> Result<(Target, PathBuf), Failure> {
    let read = |name: &str| fs::read_to_string(folder.join(name)).ok();
    let end = std::env::consts::EXE_SUFFIX;
    let (path, command) = if let Some(name) = read("Cargo.toml").as_deref().and_then(crate_name) {
        let path = Path::new("target/release").join(format!("{name}{end}"));
        (path, "cargo build --release")
    } else if let Some(name) = read("go.mod").as_deref().and_then(module_name) {
        (PathBuf::from(format!("{name}{end}")), "go build")
    } else {
        return Err("which program? Give the one you built with --program <file>.".to_owned());
    };
    let path = folder.join(path);
    if path.is_file() {
        Ok((this_system()?, path))
    } else {
        Err(format!(
            "there is no program at {}. Build it with `{command}`, or give it with --program.",
            path.display()
        ))
    }
}

/// The name of the package of a `Cargo.toml`.
fn crate_name(manifest: &str) -> Option<String> {
    let mut lines = manifest.lines().map(str::trim);
    lines.find(|line| *line == "[package]")?;
    let name = lines
        .take_while(|line| !line.starts_with('['))
        .find_map(|line| {
            line.strip_prefix("name")?
                .trim_start()
                .strip_prefix('=')
                .map(str::trim)
        })?;
    Some(name.strip_prefix('"')?.split_once('"')?.0.to_owned())
}

/// What `go build` calls the program of a `go.mod`: the last part of its
/// module, a version aside.
fn module_name(module: &str) -> Option<String> {
    let path = module
        .lines()
        .find_map(|line| line.trim().strip_prefix("module "))?;
    let path = path.split("//").next()?.trim().trim_matches('"');
    let is_version = |part: &&str| {
        part.strip_prefix('v')
            .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
    };
    path.rsplit('/')
        .find(|part| !is_version(part))
        .map(str::to_owned)
}

/// What the plugin is, and what its package holds.
fn describe(draft: &Draft, out: &mut dyn Write) {
    let manifest = draft.file().manifest();
    say(out, &format!("{} {}", manifest.name, manifest.version));
    row(out, "Publisher", &manifest.publisher);
    row(out, "Identifier", manifest.id.as_str());
    for (at, permission) in permissions(manifest).iter().enumerate() {
        row(out, if at == 0 { "Permissions" } else { "" }, permission);
    }
    for (at, (path, content)) in draft.contents().iter().enumerate() {
        let file = format!("{path} ({} bytes)", content.len());
        row(out, if at == 0 { "Files" } else { "" }, &file);
    }
    say(out, "");
}

fn why_not(error: PackError) -> Failure {
    match error {
        PackError::Description => format!(
            "{DESCRIPTION} must be a JSON object without `entry` and `files`, which are found \
             for you."
        ),
        PackError::Exists(path) => format!(
            "{} already exists. Remove it, change `plugin_version`, or give another file with \
             --out.",
            path.display()
        ),
        other => format!("{other}."),
    }
}

#[cfg(test)]
#[path = "author_tests.rs"]
mod tests;

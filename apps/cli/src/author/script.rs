//! The files of a script plugin, for its package: the script `main.js`,
//! `main.ts` or `main.lua`, those it needs, and what is in `assets`.
//!
//! Nothing else of the folder is packed: not the description, the settings
//! of an editor, a build, and above all not a secret key.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use crate::author::modules::Module;
use crate::Failure;

/// The folder whose files are all packed.
const ASSETS: &str = "assets/";
/// How a Lua file starts that only describes things to an editor, as the
/// kit's `openrecord.lua`: it is never run.
const FOR_EDITORS: &[u8] = b"---@meta";
/// More files than a package may have: a folder that is no plugin's.
const MOST_FILES: usize = 20_000;

/// A script plugin: the script that starts it and its files, by their path
/// in the package.
#[derive(Debug)]
pub struct Script {
    pub entry: String,
    pub files: Vec<(String, Vec<u8>)>,
}

/// The files of `folder` by their path in it, with `/`. Those whose name
/// starts with a dot, links and what is installed or built are left out.
fn files_in(folder: &Path) -> Result<BTreeSet<String>, Failure> {
    let failed = |path: &Path, error| format!("{} could not be read: {error}.", path.display());
    let mut found = BTreeSet::new();
    let mut folders = vec![(folder.to_path_buf(), String::new())];
    while let Some((path, inside)) = folders.pop() {
        for entry in fs::read_dir(&path).map_err(|error| failed(&path, error))? {
            let entry = entry.map_err(|error| failed(&path, error))?;
            let kind = entry
                .file_type()
                .map_err(|error| failed(&entry.path(), error))?;
            let name = entry.file_name();
            let Some(name) = name.to_str().filter(|name| !name.starts_with('.')) else {
                continue;
            };
            let name = format!("{inside}{name}");
            if kind.is_dir() && !name.ends_with("node_modules") {
                folders.push((entry.path(), format!("{name}/")));
            } else if kind.is_file() {
                found.insert(name);
            }
            if found.len() > MOST_FILES {
                return Err(format!("{} has too many files.", folder.display()));
            }
        }
    }
    Ok(found)
}

fn read(folder: &Path, name: &str) -> Result<Vec<u8>, Failure> {
    fs::read(folder.join(name)).map_err(|error| format!("{name} could not be read: {error}."))
}

fn read_text(folder: &Path, name: &str) -> Result<String, Failure> {
    let text = String::from_utf8(read(folder, name)?)
        .map_err(|_| format!("{name} is not a UTF-8 text."))?;
    Ok(match text.strip_prefix('\u{feff}') {
        Some(text) => text.to_owned(),
        None => text,
    })
}

/// Whether `name` ends as a script Open Record runs or packs.
fn is(name: &str, end: &str) -> bool {
    Path::new(name)
        .extension()
        .is_some_and(|extension| extension == end)
}

/// Where `name` is in the package: a `.ts` file becomes a `.js` one.
fn packed_name(name: &str) -> String {
    name.strip_suffix(".ts")
        .map_or_else(|| name.to_owned(), |name| format!("{name}.js"))
}

/// The path in the plugin of `import`, written in a file of `inside`: none
/// when it leaves the plugin.
fn followed(inside: &[&str], import: &str) -> Option<String> {
    let mut parts = inside.to_vec();
    for part in import.split('/') {
        match part {
            "." | "" => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// The file of `files` that `import`, written in `from`, means: itself, or
/// with its ending left out, or the `.ts` file a `.js` one is made from.
fn found(files: &BTreeSet<String>, from: &str, import: &str) -> Result<String, Failure> {
    if !(import.starts_with("./") || import.starts_with("../")) {
        return Err(format!(
            "{from} imports `{import}`. A script can import only `openrecord` and the plugin's \
             own files, by a path that starts with `./`."
        ));
    }
    let inside: Vec<&str> = from.split('/').collect();
    let path = followed(&inside[..inside.len() - 1], import)
        .ok_or_else(|| format!("{from} imports `{import}`, which is outside the plugin."))?;
    let mut tried = vec![path.clone()];
    if let Some(name) = path.strip_suffix(".js") {
        tried.push(format!("{name}.ts"));
    }
    for end in [".ts", ".js", "/index.ts", "/index.js"] {
        tried.push(format!("{path}{end}"));
    }
    tried
        .into_iter()
        .find(|name| files.contains(name) && (is(name, "ts") || is(name, "js")))
        .ok_or_else(|| {
            format!(
                "{from} imports `{import}`, and the plugin has no such script. Capital letters \
                 count."
            )
        })
}

/// `to`, a path in the plugin, as a file of the folder of `from` imports it.
fn relative(from: &str, to: &str) -> String {
    let from: Vec<&str> = from.split('/').collect();
    let to: Vec<&str> = to.split('/').collect();
    let from = &from[..from.len() - 1];
    let shared = from
        .iter()
        .zip(&to[..to.len() - 1])
        .take_while(|(a, b)| a == b)
        .count();
    let up = "../".repeat(from.len() - shared);
    let start = if up.is_empty() { "./" } else { &up };
    format!("{start}{}", to[shared..].join("/"))
}

/// The script `entry` and every one it imports, as JavaScript.
fn javascript(
    folder: &Path,
    entry: &str,
    files: &BTreeSet<String>,
) -> Result<BTreeMap<String, Vec<u8>>, Failure> {
    let mut packed: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut read_once = BTreeSet::from([entry.to_owned()]);
    let mut left = vec![entry.to_owned()];
    while let Some(name) = left.pop() {
        let module = Module::read(&read_text(folder, &name)?, &name)?;
        let code = module.linked(|import| {
            let file = found(files, &name, import)?;
            let path = relative(&name, &packed_name(&file));
            if read_once.insert(file.clone()) {
                left.push(file);
            }
            Ok(path)
        })?;
        let into = packed_name(&name);
        if packed.insert(into.clone(), code.into_bytes()).is_some() {
            return Err(format!(
                "{name} and another file would both be {into} in the package. Rename one."
            ));
        }
    }
    Ok(packed)
}

/// Read the script plugin in `folder`.
pub fn script(folder: &Path) -> Result<Script, Failure> {
    let files = files_in(folder)?;
    let mains: Vec<&str> = ["main.ts", "main.js", "main.lua"]
        .into_iter()
        .filter(|name| files.contains(*name))
        .collect();
    let main = match mains.as_slice() {
        [main] => *main,
        [] => return Err("the plugin has no main.ts, main.js or main.lua.".to_owned()),
        several => {
            return Err(format!(
                "the plugin has several scripts to start with: {}. Keep one.",
                several.join(", ")
            ))
        }
    };
    let mut packed = if is(main, "lua") {
        let mut scripts = BTreeMap::new();
        for name in files.iter().filter(|name| is(name, "lua")) {
            let script = read(folder, name)?;
            if !script.starts_with(FOR_EDITORS) {
                scripts.insert(name.clone(), script);
            }
        }
        scripts
    } else {
        javascript(folder, main, &files)?
    };
    for name in files.iter().filter(|name| name.starts_with(ASSETS)) {
        if is(name, "seed") {
            return Err(format!(
                "{name} looks like a secret key, and everything in {ASSETS} goes to your users. \
                 Move it out of the plugin."
            ));
        }
        if !packed.contains_key(name) {
            packed.insert(name.clone(), read(folder, name)?);
        }
    }
    Ok(Script {
        entry: packed_name(main),
        files: packed.into_iter().collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_import_leads_to_its_file_and_is_written_as_the_package_has_it() {
        let files: BTreeSet<String> = [
            "main.ts",
            "lib/a.ts",
            "lib/b.js",
            "lib/deep/index.ts",
            "lib/names.json",
        ]
        .map(str::to_owned)
        .into();
        for (from, import, file, written) in [
            ("main.ts", "./lib/a", "lib/a.ts", "./lib/a.js"),
            ("main.ts", "./lib/a.js", "lib/a.ts", "./lib/a.js"),
            ("main.ts", "./lib/a.ts", "lib/a.ts", "./lib/a.js"),
            ("lib/a.ts", "./b", "lib/b.js", "./b.js"),
            ("lib/a.ts", "./deep", "lib/deep/index.ts", "./deep/index.js"),
            ("lib/deep/index.ts", "../b.js", "lib/b.js", "../b.js"),
            (
                "lib/deep/index.ts",
                "../../main",
                "main.ts",
                "../../main.js",
            ),
        ] {
            assert_eq!(found(&files, from, import).unwrap(), file);
            assert_eq!(relative(from, &packed_name(file)), written);
        }
        for (import, said) in [
            ("lodash", "only `openrecord`"),
            ("/lib/a", "only `openrecord`"),
            ("https://example.org/a.js", "only `openrecord`"),
            ("../a", "outside the plugin"),
            ("./lib/A", "no such script"),
            ("./lib/names.json", "no such script"),
        ] {
            let wrong = found(&files, "main.ts", import).unwrap_err();
            assert!(wrong.contains(said), "{wrong}");
        }
    }
}

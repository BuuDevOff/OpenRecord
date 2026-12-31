//! `or plugin new`: a plugin that works, from a template.
//!
//! The templates are those of `templates/plugins`, put in `or` when it is
//! built. Each is a whole plugin with an identifier, a title and a
//! publisher of its own, which are replaced by the author's.

use std::fs;
use std::io::Write;
use std::path::Path;

use openrecord_domain::plugin::{
    PluginId, PluginKind, PluginLimits, PluginManifest, PluginVersion, VersionRange,
};
use openrecord_plugins::compatibility::HOST_API_VERSION;

use crate::command::NewPlugin;
use crate::plugin::say;
use crate::Failure;

/// Every file of every template: its language, its kind, its path in the
/// template and its text.
static TEMPLATES: &[(&str, &str, &str, &str)] = include!(concat!(env!("OUT_DIR"), "/templates.rs"));

/// What the description of a plugin is called in its folder.
pub const DESCRIPTION: &str = "plugin.json";

/// The module of the Go kit.
const GO_KIT: &str = "github.com/BuuDevOff/OpenRecord/sdk/go";

/// The words of a folder's name that a program, an identifier and a module
/// may all be called: lower-case letters, digits and `-`, a letter first.
fn plain_name(folder: &str) -> String {
    let mut plain = String::new();
    for c in folder.chars() {
        if c.is_ascii_alphanumeric() {
            plain.push(c.to_ascii_lowercase());
        } else if !plain.is_empty() && !plain.ends_with('-') {
            plain.push('-');
        }
    }
    plain.truncate(48);
    let plain = plain.trim_end_matches('-');
    if plain.starts_with(|c: char| c.is_ascii_lowercase()) {
        plain.to_owned()
    } else {
        format!("plugin-{plain}").trim_end_matches('-').to_owned()
    }
}

/// `my-widget` as a title: `My widget`.
fn title(folder: &str) -> String {
    let words: Vec<&str> = folder
        .split(|c: char| matches!(c, '-' | '_' | '.') || c.is_whitespace())
        .filter(|word| !word.is_empty())
        .collect();
    let words = words.join(" ");
    let mut letters = words.chars();
    letters
        .next()
        .map_or_default(|first| first.to_uppercase().chain(letters).collect())
}

/// The names of a plugin, a template's or the author's.
struct Names {
    id: String,
    name: String,
    publisher: String,
    /// What its program or its module is called.
    program: String,
}

impl Names {
    fn of(new: &NewPlugin, folder: &str) -> Result<Self, Failure> {
        let program = plain_name(folder);
        let names = Self {
            id: new
                .id
                .clone()
                .unwrap_or_else(|| format!("org.example.{program}")),
            name: new.name.clone().unwrap_or_else(|| title(folder)),
            publisher: new
                .publisher
                .clone()
                .unwrap_or_else(|| "Example".to_owned()),
            program,
        };
        let id = PluginId::parse(&names.id).map_err(|error| format!("{error}."))?;
        PluginManifest {
            id,
            name: names.name.clone(),
            version: PluginVersion::new(1, 0, 0),
            publisher: names.publisher.clone(),
            license: "MIT".to_owned(),
            kind: PluginKind::MediaProcess,
            host_api: VersionRange::compatible_with(HOST_API_VERSION),
            capabilities: Vec::new(),
            limits: PluginLimits::DEFAULT,
        }
        .validate()
        .map_err(|error| format!("{error}. Give another with --name or --publisher."))?;
        Ok(names)
    }

    /// Those of the template of `language` and `kind`, whose description is
    /// `description`.
    fn of_template(kind: &str, description: &str) -> Result<Self, Failure> {
        let json: serde_json::Value = serde_json::from_str(description)
            .map_err(|_| "this template is damaged. Install Open Record again.")?;
        let text = |key: &str| json[key].as_str().unwrap_or_default().to_owned();
        Ok(Self {
            id: text("id"),
            name: text("name"),
            publisher: text("publisher"),
            program: format!("example-{kind}"),
        })
    }

    /// `text`, a file of the template `self`, with `new` in its place.
    fn replaced(&self, new: &Self, path: &str, text: &str) -> String {
        let text = text.replace(&self.id, &new.id);
        if path == DESCRIPTION {
            let json = |text: &str| serde_json::Value::from(text).to_string();
            return text
                .replacen(&json(&self.name), &json(&new.name), 1)
                .replacen(&json(&self.publisher), &json(&new.publisher), 1);
        }
        if path == "go.mod" {
            return go_module(&new.program, &text);
        }
        if path == ".gitignore" {
            // Where `go build` puts the program, in the folder itself.
            let built = format!("/build\n/{0}\n/{0}.exe\n", new.program);
            return text.replace("/build\n", &built);
        }
        text.replace(&self.program, &new.program)
    }
}

/// The `go.mod` of `program`. The one of a template, `text`, takes the kit
/// from the folder beside it: `go get` adds the published one.
fn go_module(program: &str, text: &str) -> String {
    let version = text
        .lines()
        .find(|line| line.starts_with("go "))
        .unwrap_or("go 1.24");
    format!("module example.org/{program}\n\n{version}\n")
}

/// The languages there are templates in, or the kinds in `language`.
fn listed(language: Option<&str>) -> String {
    let mut words: Vec<&str> = TEMPLATES
        .iter()
        .filter(|(its, ..)| language.is_none_or(|language| *its == language))
        .map(|(its, kind, ..)| if language.is_some() { *kind } else { *its })
        .collect();
    words.sort_unstable();
    words.dedup();
    words.join(", ")
}

/// The files of a template, by path.
fn template(language: &str, kind: &str) -> Result<Vec<(&'static str, &'static str)>, Failure> {
    let files: Vec<_> = TEMPLATES
        .iter()
        .filter(|(its, does, ..)| *its == language && *does == kind)
        .map(|&(_, _, path, text)| (path, text))
        .collect();
    if !files.is_empty() {
        return Ok(files);
    }
    if TEMPLATES.iter().any(|(its, ..)| *its == language) {
        let kinds = listed(Some(language));
        return Err(format!(
            "there is no `{kind}` template in {language}. There are: {kinds}."
        ));
    }
    let languages = listed(None);
    Err(format!(
        "there is no template in `{language}`. There are: {languages}."
    ))
}

/// Start the plugin `new`.
pub fn new(new: &NewPlugin, out: &mut dyn Write) -> Result<(), Failure> {
    let files = template(&new.language, &new.kind)?;
    let description = files
        .iter()
        .find(|(path, _)| *path == DESCRIPTION)
        .map_or("", |(_, text)| *text);
    let folder = std::path::absolute(&new.folder)
        .map_err(|error| format!("this path cannot be read: {error}."))?;
    let called = folder
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .ok_or("give the plugin a folder of its own.")?;
    let names = Names::of(new, &called)?;
    let sample = Names::of_template(&new.kind, description)?;
    make_empty(&folder)?;
    for (path, text) in &files {
        let file = folder.join(path);
        file.parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| fs::write(&file, sample.replaced(&names, path, text)))
            .map_err(|error| format!("{} could not be written: {error}.", file.display()))?;
    }
    said(new, &names, &files, out);
    Ok(())
}

/// Make `folder`, or take it as it is when it is empty.
fn make_empty(folder: &Path) -> Result<(), Failure> {
    let failed = |error| format!("{} could not be made: {error}.", folder.display());
    if folder.exists() && !folder.is_dir() {
        return Err(format!("{} is a file.", folder.display()));
    }
    fs::create_dir_all(folder).map_err(failed)?;
    if fs::read_dir(folder).map_err(failed)?.next().is_some() {
        return Err(format!(
            "{} is not empty. Give a new folder: nothing was changed.",
            folder.display()
        ));
    }
    Ok(())
}

/// A path as it is typed in a command.
fn typed(path: &Path) -> String {
    let path = path.display().to_string();
    if path.contains(char::is_whitespace) {
        format!("\"{path}\"")
    } else {
        path
    }
}

/// What was made, and the next two commands.
fn said(new: &NewPlugin, names: &Names, files: &[(&str, &str)], out: &mut dyn Write) {
    let folder = typed(&new.folder);
    say(out, &format!("Made {} in {folder}:", names.name));
    for (path, _) in files {
        say(out, &format!("  {path}"));
    }
    say(out, "");
    if new.id.is_none() || new.publisher.is_none() {
        say(
            out,
            &format!(
                "Before you share it, put your own names in {DESCRIPTION}. It has the \
                 identifier\n{} and the publisher {}.",
                names.id, names.publisher
            ),
        );
        if matches!(new.language.as_str(), "rust" | "go") {
            say(out, "The identifier is in the source code too.");
        }
        say(out, "");
    }
    match new.language.as_str() {
        "rust" => say(out, "Build it with `cargo build --release` in its folder."),
        "go" => {
            say(out, "Get the kit and build it, in its folder:");
            say(out, &format!("  go get {GO_KIT}@main"));
            say(out, "  go build");
        }
        "wgsl" => {
            say(
                out,
                "Change main.wgsl and effect.json, and look for mistakes with:",
            );
            say(out, &format!("  or plugin check {folder}"));
        }
        _ => {}
    }
    say(
        out,
        "Then make your key, unless you have one, and the file to install:",
    );
    say(out, "  or plugin key publisher.seed");
    say(
        out,
        &format!("  or plugin pack {folder} --key publisher.seed"),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_s_name_makes_names_that_are_accepted() {
        for (folder, program, name) in [
            ("my-widget", "my-widget", "My widget"),
            ("Mon Compteur_2", "mon-compteur-2", "Mon Compteur 2"),
            ("3d", "plugin-3d", "3d"),
            ("--été--", "t", "Été"),
            ("日本", "plugin", "日本"),
        ] {
            assert_eq!(plain_name(folder), program);
            assert_eq!(title(folder), name);
            assert!(PluginId::parse(&format!("org.example.{program}")).is_ok());
        }
    }

    #[test]
    fn every_template_has_a_description_and_keeps_the_key_out_of_git() {
        let of = |language: &str| {
            let mut kinds: Vec<_> = TEMPLATES
                .iter()
                .filter(|(its, ..)| *its == language)
                .map(|(_, kind, ..)| *kind)
                .collect();
            kinds.dedup();
            kinds
        };
        for language in listed(None).split(", ") {
            for kind in of(language) {
                let files = template(language, kind).unwrap();
                let text = |wanted: &str| {
                    let file = files.iter().find(|(path, _)| *path == wanted);
                    file.unwrap_or_else(|| panic!("{language}/{kind}/{wanted}"))
                        .1
                };
                assert!(text(".gitignore").lines().any(|line| line == "*.seed"));
                let main = match language {
                    "rust" => "src/main.rs".to_owned(),
                    language => format!("main.{language}"),
                };
                assert!(text(&main).len() > 100, "{language}/{kind}");
                let names = Names::of_template(kind, text(DESCRIPTION)).unwrap();
                assert!(PluginId::parse(&names.id).is_ok(), "{language}/{kind}");
            }
        }
        assert_eq!(of("rust").len(), 5);
    }
}

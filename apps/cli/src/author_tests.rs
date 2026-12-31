//! `or plugin new`, `key`, `check` and `pack` on folders of the test.

use openrecord_plugins::compatibility::HOST_API_VERSION;
use openrecord_plugins::package::{glance, CheckedPackage, Checks, Unvouched};
use openrecord_plugins::trust::TrustStore;

use super::*;
use crate::command::NewPlugin;

struct Rig(PathBuf);

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Rig {
    fn new(test: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("openrecord-author-{test}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        Self(root)
    }

    fn write(&self, name: &str, content: impl AsRef<[u8]>) -> PathBuf {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, content).unwrap();
        path
    }

    /// A template in the folder `folder`.
    fn start(&self, folder: &str, language: &str, kind: &str) -> Result<String, Failure> {
        let new = NewPlugin {
            folder: self.0.join(folder),
            language: language.into(),
            kind: kind.into(),
            id: None,
            name: None,
            publisher: Some("Zoé \"Z\" Martin".into()),
        };
        said(|out| super::new(&new, out))
    }

    fn key(&self) -> PathBuf {
        let path = self.0.join("publisher.seed");
        if !path.exists() {
            said(|out| key(&path, out)).unwrap();
        }
        path
    }

    fn project(&self, folder: &str) -> Project {
        Project {
            folder: self.0.join(folder),
            programs: Vec::new(),
        }
    }

    fn pack(&self, project: &Project) -> Result<String, Failure> {
        said(|out| pack(project, &self.key(), None, out))
    }
}

fn said(command: impl FnOnce(&mut dyn Write) -> Result<(), Failure>) -> Result<String, Failure> {
    let mut out = Vec::new();
    command(&mut out)?;
    Ok(String::from_utf8(out).unwrap())
}

/// What Open Record reads of the package `file`.
fn read_package(file: &Path) -> CheckedPackage {
    let checks = Checks {
        trust: &TrustStore::default(),
        index: None,
        unvouched: Unvouched::Show,
        host_api: HOST_API_VERSION,
        target: Target::current(),
    };
    glance(file, &checks).unwrap()
}

#[test]
fn a_key_is_made_once_and_never_shown() {
    let rig = Rig::new("key");
    let path = rig.0.join("mine.seed");
    let text = said(|out| key(&path, out)).unwrap();
    let seed = read_key(&path).unwrap();
    let public = SigningKey::from_seed(&seed).public_key().to_hex();
    assert!(text.contains(&public), "{text}");
    let long = |word: &&str| word.len() == 64;
    assert_eq!(text.split_whitespace().filter(long).count(), 1, "{text}");
    let again = said(|out| key(&path, out)).unwrap_err();
    assert!(again.contains("already exists"), "{again}");
    assert_eq!(read_key(&path).unwrap(), seed);
}

#[test]
fn a_program_goes_from_a_template_to_a_file_open_record_reads() {
    let rig = Rig::new("program");
    let text = rig.start("My Widget", "rust", "widget").unwrap();
    for part in [
        "Made My Widget in",
        "org.example.my-widget",
        "cargo build --release",
        "or plugin key publisher.seed",
        "or plugin pack \"",
    ] {
        assert!(text.contains(part), "{part} in {text}");
    }
    let main = fs::read_to_string(rig.0.join("My Widget/src/main.rs")).unwrap();
    assert!(main.contains("\"org.example.my-widget\""), "{main}");
    // It builds the kit alone, not the plugin host (ADR-0456).
    let cargo = fs::read_to_string(rig.0.join("My Widget/Cargo.toml")).unwrap();
    assert!(
        cargo.contains("openrecord-plugin-kit = { git = "),
        "{cargo}"
    );
    assert!(!cargo.contains("openrecord-plugins"), "{cargo}");

    // Not built yet.
    let project = rig.project("My Widget");
    let error = said(|out| check(&project, out)).unwrap_err();
    assert!(error.contains("cargo build --release"), "{error}");

    let end = std::env::consts::EXE_SUFFIX;
    let program = format!("My Widget/target/release/my-widget{end}");
    rig.write(&program, "a program");
    let text = said(|out| check(&project, out)).unwrap();
    assert!(text.contains("Nothing wrong was found."), "{text}");
    let text = rig.pack(&project).unwrap();
    assert!(text.contains("provide a video source"), "{text}");
    let file = rig.0.join("My Widget/org.example.my-widget-1.0.0.orplugin");
    let package = read_package(&file);
    let manifest = package.file.manifest();
    assert_eq!(manifest.name, "My Widget");
    assert_eq!(manifest.publisher, "Zoé \"Z\" Martin");
    // The same version is not made over the first.
    let again = rig.pack(&project).unwrap_err();
    assert!(again.contains("already exists"), "{again}");
}

#[test]
fn an_effect_goes_from_the_template_to_a_file_open_record_reads() {
    let rig = Rig::new("effect");
    let text = rig.start("My Glow", "wgsl", "effect").unwrap();
    assert!(text.contains("or plugin check \""), "{text}");
    let project = rig.project("My Glow");
    let text = said(|out| check(&project, out)).unwrap();
    assert!(text.contains("Nothing was drawn."), "{text}");
    rig.pack(&project).unwrap();
    let package = read_package(&rig.0.join("My Glow/org.example.my-glow-1.0.0.orplugin"));
    assert_eq!(package.file.manifest().kind, PluginKind::Effect);
    assert_eq!(package.entry.as_str(), "effect.json");

    // The entry may be written: an effect has no other. Another is refused.
    let path = rig.0.join("My Glow/plugin.json");
    let description = fs::read_to_string(&path).unwrap();
    for (entry, taken) in [("effect.json", true), ("main.wgsl", false)] {
        let entry = format!("{{\"entry\": {{\"any\": \"{entry}\"}},");
        fs::write(&path, description.replacen('{', &entry, 1)).unwrap();
        assert_eq!(said(|out| check(&project, out)).is_ok(), taken, "{entry}");
    }
    fs::write(&path, description).unwrap();

    let shader = fs::read_to_string(rig.0.join("My Glow/main.wgsl")).unwrap();
    rig.write(
        "My Glow/main.wgsl",
        &shader.replace("picture(uv)", "photo(uv)"),
    );
    let line = shader.lines().position(|line| line.contains("picture(uv)"));
    let line = line.unwrap() + 1;
    let error = said(|out| check(&project, out)).unwrap_err();
    assert!(error.starts_with(&format!("main.wgsl:{line}: ")), "{error}");
    let mut project = project;
    project.programs.push((None, rig.key()));
    assert!(said(|out| check(&project, out)).is_err());
}

#[test]
fn a_plugin_in_go_takes_the_kit_that_is_published() {
    let rig = Rig::new("go");
    let text = rig.start("notes", "go", "widget").unwrap();
    let get = "go get github.com/BuuDevOff/OpenRecord/sdk/go@main";
    assert!(text.contains(get) && text.contains("go build"), "{text}");
    let read = |name: &str| fs::read_to_string(rig.0.join("notes").join(name)).unwrap();
    let module = read("go.mod");
    assert!(module.starts_with("module example.org/notes\n\ngo 1."));
    assert!(!module.contains("replace"), "{module}");
    assert!(read("main.go").contains("\"org.example.notes\""));
    assert!(read(".gitignore").contains("\n/notes.exe\n"));
    // What `go build` makes there is what is packed.
    let program = format!("notes/notes{}", std::env::consts::EXE_SUFFIX);
    rig.write(&program, "a program");
    let text = rig.pack(&rig.project("notes")).unwrap();
    assert!(text.contains("(9 bytes)"), "{text}");
}

#[test]
fn programs_of_several_systems_are_given_by_name() {
    let rig = Rig::new("systems");
    rig.start("notes", "rust", "source").unwrap();
    let mut project = rig.project("notes");
    for (system, name) in [
        ("windows-x86_64", "win/notes.exe"),
        ("linux-x86_64", "out/notes"),
    ] {
        let program = rig.write(name, name);
        project.programs.push((Target::parse(system), program));
    }
    let text = said(|out| check(&project, out)).unwrap();
    assert!(
        text.contains("bin/windows-x86_64/notes.exe") && text.contains("bin/linux-x86_64/notes"),
        "{text}"
    );
}

#[test]
fn a_folder_with_files_and_a_template_that_is_not_there_change_nothing() {
    let rig = Rig::new("refused");
    let kept = rig.write("mine/notes.txt", "mine");
    let error = rig.start("mine", "rust", "widget").unwrap_err();
    assert!(error.contains("is not empty"), "{error}");
    assert_eq!(fs::read_dir(kept.parent().unwrap()).unwrap().count(), 1);
    for (language, kind, part) in [
        ("rust", "theme", "audio-effect, destination, source"),
        ("cobol", "widget", "rust"),
    ] {
        let error = rig.start("other", language, kind).unwrap_err();
        assert!(error.contains(part), "{error}");
        assert!(!rig.0.join("other").exists());
    }
    let new = NewPlugin {
        folder: rig.0.join("other"),
        language: "rust".into(),
        kind: "widget".into(),
        id: Some("Mine".into()),
        name: None,
        publisher: None,
    };
    assert!(said(|out| super::new(&new, out)).is_err());
    assert!(!rig.0.join("other").exists());
}

#[test]
fn the_secret_key_is_never_packed() {
    let rig = Rig::new("seed");
    rig.start("notes", "rust", "widget").unwrap();
    let mut project = rig.project("notes");
    project.programs.push((None, rig.key()));
    let error = rig.pack(&project).unwrap_err();
    assert!(error.contains("is your secret key"), "{error}");
    let left = fs::read_dir(&project.folder).unwrap();
    assert!(left
        .flatten()
        .all(|entry| !entry.path().to_string_lossy().ends_with(".orplugin")));
}

#[test]
fn the_name_of_a_program_is_read_where_its_build_reads_it() {
    let cargo = "# name = \"no\"\n[package]\nversion = \"1\"\nname = \"notes\" # yes\n[lib]\n";
    assert_eq!(crate_name(cargo).as_deref(), Some("notes"));
    assert_eq!(crate_name("[lib]\nname = \"notes\"\n"), None);
    for (module, name) in [
        ("module example.org/me/notes\n\ngo 1.24\n", "notes"),
        ("// mine\nmodule notes // yes\n", "notes"),
        ("module example.org/notes/v2\n", "notes"),
    ] {
        assert_eq!(module_name(module).as_deref(), Some(name));
    }
}

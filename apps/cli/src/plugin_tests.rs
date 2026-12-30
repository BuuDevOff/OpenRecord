//! `or plugin` on a folder of the test: no network and nothing of the
//! user's.

use std::ffi::OsString;

use openrecord_domain::plugin::{PluginId, PluginLimits, PluginVersion, VersionRange};
use openrecord_plugins::manifest::{encode, Entry, PackageFile, PackagePath};
use openrecord_plugins::pack::one_file;
use openrecord_plugins::package::write_package;
use openrecord_plugins::signature::SigningKey;

use super::*;

const PAGE: &str = "https://github.com/example/notes";
const FILE: &str = "https://github.com/example/notes/releases/download/v1/notes.orplugin";

/// GitHub: one page, whose package is a file of the test.
struct GitHub(PathBuf);

impl Releases for GitHub {
    fn find(&self, link: &str) -> Result<String, FindError> {
        if link == PAGE {
            Ok(FILE.to_owned())
        } else {
            Err(FindError::NotFound)
        }
    }

    fn save(&self, address: &str, _: u64, into: &Path) -> Result<(), FolderError> {
        assert_eq!(address, FILE);
        fs::copy(&self.0, into).map_err(|_| FolderError::Storage)?;
        Ok(())
    }
}

struct Rig {
    root: PathBuf,
    plugins: Plugins,
}

impl Rig {
    fn new(test: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("openrecord-or-{test}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let plugins = Plugins::of(&root.join("config"));
        Self { root, plugins }
    }

    /// A package folder of the plugin `id`, titled `name`, unsigned or not.
    fn package(&self, id: &str, name: &str, minor: u32, key: Option<&SigningKey>) -> PathBuf {
        let manifest = PluginManifest {
            id: PluginId::parse(id).unwrap(),
            name: name.into(),
            version: PluginVersion::new(1, minor, 0),
            publisher: "Example".into(),
            license: "MIT".into(),
            kind: PluginKind::MediaProcess,
            host_api: VersionRange::compatible_with(HOST_API_VERSION),
            capabilities: vec![Capability::Notify, Capability::ReadChat],
            limits: PluginLimits::DEFAULT,
        };
        let entry = PackagePath::parse("bin/run").unwrap();
        let entry = Entry::PerTarget(vec![(Target::current().unwrap(), entry)]);
        let files = [PackageFile::of("bin/run", b"program").unwrap()];
        let folder = self.root.join(format!("{id}-{minor}"));
        let manifest = encode(&manifest, &entry, &files);
        write_package(&folder, &manifest, &[("bin/run", b"program")], key).unwrap();
        folder
    }

    fn add(&self, what: &OsStr) -> Result<String, Failure> {
        self.run(|plugins, out| plugins.add(what, &GitHub(self.root.join("notes.orplugin")), out))
    }

    fn delete(&self, what: impl Into<OsString>) -> Result<String, Failure> {
        self.run(|plugins, out| plugins.delete(&what.into(), out))
    }

    fn list(&self) -> String {
        self.run(Plugins::list).unwrap()
    }

    fn run(
        &self,
        command: impl FnOnce(&Plugins, &mut dyn Write) -> Result<(), Failure>,
    ) -> Result<String, Failure> {
        let mut out = Vec::new();
        command(&self.plugins, &mut out)?;
        Ok(String::from_utf8(out).unwrap())
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn a_folder_is_added_shown_and_deleted_by_any_of_its_names() {
    let rig = Rig::new("folder");
    assert!(rig.list().contains("not added any plugin"));
    let folder = rig.package("org.example.notes", "My Notes", 0, None);
    let said = rig.add(folder.as_os_str()).unwrap();
    for part in [
        "My Notes 1.0.0",
        "org.example.notes",
        "as a program, with your rights",
        "show notifications",
        "read your chat",
        "Warning: the registry has not checked this plugin",
        "Added to the Marketplace.",
    ] {
        assert!(said.contains(part), "{part} in {said}");
    }
    let mut with_end = folder.clone().into_os_string();
    with_end.push("/");
    for name in [
        "my notes".into(),
        "org.example.notes".into(),
        folder.clone().into_os_string(),
        with_end,
    ] {
        assert!(rig.list().contains(&folder.display().to_string()));
        assert_eq!(
            rig.delete(name).unwrap(),
            "Removed My Notes from the Marketplace.\n"
        );
        assert!(rig.list().contains("not added any plugin"));
        rig.add(folder.as_os_str()).unwrap();
    }
    // Gone from the disk, it can still be taken out by its path.
    fs::remove_dir_all(&folder).unwrap();
    rig.delete(folder).unwrap();
}

#[test]
fn a_link_is_added_with_its_file_and_deleted_however_it_is_written() {
    let rig = Rig::new("link");
    let key = SigningKey::from_seed(&[9; 32]);
    let folder = rig.package("org.example.notes", "Notes", 0, Some(&key));
    let file = rig.root.join("notes.orplugin");
    one_file(&folder, &file).unwrap();
    let said = rig.add(PAGE.as_ref()).unwrap();
    assert!(said.contains("Warning:") && said.contains(PAGE), "{said}");
    let list = added::load(&rig.plugins.0).unwrap();
    let Origin::Web { page, file: kept } = &list[0].origin else {
        panic!("from the web")
    };
    assert_eq!((page.as_str(), kept.url.as_str()), (PAGE, FILE));
    assert!(kept.is(&file), "its size and hash are those of the file");
    for link in [
        "github.com/Example/Notes/",
        "https://github.com/example/notes.git",
        FILE,
    ] {
        rig.delete(link).unwrap();
        rig.add(PAGE.as_ref()).unwrap();
    }
    let error = rig
        .add("https://github.com/example/none".as_ref())
        .unwrap_err();
    assert!(error.contains("no such public repository"), "{error}");
}

#[test]
fn a_plugin_added_again_takes_its_own_place() {
    let rig = Rig::new("again");
    for minor in [0, 1] {
        let folder = rig.package("org.example.notes", "Notes", minor, None);
        let said = rig.add(folder.as_os_str()).unwrap();
        assert_eq!(said.contains("Updated in the Marketplace."), minor == 1);
    }
    let list = rig.list();
    assert!(
        list.starts_with("Notes 1.1.0\n") && !list.contains("1.0.0"),
        "{list}"
    );
}

#[test]
fn a_title_two_plugins_have_deletes_neither() {
    let rig = Rig::new("twins");
    for id in ["org.example.one", "org.example.two"] {
        let folder = rig.package(id, "Notes", 0, None);
        rig.add(folder.as_os_str()).unwrap();
    }
    let error = rig.delete("Notes").unwrap_err();
    assert!(error.contains("org.example.one") && error.contains("org.example.two"));
    rig.delete("org.example.one").unwrap();
    rig.delete("Notes").unwrap();
    assert!(rig.delete("Notes").unwrap_err().contains("not added any"));
}

#[test]
fn what_is_no_plugin_is_said_and_changes_nothing() {
    let rig = Rig::new("wrong");
    let empty = rig.root.join("empty");
    fs::create_dir_all(&empty).unwrap();
    let text = rig.root.join("text.txt");
    fs::write(&text, "text").unwrap();
    let forged = rig.package(
        "org.example.forged",
        "Forged",
        0,
        Some(&SigningKey::from_seed(&[9; 32])),
    );
    let manifest = forged.join("openrecord-plugin.json");
    let changed = fs::read_to_string(&manifest)
        .unwrap()
        .replace("Forged", "Notes!");
    fs::write(&manifest, changed).unwrap();
    for (what, said) in [
        (&empty, "holds no plugin"),
        (&text, "not a plugin file"),
        (&rig.root.join("none"), "there is nothing at"),
        (&forged, "signature does not match"),
    ] {
        let error = rig.add(what.as_os_str()).unwrap_err();
        assert!(error.contains(said), "{error}");
    }
    assert!(!rig.plugins.0.exists(), "nothing was written");
}

#[test]
fn a_damaged_list_is_never_written_over() {
    let rig = Rig::new("damaged");
    let folder = rig.package("org.example.notes", "Notes", 0, None);
    fs::create_dir_all(&rig.plugins.0).unwrap();
    let list = rig.plugins.0.join(added::ADDED_FILE_NAME);
    fs::write(&list, "{").unwrap();
    assert!(rig.add(folder.as_os_str()).unwrap_err().contains("damaged"));
    assert!(rig.delete("Notes").is_err());
    assert_eq!(fs::read_to_string(&list).unwrap(), "{");
}

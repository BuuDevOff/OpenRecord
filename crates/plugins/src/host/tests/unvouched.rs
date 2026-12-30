//! Packages nobody vouches for, the registry's packages in one file, and the
//! user's own list (ADR-0448).

use openrecord_application::ports::plugin_registry::{
    AddedPluginsPort, AskedPermission, PluginRegistryError, PluginRegistryPort,
};

use super::*;
use crate::added::{self, Added, HostAdded, Origin};
use crate::pack::one_file;
use crate::registry::ReleaseFile;

/// A registry of version 2: its list, and its files by address.
struct Releases {
    index: Vec<u8>,
    files: Vec<(String, PathBuf)>,
}

impl RegistrySource for Releases {
    fn index(&self) -> Result<(Vec<u8>, Vec<u8>), RegistryError> {
        let signature = registry_key().sign(Signed::Index, &self.index);
        Ok((self.index.clone(), signature.encode().to_vec()))
    }

    fn package(&self, _: &PluginId, _: PluginVersion, _: &Path) -> Result<(), RegistryError> {
        panic!("a version with a file is never read as a folder")
    }

    fn file(&self, file: &ReleaseFile, into: &Path) -> Result<(), RegistryError> {
        let (_, path) = self
            .files
            .iter()
            .find(|(url, _)| *url == file.url)
            .ok_or(RegistryError::Offline)?;
        fs::copy(path, into).map_err(|_| RegistryError::Storage)?;
        Ok(())
    }
}

const URL: &str = "https://github.com/example/notes/releases/download/v1/notes.orplugin";

fn file_of(path: &Path) -> ReleaseFile {
    let bytes = fs::read(path).unwrap();
    ReleaseFile {
        url: URL.to_owned(),
        size: bytes.len() as u64,
        sha256: sha256(&bytes),
    }
}

/// Version 1.`minor` signed by a stranger, in one file.
fn packed(rig: &Rig, minor: u32) -> PathBuf {
    let folder = rig.package(minor, vec![Capability::Notify], &stranger());
    let file = rig.scratch.path().join(format!("notes-{minor}.orplugin"));
    let _ = fs::remove_file(&file);
    one_file(&folder, &file).unwrap();
    file
}

fn releases(sequence: u64, package: &Path, file: Option<ReleaseFile>) -> Releases {
    let index = encode_index(
        sequence,
        NOW + 3600,
        &[IndexPlugin {
            id: id(),
            publisher_key: stranger().public_key(),
            revoked: false,
            versions: vec![IndexVersion {
                version: v(0),
                manifest_sha256: sha256(&manifest_bytes(0, vec![Capability::Notify])),
                revoked: false,
                asks: vec!["notify".into(), "storage".into(), "fly".into()],
                file,
            }],
        }],
    );
    // The site writes this version whether a version has its file or not.
    let index = String::from_utf8(index).unwrap();
    let version = |version| format!("\"version\": {version},");
    let index = index.replacen(&version(1), &version(2), 1);
    assert!(index.contains(&version(2)), "{index}");
    Releases {
        index: index.into_bytes(),
        files: vec![(URL.to_owned(), package.to_owned())],
    }
}

#[test]
fn a_package_of_a_release_is_installed_and_stays_when_the_list_offers_it_no_more() {
    let rig = Rig::new("host-releases");
    let package = packed(&rig, 0);
    let host = Arc::new(Rig::open_on(&rig.scratch, trust()));
    let source = releases(1, &package, Some(file_of(&package)));
    let registry = HostRegistry::new(Arc::clone(&host), source);
    registry.refresh().unwrap();
    let shelf = registry.shelf().unwrap();
    assert_eq!(
        shelf.listings[0].asks,
        [
            AskedPermission::Known(Capability::Notify),
            AskedPermission::Storage,
            AskedPermission::Unknown("fly".into())
        ]
    );
    let given = registry.download(&id(), v(0)).unwrap();
    let review = host.review(&given).unwrap();
    assert_eq!(review.signature, SignatureState::Registry);
    host.install(review, &[Capability::Notify]).unwrap();
    host.set_enabled(&id(), true).unwrap();

    // Its author replaced the file: the list keeps the version, without one.
    host.refresh_registry(&releases(2, &package, None)).unwrap();
    assert_eq!(host.shelf().unwrap().listings, []);
    assert_eq!(
        registry.download(&id(), v(0)),
        Err(PluginRegistryError::NotOffered)
    );
    host.stop_all();
    drop(registry);
    drop(host);
    let again = Rig::open_on(&rig.scratch, trust());
    assert_eq!(again.start_enabled(), [], "it still starts");
}

#[test]
fn a_file_that_is_not_the_one_listed_is_refused_and_leaves_nothing() {
    let rig = Rig::new("host-releases-changed");
    let (package, other) = (packed(&rig, 0), packed(&rig, 1));
    // Other bytes at the address, then a list that gives them for 1.0.
    for (sequence, file) in [(1, file_of(&package)), (2, file_of(&other))] {
        let source = releases(sequence, &other, Some(file));
        rig.host.refresh_registry(&source).unwrap();
        assert_eq!(
            rig.host.download(&source, &id(), v(0)),
            Err(RegistryError::Malformed)
        );
        assert!(rig.staging_is_empty());
    }
}

#[test]
fn one_nobody_vouches_for_installs_only_when_accepted_and_only_as_accepted() {
    let mut rig = Rig::new("host-unvouched");
    let package = rig.package(0, vec![Capability::Notify], &stranger());
    let shown = rig.host.inspect(&package).unwrap();
    assert_eq!(shown.signature, SignatureState::UnknownKey);
    let mut review = rig.host.review(&package).unwrap();
    let asked = [Capability::Notify];
    assert_eq!(
        rig.host.install(review.clone(), &asked),
        Err(PluginHostError::Untrusted)
    );
    // Saying that it is vouched for changes nothing.
    let forged = PackageReview {
        signature: SignatureState::Registry,
        ..review.clone()
    };
    assert_eq!(
        rig.host.install(forged, &asked),
        Err(PluginHostError::Untrusted)
    );
    review.accepted = true;
    rig.host.install(review, &asked).unwrap();
    rig.host.set_enabled(&id(), true).unwrap();
    // It starts again at the next launch.
    rig.reopen(trust());
    assert_eq!(rig.host.start_enabled(), []);
    rig.host.stop_all();
    // Another manifest in its place is not the one accepted.
    let folder = rig.data().join("installed/org.example.notes/1.0.0");
    let changed = rig.package(0, Vec::new(), &stranger());
    for name in [MANIFEST_FILE_NAME, SIGNATURE_FILE_NAME] {
        fs::copy(changed.join(name), folder.join(name)).unwrap();
    }
    assert_eq!(
        rig.host.set_enabled(&id(), true),
        Err(PluginHostError::Untrusted)
    );
}

#[test]
fn an_unsigned_one_is_accepted_alike_and_a_withdrawn_one_never() {
    let rig = Rig::new("host-unsigned");
    let package = rig.package(0, vec![Capability::Notify], &publisher());
    fs::remove_file(package.join(SIGNATURE_FILE_NAME)).unwrap();
    let mut review = rig.host.review(&package).unwrap();
    assert_eq!(review.signature, SignatureState::Unsigned);
    assert_eq!(
        rig.host.install(review.clone(), &[Capability::Notify]),
        Err(PluginHostError::Unsigned)
    );
    let revoking = mirror(&rig, 1, &publisher(), true);
    rig.host.refresh_registry(&revoking).unwrap();
    review.accepted = true;
    assert_eq!(
        rig.host.install(review, &[Capability::Notify]),
        Err(PluginHostError::Revoked)
    );
}

#[test]
fn what_the_user_added_is_listed_and_given_to_be_reviewed() {
    let rig = Rig::new("host-added");
    let package = packed(&rig, 0);
    let host = Arc::new(Rig::open_on(&rig.scratch, trust()));
    let source = releases(1, &package, None);
    let port = HostAdded::new(Arc::clone(&host), source);
    assert_eq!(port.added(), []);
    let web = Added::new(
        &manifest(0, vec![Capability::Notify]),
        Origin::Web {
            page: "https://github.com/example/notes".into(),
            file: file_of(&package),
        },
    );
    let mut mine = manifest(1, Vec::new());
    mine.id = PluginId::parse("org.example.mine").unwrap();
    let folder = Origin::Path(package.clone());
    let list = [web, Added::new(&mine, folder)];
    added::save(host.folder(), &list).unwrap();
    assert_eq!(added::load(host.folder()).unwrap(), list);
    let shown = port.added();
    assert_eq!(shown[0].origin, "https://github.com/example/notes");
    assert_eq!(shown[0].asks, [AskedPermission::Known(Capability::Notify)]);
    assert_eq!(port.package(&mine.id), Ok(package.clone()));
    let given = port.package(&id()).unwrap();
    assert_eq!(
        host.inspect(&given).unwrap().signature,
        SignatureState::UnknownKey
    );
    // The file changed since it was added.
    fs::write(&package, b"other").unwrap();
    assert_eq!(port.package(&id()), Err(PluginRegistryError::Unreadable));
    // A damaged list lists nothing, and says so to who would write it.
    fs::write(host.folder().join(added::ADDED_FILE_NAME), b"{").unwrap();
    assert_eq!(port.added(), []);
    assert!(added::load(host.folder()).is_err());
}

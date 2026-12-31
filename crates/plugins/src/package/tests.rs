use std::fs;

use openrecord_domain::plugin::PluginKind;
use openrecord_domain::plugin::{Capability, PluginId, PluginLimits, PluginManifest, VersionRange};

use super::*;
use crate::compatibility::HOST_API_VERSION;
use crate::manifest::{encode, Entry, PackageFile};
use crate::registry::{encode_index, IndexPlugin, IndexVersion};
use crate::scratch::Scratch;
use crate::signature::SigningKey;
use crate::trust::{Publisher, Registry};

const BINARY: &[u8] = b"pretend this is a program";
const README: &[u8] = b"Notes for the example plugin.";
const NOW: u64 = 1_800_000_000;

fn publisher() -> SigningKey {
    SigningKey::from_seed(&[2; 32])
}

fn registry_key() -> SigningKey {
    SigningKey::from_seed(&[1; 32])
}

fn manifest(kind: PluginKind) -> PluginManifest {
    PluginManifest {
        id: PluginId::parse("org.example.notes").unwrap(),
        name: "Notes".into(),
        version: PluginVersion::new(1, 0, 0),
        publisher: "Example".into(),
        license: "MIT".into(),
        kind,
        host_api: VersionRange::compatible_with(HOST_API_VERSION),
        capabilities: vec![Capability::Notify],
        limits: PluginLimits::DEFAULT,
    }
}

fn target() -> Target {
    Target::current().expect("the tests run on a system a manifest can name")
}

fn entry_for(kind: PluginKind, path: &str) -> Entry {
    let path = PackagePath::parse(path).unwrap();
    match kind {
        PluginKind::Component | PluginKind::Script | PluginKind::Effect => Entry::Any(path),
        PluginKind::MediaProcess => Entry::PerTarget(vec![(target(), path)]),
    }
}

fn listed() -> Vec<PackageFile> {
    vec![
        PackageFile::of("bin/notes", BINARY).unwrap(),
        PackageFile::of("README.txt", README).unwrap(),
    ]
}

fn manifest_bytes(kind: PluginKind) -> Vec<u8> {
    encode(&manifest(kind), &entry_for(kind, "bin/notes"), &listed())
}

/// A package of `kind` in `scratch/package`, signed by `key`.
fn package(scratch: &Scratch, kind: PluginKind, key: Option<&SigningKey>) -> PathBuf {
    write_package(
        &scratch.path().join("package"),
        &manifest_bytes(kind),
        &[("bin/notes", BINARY), ("README.txt", README)],
        key,
    )
    .unwrap()
}

fn trust(prefix: Option<&str>) -> TrustStore {
    TrustStore::new(
        Some(Registry {
            url: "https://plugins.example.org/".into(),
            keys: vec![registry_key().public_key()],
        }),
        vec![Publisher {
            name: "Example".into(),
            key: publisher().public_key(),
            id_prefix: prefix.map(str::to_owned),
        }],
    )
    .unwrap()
}

fn checks<'a>(trust: &'a TrustStore, index: Option<&'a RegistryIndex>) -> Checks<'a> {
    Checks {
        trust,
        index,
        unvouched: Unvouched::Refuse,
        host_api: HOST_API_VERSION,
        target: Target::current(),
    }
}

fn index(revoked: bool, key: &SigningKey) -> RegistryIndex {
    let bytes = encode_index(
        3,
        NOW + 3600,
        &[IndexPlugin {
            id: PluginId::parse("org.example.notes").unwrap(),
            publisher_key: key.public_key(),
            revoked: false,
            versions: vec![IndexVersion {
                version: PluginVersion::new(1, 0, 0),
                manifest_sha256: sha256(&manifest_bytes(PluginKind::MediaProcess)),
                revoked,
                asks: Vec::new(),
                file: None,
            }],
        }],
    );
    let signature = registry_key().sign(Signed::Index, &bytes).encode();
    RegistryIndex::verify(&bytes, &signature, &trust(None), NOW, None).unwrap()
}

#[test]
fn a_package_signed_by_a_trusted_publisher_is_staged_as_it_was_signed() {
    let scratch = Scratch::new("package-ok");
    let folder = package(&scratch, PluginKind::MediaProcess, Some(&publisher()));
    let store = trust(Some("org.example."));
    let staging = scratch.path().join("staging").join("1");
    let checked = check(&folder, &checks(&store, None), Some(&staging)).unwrap();
    assert_eq!(checked.signature, SignatureState::TrustedKey);
    assert_eq!(checked.entry.as_str(), "bin/notes");
    assert_eq!(checked.file.manifest(), &manifest(PluginKind::MediaProcess));
    assert_eq!(
        checked.manifest_sha256,
        sha256(&manifest_bytes(PluginKind::MediaProcess))
    );
    for name in [
        MANIFEST_FILE_NAME,
        SIGNATURE_FILE_NAME,
        "bin/notes",
        "README.txt",
    ] {
        assert_eq!(
            fs::read(staging.join(name)).unwrap(),
            fs::read(folder.join(name)).unwrap(),
            "{name}"
        );
    }
    // The staged copy passes the same checks without copying again.
    assert_eq!(check(&staging, &checks(&store, None), None), Ok(checked));
}

/// A change made to a package folder after it was signed.
type Spoil = fn(&Path);

#[test]
fn a_changed_missing_or_extra_file_is_refused_and_nothing_stays_staged() {
    let store = trust(None);
    let cases: [(&str, Spoil, PackageError); 6] = [
        (
            "changed",
            |folder| fs::write(folder.join("bin/notes"), b"pretend this is a virus!").unwrap(),
            PackageError::Changed,
        ),
        (
            "longer",
            |folder| fs::write(folder.join("README.txt"), [README, b"!"].concat()).unwrap(),
            PackageError::Changed,
        ),
        (
            "missing",
            |folder| fs::remove_file(folder.join("README.txt")).unwrap(),
            PackageError::Changed,
        ),
        (
            "extra",
            |folder| fs::write(folder.join("bin/helper.dll"), b"x").unwrap(),
            PackageError::Unlisted,
        ),
        (
            "folder",
            |folder| fs::create_dir(folder.join("empty")).unwrap(),
            PackageError::Unlisted,
        ),
        (
            "file-for-folder",
            |folder| {
                fs::remove_file(folder.join("README.txt")).unwrap();
                fs::create_dir(folder.join("README.txt")).unwrap();
            },
            PackageError::Unlisted,
        ),
    ];
    for (name, spoil, expected) in cases {
        let scratch = Scratch::new(name);
        let folder = package(&scratch, PluginKind::MediaProcess, Some(&publisher()));
        spoil(&folder);
        let staging = scratch.path().join("staging");
        assert_eq!(
            check(&folder, &checks(&store, None), Some(&staging)),
            Err(expected),
            "{name}"
        );
        assert!(!staging.exists(), "{name}");
        assert_eq!(check(&folder, &checks(&store, None), None), Err(expected));
        assert_eq!(expected.host_error(), PluginHostError::Damaged);
    }
}

#[test]
fn only_a_trusted_key_signs_and_only_for_its_prefix() {
    let scratch = Scratch::new("keys");
    let stranger = SigningKey::from_seed(&[5; 32]);
    let folder = package(&scratch, PluginKind::MediaProcess, Some(&stranger));
    let store = trust(None);
    assert_eq!(
        check(&folder, &checks(&store, None), None),
        Err(PackageError::Untrusted)
    );
    let folder = package(&scratch, PluginKind::MediaProcess, Some(&publisher()));
    let other_prefix = trust(Some("org.other."));
    assert_eq!(
        check(&folder, &checks(&other_prefix, None), None),
        Err(PackageError::Untrusted)
    );
    // The registry's key signs only the index.
    let folder = package(&scratch, PluginKind::MediaProcess, Some(&registry_key()));
    assert_eq!(
        check(&folder, &checks(&store, None), None),
        Err(PackageError::Untrusted)
    );
    assert_eq!(
        PackageError::Untrusted.host_error(),
        PluginHostError::Untrusted
    );
}

#[test]
fn a_signature_must_cover_these_exact_manifest_bytes_with_the_context() {
    let scratch = Scratch::new("replay");
    let folder = package(&scratch, PluginKind::MediaProcess, Some(&publisher()));
    let store = trust(None);
    // One more space in the manifest: the signature no longer matches.
    let mut changed = manifest_bytes(PluginKind::MediaProcess);
    changed.push(b'\n');
    fs::write(folder.join(MANIFEST_FILE_NAME), &changed).unwrap();
    assert_eq!(
        check(&folder, &checks(&store, None), None),
        Err(PackageError::Untrusted)
    );
    // An index signature of the same bytes is not a manifest signature.
    let bytes = manifest_bytes(PluginKind::MediaProcess);
    fs::write(folder.join(MANIFEST_FILE_NAME), &bytes).unwrap();
    fs::write(
        folder.join(SIGNATURE_FILE_NAME),
        publisher().sign(Signed::Index, &bytes).encode(),
    )
    .unwrap();
    assert_eq!(
        check(&folder, &checks(&store, None), None),
        Err(PackageError::Untrusted)
    );
    // Empty, cut short or padded: a signature that does not match, not a
    // folder that holds no plugin.
    let whole = publisher().sign(Signed::Manifest, &bytes).encode();
    let mut padded = whole.to_vec();
    padded.push(0);
    for wrong in [&[][..], &whole[..95], &padded[..]] {
        fs::write(folder.join(SIGNATURE_FILE_NAME), wrong).unwrap();
        assert_eq!(
            check(&folder, &checks(&store, None), None),
            Err(PackageError::Untrusted),
            "{} bytes",
            wrong.len()
        );
    }
}

#[test]
fn a_package_nobody_vouches_for_is_read_only_when_asked_for() {
    let stranger = SigningKey::from_seed(&[6; 32]);
    let store = trust(None);
    for (key, refused, state) in [
        (None, PackageError::Unsigned, SignatureState::Unsigned),
        (
            Some(&stranger),
            PackageError::Untrusted,
            SignatureState::UnknownKey,
        ),
    ] {
        let scratch = Scratch::new("unvouched");
        let folder = package(&scratch, PluginKind::MediaProcess, key);
        let with = |unvouched| Checks {
            unvouched,
            ..checks(&store, None)
        };
        assert_eq!(check(&folder, &checks(&store, None), None), Err(refused));
        let shown = check(&folder, &with(Unvouched::Show), None).unwrap();
        assert_eq!(shown.signature, state);
        assert!(!state.is_vouched());
        let glanced = glance(&folder, &with(Unvouched::Show)).unwrap();
        assert_eq!(glanced.manifest_sha256, shown.manifest_sha256);
        // Accepted, for that manifest and no other.
        let accepted = with(Unvouched::Accepted(shown.manifest_sha256));
        assert!(check(&folder, &accepted, None).is_ok());
        assert_eq!(
            check(&folder, &with(Unvouched::Accepted([1; 32])), None),
            Err(refused)
        );
        let listed = index(false, &publisher());
        // Nor does it stop once the registry gives the name to another.
        let taken = Checks {
            index: Some(&listed),
            ..with(Unvouched::Accepted(shown.manifest_sha256))
        };
        assert!(check(&folder, &taken, None).is_ok());
        // Never one the registry withdrew, nor under another's identifier.
        let revoked = index(true, &stranger);
        for (index, refused) in [
            (&revoked, PackageError::Revoked),
            (&listed, PackageError::Untrusted),
        ] {
            let checks = Checks {
                index: Some(index),
                ..with(Unvouched::Show)
            };
            assert_eq!(check(&folder, &checks, None), Err(refused));
        }
    }
    // A signature that does not match is not one of an unknown key.
    let scratch = Scratch::new("unvouched-forged");
    let folder = package(&scratch, PluginKind::MediaProcess, Some(&stranger));
    let path = folder.join(SIGNATURE_FILE_NAME);
    let mut signature = fs::read(&path).unwrap();
    signature[0] ^= 1;
    fs::write(&path, signature).unwrap();
    let show = Checks {
        unvouched: Unvouched::Show,
        ..checks(&store, None)
    };
    assert_eq!(check(&folder, &show, None), Err(PackageError::Untrusted));
}

#[test]
fn the_registry_vouches_and_its_revocation_wins() {
    let scratch = Scratch::new("registry");
    let stranger = SigningKey::from_seed(&[6; 32]);
    let folder = package(&scratch, PluginKind::MediaProcess, Some(&stranger));
    // No publisher entry for this key: the index alone vouches.
    let store = TrustStore::new(trust(None).registry().cloned(), Vec::new()).unwrap();
    let listed = index(false, &stranger);
    assert_eq!(
        check(&folder, &checks(&store, Some(&listed)), None)
            .unwrap()
            .signature,
        SignatureState::Registry
    );
    let revoked = index(true, &stranger);
    assert_eq!(
        check(&folder, &checks(&store, Some(&revoked)), None),
        Err(PackageError::Revoked)
    );
    // Revoked by the registry, refused even when a trusted publisher
    // signed it.
    let folder = package(&scratch, PluginKind::MediaProcess, Some(&publisher()));
    let revoked = index(true, &publisher());
    assert_eq!(
        check(&folder, &checks(&trust(None), Some(&revoked)), None),
        Err(PackageError::Revoked)
    );
    // The index names another publisher key: not vouched for.
    let folder = package(&scratch, PluginKind::MediaProcess, Some(&stranger));
    let other = index(false, &publisher());
    assert_eq!(
        check(&folder, &checks(&store, Some(&other)), None),
        Err(PackageError::Untrusted)
    );
}

#[test]
fn a_plugin_for_another_system_or_host_is_refused() {
    let scratch = Scratch::new("compat");
    let store = trust(None);
    let other = Target {
        os: if target().os == crate::manifest::Os::Linux {
            crate::manifest::Os::Windows
        } else {
            crate::manifest::Os::Linux
        },
        arch: target().arch,
    };
    let bytes = encode(
        &manifest(PluginKind::MediaProcess),
        &Entry::PerTarget(vec![(other, PackagePath::parse("bin/notes").unwrap())]),
        &listed(),
    );
    let folder = write_package(
        &scratch.path().join("other"),
        &bytes,
        &[("bin/notes", BINARY), ("README.txt", README)],
        Some(&publisher()),
    )
    .unwrap();
    assert_eq!(
        check(&folder, &checks(&store, None), None),
        Err(PackageError::Incompatible(CompatibilityError::WrongSystem))
    );
    let mut newer = manifest(PluginKind::MediaProcess);
    newer.host_api = VersionRange::compatible_with(PluginVersion::new(0, 9, 0));
    let bytes = encode(
        &newer,
        &entry_for(PluginKind::MediaProcess, "bin/notes"),
        &listed(),
    );
    let folder = write_package(
        &scratch.path().join("newer"),
        &bytes,
        &[("bin/notes", BINARY), ("README.txt", README)],
        Some(&publisher()),
    )
    .unwrap();
    assert_eq!(
        check(&folder, &checks(&store, None), None).map_err(PackageError::host_error),
        Err(PluginHostError::Incompatible)
    );
}

#[test]
fn oversized_or_missing_manifests_are_refused_before_reading() {
    let scratch = Scratch::new("sizes");
    let store = trust(None);
    assert_eq!(
        check(&scratch.path().join("absent"), &checks(&store, None), None),
        Err(PackageError::Unreadable)
    );
    let folder = package(&scratch, PluginKind::MediaProcess, Some(&publisher()));
    fs::write(
        folder.join(MANIFEST_FILE_NAME),
        vec![b' '; MAX_MANIFEST_BYTES + 1],
    )
    .unwrap();
    assert_eq!(
        check(&folder, &checks(&store, None), None),
        Err(PackageError::TooLarge)
    );
    assert_eq!(
        PackageError::TooLarge.host_error(),
        PluginHostError::Invalid
    );
}

#[test]
fn a_staging_folder_that_exists_is_not_touched() {
    let scratch = Scratch::new("staging-exists");
    let folder = package(&scratch, PluginKind::MediaProcess, Some(&publisher()));
    let staging = scratch.path().join("staging");
    fs::create_dir(&staging).unwrap();
    fs::write(staging.join("keep"), b"mine").unwrap();
    let store = trust(None);
    assert_eq!(
        check(&folder, &checks(&store, None), Some(&staging)),
        Err(PackageError::Staging)
    );
    assert_eq!(fs::read(staging.join("keep")).unwrap(), b"mine");
}

#[cfg(unix)]
#[test]
fn a_link_in_a_package_is_refused() {
    let scratch = Scratch::new("link");
    let folder = package(&scratch, PluginKind::MediaProcess, Some(&publisher()));
    std::os::unix::fs::symlink("/etc/hostname", folder.join("link")).unwrap();
    assert_eq!(
        check(&folder, &checks(&trust(None), None), None),
        Err(PackageError::Unlisted)
    );
}

//! Malformed plugin packages in one file (`docs/security/fuzzing.md`,
//! ADR-0346): anybody can hand the user an `.orplugin` file, so its
//! reader must treat every byte as hostile.
//!
//! The seed is a signed package. In half the cases a header is changed
//! and its checksum put right, so the case reaches what the reader
//! compares rather than stopping at a checksum. Whatever the case, only
//! the seed itself is accepted, and nothing is written but in staging.

#[path = "../../../tests/fuzz/alloc.rs"]
mod alloc;
#[path = "../../../tests/fuzz/harness.rs"]
mod harness;

use std::fs;
use std::path::PathBuf;

use openrecord_domain::plugin::{
    PluginId, PluginKind, PluginLimits, PluginManifest, PluginVersion, VersionRange,
};
use openrecord_plugins::compatibility::HOST_API_VERSION;
use openrecord_plugins::manifest::{encode, Entry, PackageFile, PackagePath, Target};
use openrecord_plugins::package::{archive, write_package, Checks, Unvouched};
use openrecord_plugins::signature::SigningKey;
use openrecord_plugins::trust::{Publisher, TrustStore};

#[global_allocator]
static ALLOCATOR: alloc::Counting = alloc::Counting;

const ITERATIONS: usize = 600;
const BLOCK: usize = 512;

/// A folder of its own for the process.
fn root() -> PathBuf {
    let root = std::env::temp_dir().join(format!("openrecord-fuzz-archive-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    root
}

fn seed(root: &std::path::Path, key: &SigningKey) -> Vec<u8> {
    let files: [(&str, &[u8]); 2] = [("bin/notes", &[7; 700]), ("README.txt", b"Notes.")];
    let listed = files.map(|(path, bytes)| PackageFile::of(path, bytes).unwrap());
    let manifest = encode(
        &PluginManifest {
            id: PluginId::parse("org.example.notes").unwrap(),
            name: "Notes".into(),
            version: PluginVersion::new(1, 0, 0),
            publisher: "Example".into(),
            license: "MIT".into(),
            kind: PluginKind::MediaProcess,
            host_api: VersionRange::compatible_with(HOST_API_VERSION),
            capabilities: Vec::new(),
            limits: PluginLimits::DEFAULT,
        },
        &Entry::PerTarget(vec![(
            Target::current().unwrap(),
            PackagePath::parse("bin/notes").unwrap(),
        )]),
        &listed,
    );
    let folder = root.join("folder");
    write_package(&folder, &manifest, &files, Some(key)).unwrap();
    let file = root.join("seed.orplugin");
    archive::write(&folder, &file).unwrap();
    let bytes = fs::read(&file).unwrap();
    fs::remove_dir_all(&folder).unwrap();
    fs::remove_file(&file).unwrap();
    bytes
}

/// `seed` with one of its headers changed and the checksum right again.
fn mutate_header(rng: &mut harness::Rng, seed: &[u8]) -> Vec<u8> {
    let mut data = seed.to_vec();
    let headers: Vec<usize> = (0..data.len() - BLOCK)
        .step_by(BLOCK)
        .filter(|at| &data[at + 257..at + 262] == b"ustar")
        .collect();
    let at = headers[rng.below(headers.len())];
    let header = &mut data[at..at + BLOCK];
    for _ in 0..=rng.below(3) {
        let field = [0, 100, 124, 156, 157, 345][rng.below(6)];
        let text: &[u8] = [
            b"../../out".as_slice(),
            b"/out",
            b"C:\\out",
            b"77777777777",
            b"00000000000",
            b"5",
            b"bin/notes",
            b"\0",
            b"\xff\xff",
        ][rng.below(9)];
        header[field..field + text.len()].copy_from_slice(text);
    }
    header[148..156].fill(b' ');
    let sum: u32 = header.iter().map(|byte| u32::from(*byte)).sum();
    header[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    data
}

#[test]
fn a_malformed_package_in_one_file_is_refused_and_leaves_nothing() {
    let root = root();
    let key = SigningKey::from_seed(&[2; 32]);
    let good = seed(&root, &key);
    let trust = TrustStore::new(
        None,
        vec![Publisher {
            name: "Example".into(),
            key: key.public_key(),
            id_prefix: None,
        }],
    )
    .unwrap();
    let whole = good.clone();
    let work = root.clone();
    let parsed = harness::check_with(
        "plugin package in one file",
        vec![good],
        64,
        ITERATIONS,
        |rng, seed| {
            if rng.chance(50) {
                mutate_header(rng, seed)
            } else {
                harness::mutate(rng, seed)
            }
        },
        move |input| {
            let checks = Checks {
                trust: &trust,
                index: None,
                unvouched: Unvouched::Refuse,
                host_api: HOST_API_VERSION,
                target: Target::current(),
            };
            let file = work.join("case.orplugin");
            fs::write(&file, input).unwrap();
            let staging = work.join("staging").join("1");
            let (looked, staged) = alloc::bounded("package in one file", 4 << 20, || {
                (
                    archive::check(&file, &checks, None).is_ok(),
                    archive::check(&file, &checks, Some(&staging)).is_ok(),
                )
            });
            assert_eq!(looked, input == whole, "accepted only as it was made");
            assert_eq!(staged, looked, "the same answer to look and to unpack");
            assert_eq!(staging.exists(), staged, "nothing stays of a refusal");
            let _ = fs::remove_dir_all(work.join("staging"));
            fs::remove_file(&file).unwrap();
            assert_eq!(fs::read_dir(&work).unwrap().count(), 0, "nothing beside");
        },
    );
    assert!(parsed > ITERATIONS);
    let _ = fs::remove_dir_all(&root);
}

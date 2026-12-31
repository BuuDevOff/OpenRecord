use std::fs;
use std::path::PathBuf;

use openrecord_domain::plugin::{
    Capability, PluginId, PluginLimits, PluginManifest, PluginVersion, VersionRange,
};

use super::*;
use crate::compatibility::HOST_API_VERSION;
use crate::manifest::{encode, Entry, PackageFile, PackagePath, Target};
use crate::package::write_package;
use crate::package::Unvouched;
use crate::scratch::Scratch;
use crate::signature::SigningKey;
use crate::trust::{Publisher, TrustStore};

/// One byte more than a block, so its padding is nearly a whole one.
const PROGRAM: &[u8] = &[7; BLOCK + 1];
const README: &[u8] = b"Notes for the example plugin.";

fn publisher() -> SigningKey {
    SigningKey::from_seed(&[2; 32])
}

fn trust() -> TrustStore {
    let publisher = Publisher {
        name: "Example".into(),
        key: publisher().public_key(),
        id_prefix: None,
    };
    TrustStore::new(None, vec![publisher]).unwrap()
}

fn checks(trust: &TrustStore) -> Checks<'_> {
    Checks {
        trust,
        index: None,
        unvouched: Unvouched::Refuse,
        host_api: HOST_API_VERSION,
        target: Target::current(),
    }
}

/// The manifest of a plugin of `kind` whose first file runs.
fn manifest(kind: PluginKind, files: &[PackageFile]) -> Vec<u8> {
    let entry = files[0].path.clone();
    encode(
        &PluginManifest {
            id: PluginId::parse("org.example.notes").unwrap(),
            name: "Notes".into(),
            version: PluginVersion::new(1, 0, 0),
            publisher: "Example".into(),
            license: "MIT".into(),
            kind,
            host_api: VersionRange::compatible_with(HOST_API_VERSION),
            // What the example component imports.
            capabilities: vec![
                Capability::Notify,
                Capability::Storage { quota_bytes: 1024 },
            ],
            limits: PluginLimits::DEFAULT,
        },
        &match kind {
            PluginKind::Component | PluginKind::Script | PluginKind::Effect => Entry::Any(entry),
            PluginKind::MediaProcess => Entry::PerTarget(vec![(Target::current().unwrap(), entry)]),
        },
        files,
    )
}

fn folder(scratch: &Scratch, files: &[(&str, &[u8])]) -> PathBuf {
    let listed: Vec<PackageFile> = files
        .iter()
        .map(|(path, bytes)| PackageFile::of(path, bytes).unwrap())
        .collect();
    let manifest = manifest(PluginKind::MediaProcess, &listed);
    write_package(
        &scratch.path().join("package"),
        &manifest,
        files,
        Some(&publisher()),
    )
    .unwrap()
}

/// The example package as one file, whose bytes `spoil` may change.
fn archive(scratch: &Scratch, spoil: impl FnOnce(&mut Vec<u8>)) -> PathBuf {
    let folder = folder(scratch, &[("bin/notes", PROGRAM), ("README.txt", README)]);
    let path = scratch.path().join("notes.orplugin");
    let _ = fs::remove_file(&path);
    write(&folder, &path).unwrap();
    let mut bytes = fs::read(&path).unwrap();
    spoil(&mut bytes);
    fs::write(&path, bytes).unwrap();
    path
}

/// Where each header starts in the archive `bytes`.
fn headers(bytes: &[u8]) -> Vec<usize> {
    let mut at = 0;
    let mut found = Vec::new();
    while bytes[at] != 0 {
        found.push(at);
        let size = octal(&bytes[at + SIZE_AT.start..at + SIZE_AT.end]).unwrap();
        at += BLOCK + usize::try_from(size.next_multiple_of(BLOCK as u64)).unwrap();
    }
    found
}

/// Change the header at `at`, its checksum put right, as a tool that writes
/// hostile archives does.
fn forge(bytes: &mut [u8], at: usize, change: impl FnOnce(&mut [u8])) {
    let block = &mut bytes[at..at + BLOCK];
    change(block);
    block[148..156].fill(b' ');
    let sum: u32 = block.iter().map(|byte| u32::from(*byte)).sum();
    block[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
}

fn rename(block: &mut [u8], name: &str) {
    block[..MAX_NAME].fill(0);
    block[..name.len()].copy_from_slice(name.as_bytes());
}

/// Refused with `expected` before and while it is unpacked, with nothing
/// written outside of staging and nothing left in it.
fn refused(scratch: &Scratch, path: &Path, expected: PluginHostError, case: &str) {
    let trust = trust();
    let inside = scratch.path().join("data");
    let staging = inside.join("staging").join("1");
    assert_eq!(
        check(path, &checks(&trust), None).map(|_| ()),
        Err(expected),
        "{case}"
    );
    assert!(!inside.exists(), "{case}: inspecting writes nothing");
    assert_eq!(
        check(path, &checks(&trust), Some(&staging)).map(|_| ()),
        Err(expected),
        "{case}"
    );
    assert!(!staging.exists(), "{case}: nothing stays staged");
    let mut left: Vec<_> = fs::read_dir(scratch.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name != "data")
        .collect();
    left.sort();
    assert_eq!(left, ["notes.orplugin", "package"], "{case}");
    let _ = fs::remove_dir_all(&inside);
}

#[test]
fn a_package_in_one_file_unpacks_to_the_folder_it_was_made_from() {
    let scratch = Scratch::new("archive-whole");
    let path = archive(&scratch, |_| ());
    let folder = scratch.path().join("package");
    let trust = trust();
    let staging = scratch.path().join("staging").join("1");
    let shown = check(&path, &checks(&trust), None).unwrap();
    assert!(!staging.exists(), "nothing written to look at it");
    let staged = check(&path, &checks(&trust), Some(&staging)).unwrap();
    assert_eq!(shown, staged);
    assert_eq!(
        super::super::check(&folder, &checks(&trust), None),
        Ok(staged.clone()),
        "the same package either way"
    );
    // The folder unpacked is a package itself: what is installed is checked
    // as one from then on.
    assert_eq!(
        super::super::check(&staging, &checks(&trust), None),
        Ok(staged)
    );
}

#[test]
fn the_file_is_a_tar_archive_other_tools_read() {
    let scratch = Scratch::new("archive-tar");
    let bytes = fs::read(archive(&scratch, |_| ())).unwrap();
    let found = headers(&bytes);
    let names: Vec<&str> = found
        .iter()
        .map(|at| {
            let name = &bytes[*at..*at + MAX_NAME];
            let end = name.iter().position(|byte| *byte == 0).unwrap();
            std::str::from_utf8(&name[..end]).unwrap()
        })
        .collect();
    assert_eq!(
        names,
        [
            MANIFEST_FILE_NAME,
            SIGNATURE_FILE_NAME,
            "bin/notes",
            "README.txt"
        ]
    );
    // POSIX.1-1988 ustar: the magic, the version, and the checksum of the
    // block with spaces in its place, as six octal digits.
    let block = &bytes[found[2]..found[2] + BLOCK];
    assert_eq!(&block[257..265], b"ustar\x0000");
    let sum: u32 = block
        .iter()
        .enumerate()
        .map(|(at, byte)| {
            u32::from(if (148..156).contains(&at) {
                b' '
            } else {
                *byte
            })
        })
        .sum();
    assert_eq!(&block[148..156], format!("{sum:06o}\0 ").as_bytes());
    assert_eq!(&block[SIZE_AT], b"00000001001");
    assert_eq!(bytes.len() % BLOCK, 0);
}

type Spoil = fn(&mut Vec<u8>);

#[test]
fn an_entry_that_leaves_the_folder_lies_or_is_not_listed_is_refused() {
    let damaged = PluginHostError::Damaged;
    let cases: [(&str, Spoil); 13] = [
        ("a name above the folder", |bytes| {
            let at = headers(bytes)[3];
            forge(bytes, at, |block| rename(block, "../README.txt"));
        }),
        ("an absolute name", |bytes| {
            let at = headers(bytes)[3];
            forge(bytes, at, |block| rename(block, "/README.txt"));
        }),
        ("a name on another drive", |bytes| {
            let at = headers(bytes)[3];
            forge(bytes, at, |block| rename(block, "C:\\README.txt"));
        }),
        ("a folder before the name", |bytes| {
            let at = headers(bytes)[3];
            forge(bytes, at, |block| block[345..347].copy_from_slice(b".."));
        }),
        ("a link", |bytes| {
            let at = headers(bytes)[3];
            forge(bytes, at, |block| {
                block[156] = b'2';
                block[157..159].copy_from_slice(b"..");
            });
        }),
        ("a longer size", |bytes| {
            let at = headers(bytes)[2];
            forge(bytes, at, |block| {
                block[SIZE_AT].copy_from_slice(b"77777777777");
            });
        }),
        ("the same file twice", |bytes| {
            let at = headers(bytes)[3];
            let twice = bytes[at..at + 2 * BLOCK].to_vec();
            bytes.splice(at..at, twice);
        }),
        ("files in another order", |bytes| {
            let at = headers(bytes)[2];
            let program: Vec<u8> = bytes.drain(at..at + 3 * BLOCK).collect();
            let end = bytes.len() - END;
            bytes.splice(end..end, program);
        }),
        ("a changed file", |bytes| {
            let at = headers(bytes)[2];
            bytes[at + BLOCK] ^= 1;
        }),
        ("something hidden after a file", |bytes| {
            let at = headers(bytes)[3];
            bytes[at + BLOCK + README.len()] = 1;
        }),
        ("cut short", |bytes| bytes.truncate(bytes.len() - 1)),
        ("something after the end", |bytes| {
            bytes.extend_from_slice(&[0; BLOCK]);
        }),
        ("something in the end", |bytes| {
            let last = bytes.len() - 1;
            bytes[last] = 1;
        }),
    ];
    for (case, spoil) in cases {
        let scratch = Scratch::new("archive-refused");
        let path = archive(&scratch, spoil);
        refused(&scratch, &path, damaged, case);
    }
}

#[test]
fn what_is_not_a_signed_package_is_refused_with_its_reason() {
    let cases: [(&str, Spoil, PluginHostError); 8] = [
        ("empty", Vec::clear, PluginHostError::Invalid),
        (
            "another kind of file",
            |bytes| *bytes = b"PK\x03\x04".repeat(400),
            PluginHostError::Invalid,
        ),
        (
            "another archive",
            |bytes| forge(bytes, 0, |block| rename(block, "notes.txt")),
            PluginHostError::Invalid,
        ),
        (
            "a manifest over its size",
            |bytes| {
                let size = format!("{:011o}", MAX_MANIFEST_BYTES + 1);
                forge(bytes, 0, |block| {
                    block[SIZE_AT].copy_from_slice(size.as_bytes());
                });
            },
            PluginHostError::Invalid,
        ),
        (
            "no signature",
            |bytes| {
                let at = headers(bytes)[1];
                bytes.drain(at..at + 2 * BLOCK);
            },
            PluginHostError::Unsigned,
        ),
        (
            "a changed manifest",
            |bytes| {
                let at = BLOCK
                    + bytes[BLOCK..]
                        .windows(5)
                        .position(|w| w == b"Notes")
                        .unwrap();
                bytes[at] = b'V';
            },
            PluginHostError::Untrusted,
        ),
        (
            "a changed signature",
            |bytes| {
                let at = headers(bytes)[1];
                bytes[at + BLOCK] ^= 1;
            },
            PluginHostError::Untrusted,
        ),
        (
            "cut in the manifest",
            |bytes| bytes.truncate(BLOCK + 10),
            PluginHostError::Damaged,
        ),
    ];
    for (case, spoil, expected) in cases {
        let scratch = Scratch::new("archive-reasons");
        let path = archive(&scratch, spoil);
        refused(&scratch, &path, expected, case);
    }
}

#[test]
fn a_package_that_says_it_is_larger_than_allowed_is_refused_before_it_is_read() {
    // Two files of 200 MiB in a file of a few kilobytes: refused by what
    // the signed manifest says, and by the length of the file when the
    // manifest is within the limit.
    for (sizes, expected) in [
        (
            [200 * 1024 * 1024, 200 * 1024 * 1024],
            PluginHostError::Invalid,
        ),
        ([200 * 1024 * 1024, 1], PluginHostError::Damaged),
    ] {
        let scratch = Scratch::new("archive-large");
        let files: Vec<PackageFile> = ["bin/notes", "data.bin"]
            .into_iter()
            .zip(sizes)
            .map(|(path, size)| PackageFile {
                path: PackagePath::parse(path).unwrap(),
                size,
                sha256: [0; 32],
            })
            .collect();
        let manifest = manifest(PluginKind::MediaProcess, &files);
        let signature = publisher().sign(Signed::Manifest, &manifest).encode();
        let mut bytes = Vec::new();
        for (name, content) in [
            (MANIFEST_FILE_NAME, manifest.as_slice()),
            (SIGNATURE_FILE_NAME, signature.as_slice()),
        ] {
            let size = content.len() as u64;
            bytes.extend_from_slice(&header(name, size).unwrap());
            bytes.extend_from_slice(content);
            bytes.resize(bytes.len() + padding(size), 0);
        }
        bytes.extend_from_slice(&header("bin/notes", sizes[0]).unwrap());
        let path = scratch.path().join("notes.orplugin");
        fs::write(&path, bytes).unwrap();
        fs::create_dir(scratch.path().join("package")).unwrap();
        refused(&scratch, &path, expected, "large");
    }
}

#[test]
fn a_component_is_compiled_from_the_file_and_one_that_is_none_is_refused() {
    let trust = trust();
    let example = wat::parse_str(include_str!("../../components/run_counter.wat")).unwrap();
    for (bytes, expected) in [
        (example.as_slice(), Ok(())),
        (b"not a component".as_slice(), Err(PluginHostError::Invalid)),
    ] {
        let scratch = Scratch::new("archive-component");
        let listed = [PackageFile::of("bin/counter.wasm", bytes).unwrap()];
        let folder = write_package(
            &scratch.path().join("package"),
            &manifest(PluginKind::Component, &listed),
            &[("bin/counter.wasm", bytes)],
            Some(&publisher()),
        )
        .unwrap();
        let path = scratch.path().join("notes.orplugin");
        write(&folder, &path).unwrap();
        // The same answer from the file, unpacked, and from its folder.
        let staging = scratch.path().join("staging");
        for (package, stage_into) in [
            (&path, None),
            (&path, Some(staging.as_path())),
            (&folder, None),
        ] {
            assert_eq!(
                super::super::read(package, &checks(&trust), stage_into).map(|_| ()),
                expected
            );
        }
        assert_eq!(staging.exists(), expected.is_ok(), "nothing stays staged");
    }
}

#[test]
fn a_long_path_is_split_as_tar_does_or_refused_by_the_writer() {
    let folder_name = "f".repeat(80);
    let long = format!("{folder_name}/{}", "n".repeat(MAX_NAME));
    assert_eq!(
        split(&long),
        Some((folder_name.as_str(), &long[folder_name.len() + 1..]))
    );
    assert_eq!(split("bin/notes"), Some(("", "bin/notes")));
    assert_eq!(split(&"n".repeat(MAX_NAME + 1)), None);
    assert_eq!(split(&format!("{}/n", "f".repeat(MAX_PREFIX + 1))), None);

    let scratch = Scratch::new("archive-long");
    let path = scratch.path().join("notes.orplugin");
    let package = folder(&scratch, &[("bin/notes", PROGRAM), (&long, README)]);
    write(&package, &path).unwrap();
    let trust = trust();
    let staging = scratch.path().join("s");
    check(&path, &checks(&trust), Some(&staging)).unwrap();
    assert_eq!(fs::read(staging.join(&long)).unwrap(), README);

    fs::remove_dir_all(&package).unwrap();
    fs::remove_file(&path).unwrap();
    let longer = "n".repeat(MAX_NAME + 1);
    let package = folder(&scratch, &[("bin/notes", PROGRAM), (&longer, README)]);
    assert_eq!(write(&package, &path), Err(PackageError::LongPath));
    assert!(!path.exists(), "half a package is not left");
}

#[test]
fn the_writer_refuses_what_open_record_would() {
    let scratch = Scratch::new("archive-writer");
    let path = scratch.path().join("notes.orplugin");
    let package = folder(&scratch, &[("bin/notes", PROGRAM), ("README.txt", README)]);
    fs::write(package.join("README.txt"), [README, b"!"].concat()).unwrap();
    assert_eq!(write(&package, &path), Err(PackageError::Changed));
    fs::write(package.join("README.txt"), README).unwrap();
    fs::write(package.join("extra"), b"x").unwrap();
    assert_eq!(write(&package, &path), Err(PackageError::Unlisted));
    fs::remove_file(package.join("extra")).unwrap();
    let signed = fs::read(package.join(SIGNATURE_FILE_NAME)).unwrap();
    let mut other = signed.clone();
    other[0] ^= 1;
    fs::write(package.join(SIGNATURE_FILE_NAME), other).unwrap();
    assert_eq!(write(&package, &path), Err(PackageError::Untrusted));
    assert!(!path.exists());
    fs::write(package.join(SIGNATURE_FILE_NAME), signed).unwrap();
    write(&package, &path).unwrap();
}

//! What the user is shown before an install (ADR-0290): a package checked
//! where it is with nothing written, each refusal under its own reason,
//! and plugins stopped, or left stopped, while their files change.

use super::*;

/// Every file and folder under `root`, with the bytes of the files.
fn listing(root: &Path) -> Vec<(PathBuf, Option<Vec<u8>>)> {
    let mut found = Vec::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                found.push((path.clone(), None));
                folders.push(path);
            } else {
                let bytes = fs::read(&path).unwrap();
                found.push((path, Some(bytes)));
            }
        }
    }
    found.sort();
    found
}

#[test]
fn inspecting_a_package_writes_nothing_and_names_its_signer() {
    let rig = Rig::new("inspect");
    let package = rig.package(0, vec![Capability::Notify], &publisher());
    let before = listing(rig.scratch.path());
    let shown = rig.host.inspect(&package).unwrap();
    assert_eq!(shown.manifest, manifest(0, vec![Capability::Notify]));
    assert_eq!(shown.signature, SignatureState::TrustedKey);
    assert_eq!(shown.signer.as_deref(), Some("Example"));
    // The system's dialog picks files: the manifest or the signature
    // stands for the folder that holds it.
    for file in [MANIFEST_FILE_NAME, SIGNATURE_FILE_NAME] {
        assert_eq!(rig.host.inspect(&package.join(file)), Ok(shown.clone()));
    }
    // Any other file, or one that is not there, is no package.
    for other in ["bin/notes", "absent.orplugin"] {
        assert_eq!(
            rig.host.inspect(&package.join(other)),
            Err(PluginHostError::Invalid)
        );
    }
    assert_eq!(listing(rig.scratch.path()), before);
    let picked = rig.host.review(&package.join(MANIFEST_FILE_NAME)).unwrap();
    assert!(!rig.staging_is_empty());
    rig.host.discard(picked.staged);
    assert_eq!(listing(rig.scratch.path()), before);
    assert_eq!(
        rig.host.install(picked, &[Capability::Notify]),
        Err(PluginHostError::Invalid)
    );
}

#[test]
fn each_refusal_has_its_own_reason_and_changes_nothing() {
    let rig = Rig::new("inspect-refused");
    // The registry withdrew 1.0 and still lists 1.1.
    rig.host
        .refresh_registry(&mirror(&rig, 1, &publisher(), true))
        .unwrap();
    let caps = || vec![Capability::Notify];
    // Nobody vouches for these two, and the registry gave their identifier
    // to another key.
    let unsigned = rig.package(1, caps(), &registry_key());
    fs::remove_file(unsigned.join(SIGNATURE_FILE_NAME)).unwrap();
    let strange = rig.package(1, caps(), &stranger());
    let revoked = rig.package(0, caps(), &publisher());
    let damaged = rig.package(1, caps(), &publisher());
    fs::write(damaged.join("bin/notes"), b"changed").unwrap();
    // The whole manifest of a later format is not known: only its
    // envelope and its signature are read.
    let later = br#"{"format": "openrecord.plugin", "version": 1000, "new": []}"#;
    let newer = rig.scratch.path().join("newer");
    write_package(&newer, later, &[], Some(&publisher())).unwrap();
    let before = listing(&rig.data());
    for (package, why) in [
        (unsigned, PluginHostError::Untrusted),
        (strange, PluginHostError::Untrusted),
        (revoked, PluginHostError::Revoked),
        (damaged, PluginHostError::Damaged),
        (newer, PluginHostError::NewerFormat),
    ] {
        assert_eq!(rig.host.inspect(&package), Err(why));
        assert_eq!(rig.host.review(&package), Err(why));
        assert_eq!(listing(&rig.data()), before, "{why:?}");
    }
}

#[test]
fn a_version_withdrawn_after_its_review_is_not_installed() {
    let rig = Rig::new("inspect-withdrawn");
    let review = rig
        .host
        .review(&rig.package(0, vec![Capability::Notify], &publisher()))
        .unwrap();
    rig.host
        .refresh_registry(&mirror(&rig, 1, &publisher(), true))
        .unwrap();
    assert_eq!(
        rig.host.install(review, &[Capability::Notify]),
        Err(PluginHostError::Revoked)
    );
    assert_eq!(rig.host.installed().unwrap(), []);
    assert!(rig.staging_is_empty());
}

#[test]
fn an_update_on_a_safe_start_does_not_start_the_plugin() {
    let mut rig = Rig::new("inspect-safe");
    rig.install(0);
    rig.host.set_enabled(&id(), true).unwrap();
    // The next start is a safe one: nothing calls `start_enabled`.
    rig.reopen(trust());
    assert!(rig.host.any_enabled() && rig.host.is_idle());
    rig.install(1);
    assert!(rig.host.is_idle(), "the update started it");
    rig.host.roll_back(&id()).unwrap();
    assert!(rig.host.is_idle(), "going back started it");
    assert!(rig.host.any_enabled(), "still on for the next start");
}

#[test]
fn a_change_that_cannot_be_saved_leaves_the_plugin_on_and_installed() {
    let rig = Rig::new("inspect-unsaved");
    rig.install(0);
    rig.install(1);
    rig.host.set_enabled(&id(), true).unwrap();
    let review = rig
        .host
        .review(&rig.package(2, vec![Capability::Notify], &publisher()))
        .unwrap();
    // A folder where the state file goes: no state can be written.
    let state = rig.data().join(STATE_FILE_NAME);
    fs::remove_file(&state).unwrap();
    fs::create_dir(&state).unwrap();
    fs::write(state.join("held"), b"").unwrap();
    let failed = Err(PluginHostError::Storage);
    assert_eq!(rig.host.install(review, &[Capability::Notify]), failed);
    assert_eq!(rig.host.roll_back(&id()), failed);
    assert_eq!(
        rig.host.uninstall(&id(), true),
        Err(PluginHostError::Storage)
    );
    let still = rig.only();
    assert_eq!(still.manifest.version, v(1));
    assert_eq!(still.previous, Some(v(0)));
    assert_eq!(still.status, PluginStatus::Starting, "on again");
    assert!(!rig.host.is_idle());
    assert!(!rig.version_folder("1.2.0").exists());
}

#[test]
fn a_plugin_whose_manifest_is_lost_is_named_repaired_and_uninstalled() {
    let rig = Rig::new("inspect-lost");
    rig.install(0);
    assert_eq!(rig.host.unreadable(), []);
    let lose = |folder: &str| {
        fs::write(rig.version_folder(folder).join(MANIFEST_FILE_NAME), b"{").unwrap();
        assert_eq!(rig.host.installed().unwrap(), []);
        assert_eq!(rig.host.unreadable(), [id()]);
    };
    lose("1.0.0");
    // Installed again from its files: whole again, beside what was lost.
    rig.install(0);
    assert_eq!(rig.host.unreadable(), []);
    assert_eq!(rig.only().manifest.version, v(0));
    assert!(!rig.version_folder("1.0.0").exists());
    lose("1.0.0~2");
    rig.host.uninstall(&id(), true).unwrap();
    assert_eq!(rig.host.unreadable(), []);
    assert!(!rig.data().join("installed").join(id().as_str()).exists());
}

#[cfg(windows)]
#[test]
fn files_an_uninstall_could_not_remove_are_told_and_the_data_still_goes() {
    use std::os::windows::fs::OpenOptionsExt;

    let rig = Rig::new("inspect-held");
    rig.install(0);
    rig.host.set_enabled(&id(), true).unwrap();
    let data = rig.data().join("data").join(id().as_str());
    assert!(data.exists());
    // Another program holds one of its files and shares it with nobody.
    let held = fs::File::options()
        .read(true)
        .share_mode(0)
        .open(rig.version_folder("1.0.0").join("bin/notes"))
        .unwrap();
    assert_eq!(
        rig.host.uninstall(&id(), true),
        Err(PluginHostError::Storage)
    );
    assert_eq!(rig.host.installed().unwrap(), []);
    assert!(!data.exists(), "its data goes all the same");
    drop(held);
    // What is left does not stand in the way of installing it again, and
    // goes with the next uninstall.
    assert_eq!(rig.install(0).status, PluginStatus::Disabled);
    rig.host.uninstall(&id(), false).unwrap();
    assert!(!rig.data().join("installed").join(id().as_str()).exists());
}

#[test]
fn listing_the_plugins_again_opens_no_manifest() {
    let rig = Rig::new("inspect-listed");
    rig.install(0);
    assert_eq!(rig.only().manifest.version, v(0));
    let before = rig.host.manifest_reads();
    // What an inspector left open asks in a minute.
    for _ in 0..60 {
        assert_eq!(rig.only().manifest.version, v(0));
    }
    let opened = rig.host.manifest_reads() - before;
    println!("manifests opened by 60 lists of one plugin: {opened}");
    assert_eq!(opened, 0);
    // One changed from outside is read again, at the next list.
    let file = rig.version_folder("1.0.0").join(MANIFEST_FILE_NAME);
    let whole = fs::read(&file).unwrap();
    fs::write(&file, b"{").unwrap();
    assert_eq!(rig.host.installed().unwrap(), []);
    fs::write(&file, whole).unwrap();
    assert_eq!(rig.only().manifest.version, v(0));
    // An update is another folder: read once, then kept.
    rig.install(1);
    let before = rig.host.manifest_reads();
    for _ in 0..60 {
        assert_eq!(rig.only().manifest.version, v(1));
    }
    assert_eq!(rig.host.manifest_reads(), before);
}

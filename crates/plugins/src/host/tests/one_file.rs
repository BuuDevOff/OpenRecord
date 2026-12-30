//! A package in one file, `.orplugin`, through the host (ADR-0346): shown,
//! installed, updated and taken back as a folder is.

use openrecord_application::services::plugin_catalog::{InstallChange, PlanError};

use super::*;
use crate::package::archive;

/// Version 1.`minor` signed by `key` as one file, its program `program`.
fn one_file(rig: &Rig, name: &str, minor: u32, program: &[u8], key: &SigningKey) -> PathBuf {
    let bytes = encode(
        &manifest(minor, vec![Capability::Notify]),
        &ManifestEntry::PerTarget(vec![(
            Target::current().unwrap(),
            PackagePath::parse("bin/notes").unwrap(),
        )]),
        &[PackageFile::of("bin/notes", program).unwrap()],
    );
    let folder = rig.scratch.path().join(format!("{name}-folder"));
    let _ = fs::remove_dir_all(&folder);
    write_package(&folder, &bytes, &[("bin/notes", program)], Some(key)).unwrap();
    let path = rig.scratch.path().join(format!("{name}.orplugin"));
    let _ = fs::remove_file(&path);
    archive::write(&folder, &path).unwrap();
    fs::remove_dir_all(&folder).unwrap();
    path
}

fn catalog(rig: &mut Rig) -> PluginCatalog {
    rig.reopen(trust());
    PluginCatalog::new(
        Arc::new(Rig::open_on(&rig.scratch, trust())),
        HOST_API_VERSION,
    )
}

#[test]
fn a_package_in_one_file_installs_updates_and_goes_back() {
    let mut rig = Rig::new("host-one-file");
    let first = one_file(&rig, "first", 0, &binary(0), &publisher());
    let second = one_file(&rig, "second", 1, &binary(1), &publisher());
    let catalog = catalog(&mut rig);
    let plan = catalog.plan_install(&first, None).unwrap();
    assert_eq!(plan.shown.signature, SignatureState::TrustedKey);
    assert_eq!(plan.shown.signer.as_deref(), Some("Example"));
    assert!(rig.staging_is_empty(), "nothing written to show it");
    assert!(!rig.version_folder("1.0.0").exists());
    let installed = catalog.install_planned(&plan).unwrap();
    assert_eq!(installed.status, PluginStatus::Disabled);
    let program = |version| fs::read(rig.version_folder(version).join("bin/notes"));
    assert_eq!(program("1.0.0").unwrap(), binary(0));

    let update = catalog.plan_install(&second, Some(&id())).unwrap();
    assert_eq!(update.change, InstallChange::Update { from: v(0) });
    let updated = catalog.install_planned(&update).unwrap();
    assert_eq!(updated.previous, Some(v(0)));
    assert_eq!(program("1.1.0").unwrap(), binary(1));
    assert_eq!(catalog.roll_back(&id()).unwrap().manifest.version, v(0));
    assert!(rig.staging_is_empty());
}

#[test]
fn a_file_changed_between_the_question_and_the_install_is_not_installed() {
    let mut rig = Rig::new("host-one-file-swapped");
    let shown = one_file(&rig, "shown", 0, &binary(0), &publisher());
    let catalog = catalog(&mut rig);
    let plan = catalog.plan_install(&shown, None).unwrap();
    let refused = |why: &str| {
        assert_eq!(
            catalog.install_planned(&plan),
            Err(PluginHostError::Damaged),
            "{why}"
        );
        assert_eq!(catalog.installed(), Ok(Vec::new()), "{why}");
        assert!(rig.staging_is_empty(), "{why}");
    };
    let whole = fs::read(&shown).unwrap();
    fs::write(&shown, b"something else").unwrap();
    refused("no package any more");
    fs::write(&shown, &whole[..whole.len() - 1]).unwrap();
    refused("cut short");
    // The hard one: signed by the same key, with the same manifest but for
    // the hash of its program.
    one_file(&rig, "shown", 0, b"another program", &publisher());
    assert_eq!(
        catalog
            .plan_install(&shown, None)
            .map(|other| other.shown.manifest),
        Ok(plan.shown.manifest.clone())
    );
    refused("another package that shows the same");
    fs::write(&shown, &whole).unwrap();
    assert!(catalog.install_planned(&plan).is_ok(), "the one shown");
}

#[test]
fn one_file_from_a_stranger_is_shown_as_such_and_one_that_is_no_package_is_refused() {
    let mut rig = Rig::new("host-one-file-refused");
    let strange = one_file(&rig, "strange", 0, &binary(0), &stranger());
    let other = rig.scratch.path().join("holiday.zip");
    fs::write(&other, b"PK\x03\x04".repeat(400)).unwrap();
    let catalog = catalog(&mut rig);
    let plan = catalog.plan_install(&strange, None).unwrap();
    assert_eq!(plan.shown.signature, SignatureState::UnknownKey);
    assert_eq!(
        catalog.install_planned(&plan),
        Err(PluginHostError::Untrusted)
    );
    for (path, expected) in [
        (&other, PluginHostError::Invalid),
        (
            &rig.scratch.path().join("gone.orplugin"),
            PluginHostError::Invalid,
        ),
    ] {
        assert_eq!(
            catalog.plan_install(path, None),
            Err(PlanError::Host(expected))
        );
    }
    assert!(rig.staging_is_empty());
}

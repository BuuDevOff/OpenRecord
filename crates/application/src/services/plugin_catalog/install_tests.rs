//! Planning and installing a package over the plugin host stand-in.

use std::sync::Arc;

use openrecord_domain::plugin::{PluginKind, PluginLimits, PluginManifest, VersionRange};

use super::*;
use crate::ports::plugin_host::SignatureState;
use crate::stand_ins::InMemoryPluginHost;

const HOST_API: PluginVersion = PluginVersion::new(0, 1, 0);

fn id() -> PluginId {
    PluginId::parse("org.example.notes").unwrap()
}

fn manifest(minor: u32, capabilities: &[Capability]) -> PluginManifest {
    PluginManifest {
        id: id(),
        name: "Notes".into(),
        version: PluginVersion::new(1, minor, 0),
        publisher: "Example".into(),
        license: "MIT".into(),
        kind: PluginKind::MediaProcess,
        host_api: VersionRange::compatible_with(HOST_API),
        capabilities: capabilities.to_vec(),
        limits: PluginLimits::DEFAULT,
    }
}

fn rig() -> (Arc<InMemoryPluginHost>, PluginCatalog) {
    let host = Arc::new(InMemoryPluginHost::default());
    for (path, manifest) in [
        ("one", manifest(1, &[Capability::Notify])),
        (
            "two",
            manifest(2, &[Capability::Notify, Capability::SwitchScenes]),
        ),
    ] {
        host.add_package(path, manifest, SignatureState::TrustedKey);
    }
    let catalog = PluginCatalog::new(host.clone(), HOST_API);
    (host, catalog)
}

#[test]
fn a_plan_says_what_it_does_and_stages_nothing() {
    let (host, catalog) = rig();
    let plan = catalog.plan_install(Path::new("one"), None).unwrap();
    assert_eq!(plan.change, InstallChange::New);
    assert_eq!(plan.added, []);
    assert!(!plan.restarts);
    assert_eq!(host.staged(), 0);
    assert_eq!(catalog.installed(), Ok(vec![]));

    let installed = catalog.install_planned(&plan).unwrap();
    assert_eq!(installed.status, PluginStatus::Disabled, "installed off");
    assert_eq!(installed.granted, [Capability::Notify]);
    assert_eq!(host.staged(), 0);

    catalog.enable(&id()).unwrap();
    let update = catalog.plan_install(Path::new("two"), Some(&id())).unwrap();
    let from = PluginVersion::new(1, 1, 0);
    assert_eq!(update.change, InstallChange::Update { from });
    assert_eq!(update.added, [Capability::SwitchScenes]);
    assert!(update.restarts);
    let updated = catalog.install_planned(&update).unwrap();
    assert_eq!(updated.previous, Some(from));

    let again = catalog.plan_install(Path::new("two"), None).unwrap();
    assert_eq!(again.change, InstallChange::Repair);
    let older = catalog.plan_install(Path::new("one"), None).unwrap();
    assert_eq!(
        older.change,
        InstallChange::Older {
            from: PluginVersion::new(1, 2, 0)
        }
    );
}

#[test]
fn a_package_that_is_no_longer_the_one_shown_is_not_installed() {
    let (host, catalog) = rig();
    let plan = catalog.plan_install(Path::new("one"), None).unwrap();
    // Replaced on disk by a package that asks for more.
    host.replace_package("one", &manifest(1, &[Capability::ControlOutputs]));
    assert_eq!(
        catalog.install_planned(&plan),
        Err(PluginHostError::Damaged)
    );
    assert_eq!(catalog.installed(), Ok(vec![]));
    assert_eq!(host.staged(), 0, "the copy is not kept");
}

#[test]
fn a_package_whose_files_changed_under_the_same_manifest_is_not_installed() {
    let (host, catalog) = rig();
    let plan = catalog.plan_install(Path::new("one"), None).unwrap();
    host.change_files();
    assert_eq!(
        catalog.install_planned(&plan),
        Err(PluginHostError::Damaged)
    );
    assert_eq!(catalog.installed(), Ok(vec![]));
    assert_eq!(host.staged(), 0, "the copy is not kept");
    // Shown again, it is the one shown.
    let plan = catalog.plan_install(Path::new("one"), None).unwrap();
    assert!(catalog.install_planned(&plan).is_ok());
}

#[test]
fn a_package_gone_since_it_was_shown_is_said_to_be_missing_files() {
    let (host, catalog) = rig();
    let plan = catalog.plan_install(Path::new("one"), None).unwrap();
    // Its folder or its drive went: what is left there is no package. The
    // user picked the right file, so that is not what is said.
    host.refuse_package("one", PluginHostError::Invalid);
    assert_eq!(
        catalog.install_planned(&plan),
        Err(PluginHostError::Damaged)
    );
    // Any other reason stays as it is.
    host.refuse_package("one", PluginHostError::Storage);
    assert_eq!(
        catalog.install_planned(&plan),
        Err(PluginHostError::Storage)
    );
    assert_eq!(catalog.installed(), Ok(vec![]));
    assert_eq!(host.staged(), 0);
}

#[test]
fn a_refused_package_or_another_plugins_is_not_offered() {
    let (host, catalog) = rig();
    for error in [
        PluginHostError::Unsigned,
        PluginHostError::Untrusted,
        PluginHostError::Revoked,
        PluginHostError::Damaged,
        PluginHostError::NewerFormat,
    ] {
        host.refuse_package("bad", error);
        assert_eq!(
            catalog.plan_install(Path::new("bad"), None),
            Err(PlanError::Host(error))
        );
    }
    let other = PluginId::parse("org.example.other").unwrap();
    assert_eq!(
        catalog.plan_install(Path::new("one"), Some(&other)),
        Err(PlanError::OtherPlugin {
            name: "Notes".into()
        })
    );
    // Accepted by the host, not runnable here: refused before it is shown.
    let mut later = manifest(3, &[]);
    later.host_api = VersionRange::compatible_with(PluginVersion::new(0, 2, 0));
    host.add_package("later", later, SignatureState::TrustedKey);
    assert_eq!(
        catalog.plan_install(Path::new("later"), None),
        Err(PlanError::Host(PluginHostError::Incompatible))
    );
    // A review the catalog refuses leaves no copy behind either.
    assert_eq!(
        catalog.review(Path::new("later")),
        Err(PluginHostError::Incompatible)
    );
    assert_eq!(host.staged(), 0);
}

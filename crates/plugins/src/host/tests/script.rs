//! Scripts, which `or` runs (ADR-0454). That it does is tested with it, in
//! `apps/cli/tests`.

use super::*;
use crate::pack::{one_file, pack_script, PackError};

/// A package of a script in one file, checked as any.
fn package(rig: &Rig) -> PathBuf {
    let root = rig.scratch.path();
    let description = serde_json::json!({
        "format": "openrecord.plugin",
        "version": 5,
        "id": id().as_str(),
        "name": "Notes",
        "plugin_version": "1.0.0",
        "publisher": "Example",
        "license": "MIT",
        "kind": "script",
        "host_api": "0.1.3",
        "capabilities": ["notify"],
    });
    fs::write(root.join("plugin.json"), description.to_string()).unwrap();
    let files = [
        ("main.lua".to_owned(), b"return {}".to_vec()),
        ("lib/a.lua".to_owned(), b"return 1".to_vec()),
    ];
    let folder = pack_script(
        &root.join("plugin.json"),
        "main.lua",
        &files,
        &root.join("folder"),
        &publisher(),
    )
    .unwrap();
    let file = root.join("notes.orplugin");
    one_file(&folder, &file).unwrap();
    file
}

#[test]
fn a_script_is_installed_with_its_files_and_started_with_the_script_host() {
    let mut rig = Rig::new("host-script");
    let review = rig.host.review(&package(&rig)).unwrap();
    assert_eq!(review.manifest.kind, PluginKind::Script);
    rig.host.install(review, &[Capability::Notify]).unwrap();
    let folder = rig.version_folder("1.0.0");
    assert_eq!(fs::read(folder.join("lib/a.lua")).unwrap(), b"return 1");

    // Without the program that runs it, it is not turned on, and says so.
    let refused = rig.host.set_enabled(&id(), true);
    assert_eq!(refused, Err(PluginHostError::NoScriptHost));
    let program = rig.scratch.path().join("or program");
    let config = || config(rig.data(), trust()).with_script_host(Some(program.clone()));
    let host = PackageHost::open(config()).unwrap();
    assert_eq!(
        host.set_enabled(&id(), true),
        Err(PluginHostError::NoScriptHost),
        "not there"
    );
    fs::write(&program, b"a program").unwrap();
    host.set_enabled(&id(), true).unwrap();

    let inner = host.lock();
    let entry = inner.state.entry(&id()).unwrap();
    let checked = host.check_installed(&inner, &id(), &entry.active).unwrap();
    let data = host.data_folder(&id());
    let launch = host.launch(&checked, folder.clone(), data.clone()).unwrap();
    drop(inner);
    assert_eq!(launch.program, program);
    assert_eq!(
        launch.args,
        [
            "script-host".as_ref(),
            "main.lua".as_ref(),
            "--package".as_ref(),
            folder.as_os_str()
        ]
    );
    assert_eq!(launch.working_dir, data);
    host.set_enabled(&id(), false).unwrap();

    // A file of it changed since: it is not started.
    fs::write(folder.join("lib/a.lua"), b"return 2").unwrap();
    assert_eq!(host.set_enabled(&id(), true), Err(PluginHostError::Damaged));
    drop(host);
    rig.reopen(trust());
}

#[test]
fn a_script_is_packaged_from_its_files_alone() {
    let rig = Rig::new("host-script-pack");
    package(&rig);
    let root = rig.scratch.path();
    let description = root.join("plugin.json");
    let pack = |entry: &str, path: &str| {
        let files = [(path.to_owned(), b"return {}".to_vec())];
        let into = root.join("refused");
        let packed = pack_script(&description, entry, &files, &into, &publisher());
        assert!(!into.exists());
        packed.unwrap_err()
    };
    assert!(matches!(
        pack("main.lua", "other.lua"),
        PackError::Manifest(_)
    ));
    assert!(matches!(
        pack("main.png", "main.png"),
        PackError::Manifest(_)
    ));
    assert!(matches!(
        pack("../a.lua", "../a.lua"),
        PackError::ProgramName(_)
    ));
    let programs = [(Target::current().unwrap(), root.join("plugin.json"))];
    let packed = crate::pack::pack(&description, &programs, &root.join("refused"), &publisher());
    assert!(matches!(packed, Err(PackError::NotPrograms)));
}

//! Effects for the graphics card, which no program runs (ADR-0455).

use super::*;
use crate::pack::{one_file, Draft};

const EFFECT: &str = r#"{"passes": [{"shader": "blur.wgsl"}]}"#;

/// A package of the kind `effect` in one file, its description `effect`.
fn package(rig: &Rig, name: &str, effect: &str) -> PathBuf {
    let root = rig.scratch.path();
    let description = serde_json::json!({
        "format": "openrecord.plugin",
        "version": 6,
        "id": id().as_str(),
        "name": "Blur",
        "plugin_version": "1.0.0",
        "publisher": "Example",
        "license": "MIT",
        "kind": "effect",
        "host_api": "0.1.4",
        "capabilities": ["gpu-filter"],
    });
    fs::write(root.join("plugin.json"), description.to_string()).unwrap();
    let files = vec![
        ("effect.json".to_owned(), effect.as_bytes().to_vec()),
        ("blur.wgsl".to_owned(), b"fn effect() {}".to_vec()),
    ];
    let draft = Draft::of_effect(&root.join("plugin.json"), "effect.json", files).unwrap();
    let folder = root.join(name);
    draft.write(&folder, &publisher()).unwrap();
    let file = root.join(format!("{name}.orplugin"));
    one_file(&folder, &file).unwrap();
    file
}

#[test]
fn an_effect_is_on_without_a_program_and_gone_when_it_is_off() {
    let rig = Rig::new("host-effect");
    let review = rig.host.review(&package(&rig, "blur", EFFECT)).unwrap();
    assert_eq!(review.manifest.kind, PluginKind::Effect);
    rig.host.install(review, &[Capability::GpuFilter]).unwrap();
    assert!(rig.host.card_effect(&id()).is_none());

    // Off, it still says what it is: it may hide its source.
    assert_eq!(rig.host.read_effect(&id()).unwrap().shaders.len(), 1);

    rig.host.set_enabled(&id(), true).unwrap();
    let effect = rig.host.card_effect(&id()).unwrap();
    assert_eq!(&*effect.shaders[0], "fn effect() {}");
    assert_eq!(rig.host.lock().supervisors.len(), 0, "no program");
    let status = |host: &PackageHost| host.installed().unwrap()[0].status;
    assert_eq!(status(&rig.host), PluginStatus::Running);

    // It is on again at the next launch.
    let again = PackageHost::open(config(rig.data(), trust())).unwrap();
    assert_eq!(status(&again), PluginStatus::NotStarted);
    assert_eq!(again.start_enabled(), []);
    assert!(again.card_effect(&id()).is_some());

    rig.host.set_enabled(&id(), false).unwrap();
    assert!(rig.host.card_effect(&id()).is_none());
    assert_eq!(status(&rig.host), PluginStatus::Disabled);
}

#[test]
fn an_effect_that_breaks_a_rule_is_not_installed() {
    let rig = Rig::new("host-effect-broken");
    for (name, broken) in [
        ("missing", r#"{"passes": [{"shader": "gone.wgsl"}]}"#),
        ("none", r#"{"passes": []}"#),
        ("text", "not json"),
    ] {
        let review = rig.host.review(&package(&rig, name, broken));
        assert_eq!(review.map(drop), Err(PluginHostError::Invalid), "{name}");
    }
}

#[test]
fn an_effect_the_registry_revokes_is_off_at_once() {
    let rig = Rig::new("host-effect-revoked");
    let review = rig.host.review(&package(&rig, "blur", EFFECT)).unwrap();
    rig.host.install(review, &[Capability::GpuFilter]).unwrap();
    rig.host.set_enabled(&id(), true).unwrap();
    assert!(rig.host.card_effect(&id()).is_some());

    let revoking = mirror(&rig, 1, &publisher(), true);
    assert_eq!(rig.host.refresh_registry(&revoking), Ok(vec![id()]));
    assert!(
        rig.host.card_effect(&id()).is_none(),
        "its shaders are gone"
    );
    assert_eq!(rig.only().status, PluginStatus::Disabled);
}

#[test]
fn another_package_of_the_same_version_is_read_anew() {
    const TWO_PASSES: &str = r#"{"passes": [{"shader": "blur.wgsl"}, {"shader": "blur.wgsl"}]}"#;
    let rig = Rig::new("host-effect-read-anew");
    let passes = |host: &PackageHost| host.read_effect(&id()).unwrap().description.passes.len();
    let review = rig.host.review(&package(&rig, "one", EFFECT)).unwrap();
    rig.host.install(review, &[Capability::GpuFilter]).unwrap();
    assert_eq!(passes(&rig.host), 1);

    // Removed, then another package that says the same version, off as well.
    rig.host.uninstall(&id(), true).unwrap();
    let review = rig.host.review(&package(&rig, "two", TWO_PASSES)).unwrap();
    rig.host.install(review, &[Capability::GpuFilter]).unwrap();
    assert_eq!(passes(&rig.host), 2, "not the removed one's");

    // Repaired with the first one again: the folder has another name.
    let review = rig.host.review(&package(&rig, "again", EFFECT)).unwrap();
    rig.host.install(review, &[Capability::GpuFilter]).unwrap();
    assert_eq!(passes(&rig.host), 1);
}

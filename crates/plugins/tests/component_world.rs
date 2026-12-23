//! The published interface `wit/openrecord-plugin.wit` is the one the app
//! serves (ADR-0311): a host generated from that file, as a plugin's
//! author generates the other side, links and runs the example component,
//! which the app's own check accepts.

use std::collections::BTreeMap;

use openrecord_domain::plugin::{
    Capability, PluginId, PluginKind, PluginLimits, PluginManifest, PluginVersion, VersionRange,
};
use openrecord_plugins::compatibility::HOST_API_VERSION;
use openrecord_plugins::component::check;
use wasmtime::component::{Component, HasSelf, Linker};
use wasmtime::{Engine, Store};

use self::world::openrecord::plugin::types::Refusal;
use self::world::openrecord::plugin::{log, notify, storage, types};

#[allow(missing_docs, unreachable_pub, clippy::all, clippy::pedantic)]
mod world {
    wasmtime::component::bindgen!({ path: "wit", world: "plugin" });
}

#[allow(missing_docs, unreachable_pub, clippy::all, clippy::pedantic)]
mod sound_world {
    wasmtime::component::bindgen!({ path: "wit", world: "sound-source" });
}

/// What the plugin did through the generated interfaces.
#[derive(Default)]
struct Generated {
    logs: Vec<String>,
    shown: Vec<String>,
    kept: BTreeMap<String, String>,
}

impl types::Host for Generated {}

impl log::Host for Generated {
    fn write(&mut self, text: String) {
        self.logs.push(text);
    }
}

impl notify::Host for Generated {
    fn show(&mut self, text: String) -> Result<(), Refusal> {
        self.shown.push(text);
        Ok(())
    }
}

impl storage::Host for Generated {
    fn store(&mut self, key: String, value: String) -> Result<(), Refusal> {
        self.kept.insert(key, value);
        Ok(())
    }

    fn load(&mut self, key: String) -> Result<Option<String>, Refusal> {
        Ok(self.kept.get(&key).cloned())
    }
}

/// Imports `log`, which the example does not.
const LOGGING: &str = r#"(component
  (import "openrecord:plugin/log@0.1.0" (instance $log
    (export "write" (func (param "text" string)))))
  (core module $Memory (memory (export "memory") 1) (data (i32.const 0) "hello"))
  (core instance $memory (instantiate $Memory))
  (core func $write (canon lower (func $log "write") (memory (core memory $memory "memory"))))
  (core module $Main
    (import "host" "write" (func $write (param i32 i32)))
    (func (export "init") (call $write (i32.const 0) (i32.const 5)))
    (func (export "tick")))
  (core instance $main (instantiate $Main
    (with "host" (instance (export "write" (func $write))))))
  (func (export "init") (canon lift (core func $main "init")))
  (func (export "tick") (canon lift (core func $main "tick"))))"#;

fn manifest(capabilities: Vec<Capability>) -> PluginManifest {
    PluginManifest {
        id: PluginId::parse("org.example.world").unwrap(),
        name: "World".into(),
        version: PluginVersion::new(1, 0, 0),
        publisher: "Example".into(),
        license: "MIT".into(),
        kind: PluginKind::Component,
        host_api: VersionRange::compatible_with(HOST_API_VERSION),
        capabilities,
        limits: PluginLimits::DEFAULT,
    }
}

#[test]
fn the_example_sound_source_follows_the_published_interface() {
    let folder = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("component-sound-world-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let bytes = wat::parse_str(include_str!("../components/tone.wat")).unwrap();
    let file = folder.join("plugin.wasm");
    std::fs::write(&file, &bytes).unwrap();
    assert_eq!(
        check(&file, &manifest(vec![Capability::AudioSource])),
        Ok(())
    );
    let engine = Engine::default();
    let component = Component::from_binary(&engine, &bytes).unwrap();
    let mut store = Store::new(&engine, ());
    let plugin =
        sound_world::SoundSource::instantiate(&mut store, &component, &Linker::new(&engine))
            .unwrap();
    plugin.call_init(&mut store).unwrap();
    for _ in 0..2 {
        let (rate, channels, samples) = plugin.call_make_sound(&mut store, 20).unwrap();
        assert_eq!((rate, channels, samples.len()), (44_100, 1, 882));
    }
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_component_the_app_accepts_runs_in_a_host_made_from_the_published_interface() {
    let folder = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("component-world-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let engine = Engine::default();
    let mut linker = Linker::new(&engine);
    world::Plugin::add_to_linker::<_, HasSelf<_>>(&mut linker, |state: &mut Generated| state)
        .unwrap();
    let mut store = Store::new(&engine, Generated::default());
    for text in [include_str!("../components/run_counter.wat"), LOGGING] {
        let bytes = wat::parse_str(text).unwrap();
        let file = folder.join("plugin.wasm");
        std::fs::write(&file, &bytes).unwrap();
        let manifest = manifest(vec![
            Capability::Notify,
            Capability::Storage { quota_bytes: 64 },
        ]);
        assert_eq!(check(&file, &manifest), Ok(()));
        let component = Component::from_binary(&engine, &bytes).unwrap();
        let plugin = world::Plugin::instantiate(&mut store, &component, &linker).unwrap();
        plugin.call_init(&mut store).unwrap();
        plugin.call_tick(&mut store).unwrap();
    }
    let done = store.into_data();
    assert_eq!(done.shown, ["Runs so far: 1"]);
    assert_eq!(done.kept, BTreeMap::from([("runs".into(), "1".into())]));
    assert_eq!(done.logs, ["hello"]);
    let _ = std::fs::remove_dir_all(&folder);
}

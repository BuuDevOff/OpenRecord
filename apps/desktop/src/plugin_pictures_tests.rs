//! The bridge between the views of a scene and the plugin runtime of the
//! run (ADR-0306): it answers before the host opens, once it is open and
//! after it is gone. No plugin is installed, so no process runs.

use openrecord_plugins::host::{HostConfig, PackageHost};
use openrecord_plugins::trust::TrustStore;

use super::*;

#[test]
fn the_views_follow_the_runtime_from_its_start_to_its_end() {
    let id = PluginView {
        plugin: PluginId::parse("org.example.clock").unwrap(),
        settings: std::collections::BTreeMap::new(),
        place: None,
    };
    let plugins = AppPlugins::default();
    plugins.want(&id, Duration::ZERO);
    let (before, shown) = plugins.shown(&id);
    assert!(matches!(shown, PluginPicture::NotRunning));

    let folder = std::env::temp_dir().join(format!(
        "openrecord-desktop-plugin-pictures-{}",
        std::process::id()
    ));
    let config = HostConfig::new(folder.clone(), TrustStore::default());
    let host = Arc::new(PackageHost::open(config).unwrap());
    let runtime = Arc::new(PluginRuntime::new(host, Arc::default()));
    plugins.follow(&runtime);
    let (open, shown) = plugins.shown(&id);
    assert!(matches!(shown, PluginPicture::NotRunning));
    assert_ne!(open, before, "a view takes what the runtime says");
    assert!(!runtime.is_polling(), "looking starts nothing");

    // The views do not keep the runtime alive past the app's exit.
    assert_eq!(Arc::strong_count(&runtime), 1);
    drop(runtime);
    assert_eq!(plugins.shown(&id).0, before);
    let _ = std::fs::remove_dir_all(&folder);
}

//! The plugin wiring of the composition root over temporary folders: what
//! the Plugins page gets, and that a launch starts no plugin process
//! unless the user turned one on before, and none in safe mode. No
//! plugin program exists in these folders, so nothing is ever spawned.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use openrecord_application::ports::plugin_host::PluginHostError;
use openrecord_application::ports::start_history::StartRecord;
use openrecord_application::services::plugin_catalog::{PluginEvent, PluginEventKind};
use openrecord_domain::plugin::PluginId;

use super::*;
use openrecord_plugins::host::layout::PLUGINS_DIR;

/// How long a test waits for the launch thread before it fails: long, so
/// a loaded machine does not fail it.
const PATIENCE: Duration = Duration::from_secs(60);

/// A fresh config directory for one test.
fn config_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join("openrecord-desktop-plugins")
        .join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn id() -> PluginId {
    PluginId::parse("org.example.notes").unwrap()
}

/// A `plugins.json` saying the user turned `org.example.notes` on in an
/// earlier run. Its files are missing, so starting it fails before any
/// process is spawned.
fn turned_on_before(config: &std::path::Path) {
    let data = config.join(PLUGINS_DIR);
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(
        data.join("plugins.json"),
        r#"{"format":"openrecord.plugins","version":1,"plugins":[{"id":"org.example.notes","active":{"version":"1.0.0","folder":"1.0.0"},"previous":null,"granted":["notify"],"enabled":true}]}"#,
    )
    .unwrap();
}

#[test]
fn without_a_config_directory_there_is_no_plugin_catalog() {
    let (services, running) = with_plugins(UiServices::in_memory(), None, false);
    assert!(services.plugins.is_none());
    assert!(running.runtime().is_none());
}

#[test]
fn a_damaged_plugin_list_is_left_as_it_is_and_opens_no_catalog() {
    let config = config_dir("damaged");
    let list = config.join(PLUGINS_DIR).join("plugins.json");
    std::fs::create_dir_all(config.join(PLUGINS_DIR)).unwrap();
    // Cut short, and one a later version wrote.
    for damaged in [
        r#"{"format":"openrecord.plugins","version":1,"plu"#,
        r#"{"format":"openrecord.plugins","version":3,"plugins":[]}"#,
    ] {
        std::fs::write(&list, damaged).unwrap();
        let (services, running) = with_plugins(UiServices::in_memory(), Some(&config), false);
        // The page then says the folder could not be read.
        assert!(services.plugins.is_none());
        assert!(running.runtime().is_none());
        assert_eq!(std::fs::read_to_string(&list).unwrap(), damaged);
    }
    let _ = std::fs::remove_dir_all(&config);
}

#[test]
fn a_launch_with_no_plugin_turned_on_starts_nothing() {
    let config = config_dir("none");
    let (services, running) = with_plugins(UiServices::in_memory(), Some(&config), false);
    let runtime = running
        .runtime()
        .expect("the host opens on a writable folder");
    let catalog = services.plugins.expect("the Plugins page gets a catalog");
    assert_eq!(catalog.installed(), Ok(Vec::new()));
    // No start was asked for and no thread polls: no process can run.
    assert!(!runtime.launched());
    assert!(!runtime.is_polling());
    assert!(runtime.host().is_idle());
    assert_eq!(catalog.events().take(), Vec::new());
    drop(running);
    let _ = std::fs::remove_dir_all(&config);
}

#[test]
fn safe_mode_starts_no_plugin_and_keeps_them_turned_on() {
    let config = config_dir("safe");
    turned_on_before(&config);
    let (services, running) = with_plugins(UiServices::in_memory(), Some(&config), true);
    let runtime = running.runtime().unwrap();
    assert!(!runtime.launched());
    assert!(!runtime.is_polling());
    assert!(runtime.host().is_idle());
    // Still on, for the next normal start.
    assert!(runtime.host().any_enabled());
    let catalog = services.plugins.unwrap();
    assert_eq!(catalog.events().take(), Vec::new());
    drop(running);
    let _ = std::fs::remove_dir_all(&config);
}

/// The mode the app hands over, over a plugin the user turned on.
#[test]
fn a_safe_run_starts_no_plugin_and_a_normal_one_does() {
    let config = config_dir("mode");
    turned_on_before(&config);
    let launched = |mode| {
        let (_services, running) = for_run(UiServices::in_memory(), Some(&config), mode);
        running.runtime().unwrap().launched()
    };
    let safe = StartupMode::decide(true, StartRecord::default());
    assert!(!launched(safe), "a safe start started the plugin");
    let normal = StartupMode::decide(false, StartRecord::default());
    assert!(launched(normal), "a normal start left the plugin off");
    let _ = std::fs::remove_dir_all(&config);
}

#[test]
fn a_plugin_turned_on_before_is_started_at_launch_and_a_failure_is_told() {
    let config = config_dir("launch");
    turned_on_before(&config);
    let (services, running) = with_plugins(UiServices::in_memory(), Some(&config), false);
    let runtime = running.runtime().unwrap();
    let catalog = services.plugins.unwrap();
    assert!(runtime.launched());
    // Its files are missing: the start fails before a process could be
    // spawned, the plugin is turned off and the user is told.
    let deadline = Instant::now() + PATIENCE;
    let mut told: Vec<PluginEvent> = Vec::new();
    while told.is_empty() {
        assert!(Instant::now() < deadline, "the failed start was not told");
        std::thread::sleep(Duration::from_millis(10));
        told.extend(catalog.events().take());
    }
    assert_eq!(told[0].plugin, id());
    assert_eq!(
        told[0].kind,
        PluginEventKind::NotStarted(PluginHostError::Damaged)
    );
    assert!(!runtime.host().any_enabled());
    assert!(runtime.host().is_idle());
    // Its manifest cannot be read: the page names it by its identifier,
    // to be installed again or uninstalled.
    assert_eq!(catalog.installed().map(|plugins| plugins.len()), Ok(0));
    assert_eq!(catalog.unreadable(), [id()]);
    catalog.uninstall(&id(), true).unwrap();
    assert_eq!(catalog.unreadable(), []);
    drop(running);
    let _ = std::fs::remove_dir_all(&config);
}

#[test]
fn plugin_processes_start_through_the_system_launcher() {
    let config = host_config(std::env::temp_dir(), TrustStore::default());
    let launcher = format!("{:?}", config.launcher);
    if cfg!(windows) {
        assert_eq!(launcher, "SystemPluginLauncher");
    } else {
        assert_eq!(launcher, "UnconfinedLauncher");
    }
}

#[test]
fn scripts_run_in_the_command_beside_the_app() {
    let config = host_config(std::env::temp_dir(), TrustStore::default());
    let program = config.script_host.unwrap();
    let app = std::env::current_exe().unwrap();
    assert_eq!(program.parent(), app.parent());
    let name = if cfg!(windows) { "or.exe" } else { "or" };
    assert_eq!(program.file_name().unwrap(), name);
}

#[test]
#[ignore = "needs the network"]
fn the_list_of_the_site_is_read_and_its_signature_is_good() {
    let config = config_dir("site");
    let (services, _running) = with_plugins(UiServices::in_memory(), Some(&config), false);
    let registry = services.plugin_registry.expect("the site's registry");
    // An error if the signature, the format or the date is not good.
    let read = registry.refresh();
    assert!(read.is_ok(), "{read:?}");
    let _ = std::fs::remove_dir_all(&config);
}

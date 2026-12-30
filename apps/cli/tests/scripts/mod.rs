//! A script packaged, signed, installed and run as a user's would be: by
//! the plugin host, in the `or` program, under the system's launcher.

#![allow(dead_code, reason = "each file of tests uses a part of it")]

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use openrecord_application::ports::plugin_host::PluginHostPort;
use openrecord_application::ports::plugin_process::{PluginLaunch, PluginLauncher, PluginPipes};
use openrecord_domain::plugin::PluginId;
use openrecord_plugins::host::{HostConfig, PackageHost, PluginChange};
use openrecord_plugins::media::PluginMedia;
use openrecord_plugins::pack::pack_script;
use openrecord_plugins::protocol::{Call, Outcome};
use openrecord_plugins::signature::SigningKey;
use openrecord_plugins::supervisor::CallHandler;
use openrecord_plugins::trust::{Publisher, TrustStore};

/// Long, so a loaded machine does not fail a test.
const PATIENCE: Duration = Duration::from_secs(60);

/// The launcher of the app, counting what it starts.
#[derive(Debug, Default)]
struct Launcher(AtomicU32);

impl PluginLauncher for Launcher {
    fn launch(&self, launch: &PluginLaunch<'_>) -> std::io::Result<PluginPipes> {
        self.0.fetch_add(1, Ordering::Relaxed);
        #[cfg(windows)]
        let system = openrecord_platform::SystemPluginLauncher;
        #[cfg(not(windows))]
        let system = openrecord_plugins::process::UnconfinedLauncher;
        system.launch(launch)
    }
}

/// What the script asked for.
#[derive(Debug, Default)]
pub struct Asked {
    pub calls: Vec<Call>,
    pub logs: Vec<String>,
    pub changes: Vec<PluginChange>,
}

impl CallHandler for Asked {
    fn call(&mut self, _plugin: &PluginId, call: &Call) -> Outcome {
        self.calls.push(call.clone());
        Outcome::Done
    }

    fn log(&mut self, _plugin: &PluginId, text: &str) {
        self.logs.push(text.to_owned());
    }
}

/// One script, turned on. A thread polls its host as the app does.
pub struct Script {
    root: PathBuf,
    host: Arc<PackageHost>,
    launcher: Arc<Launcher>,
    id: PluginId,
    pub media: Arc<PluginMedia>,
    asked: Arc<Mutex<Asked>>,
    polling: Option<std::thread::JoinHandle<()>>,
    ended: Arc<std::sync::atomic::AtomicBool>,
}

impl Script {
    /// Package `files`, the first one being the entry, with the
    /// `capabilities` it asks for, install it and turn it on.
    pub fn start(name: &str, capabilities: &serde_json::Value, files: &[(&str, &[u8])]) -> Self {
        Self::start_with(name, capabilities, files, 64 << 20)
    }

    pub fn start_with(
        name: &str,
        capabilities: &serde_json::Value,
        files: &[(&str, &[u8])],
        memory_bytes: u64,
    ) -> Self {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("scripts {name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let id = format!("org.example.{name}");
        let description = serde_json::json!({
            "format": "openrecord.plugin",
            "version": 5,
            "id": id,
            "name": name,
            "plugin_version": "1.0.0",
            "publisher": "Example",
            "license": "MIT",
            "kind": "script",
            "host_api": "0.1.3",
            "capabilities": capabilities,
            "limits": { "memory_bytes": memory_bytes },
        });
        std::fs::write(root.join("plugin.json"), description.to_string()).unwrap();
        let key = SigningKey::from_seed(&[7; 32]);
        let owned: Vec<(String, Vec<u8>)> = files
            .iter()
            .map(|(path, bytes)| ((*path).to_owned(), bytes.to_vec()))
            .collect();
        let package = pack_script(
            &root.join("plugin.json"),
            files[0].0,
            &owned,
            &root.join("package"),
            &key,
        )
        .unwrap();
        let publisher = Publisher {
            name: "Example".into(),
            key: key.public_key(),
            id_prefix: None,
        };
        let trust = TrustStore::new(None, vec![publisher]).unwrap();
        let launcher = Arc::new(Launcher::default());
        let config = HostConfig::new(root.join("plugins of a user"), trust)
            .with_launcher(Arc::clone(&launcher) as Arc<dyn PluginLauncher>)
            .with_script_host(Some(env!("CARGO_BIN_EXE_or").into()));
        let host = Arc::new(PackageHost::open(config).unwrap());
        let review = host.review(&package).unwrap();
        let granted = review.manifest.capabilities.clone();
        host.install(review, &granted).unwrap();
        let id = PluginId::parse(&id).unwrap();
        host.set_enabled(&id, true).unwrap();
        let mut script = Self {
            media: host.media(&id),
            asked: Arc::default(),
            ended: Arc::default(),
            polling: None,
            root,
            host,
            launcher,
            id,
        };
        script.poll();
        script
    }

    fn poll(&mut self) {
        let (host, asked) = (Arc::clone(&self.host), Arc::clone(&self.asked));
        let ended = Arc::clone(&self.ended);
        self.polling = Some(std::thread::spawn(move || {
            while !ended.load(Ordering::Acquire) {
                let mut kept = asked.lock().unwrap();
                let changes = host.poll(&mut *kept);
                kept.changes.extend(changes);
                drop(kept);
                std::thread::sleep(Duration::from_millis(10));
            }
        }));
    }

    /// Wait until `seen` finds what it looks for.
    pub fn wait<T>(&self, what: &str, mut seen: impl FnMut(&Self, &Asked) -> Option<T>) -> T {
        let deadline = Instant::now() + PATIENCE;
        loop {
            let asked = self.asked.lock().unwrap();
            if let Some(found) = seen(self, &asked) {
                return found;
            }
            assert!(
                Instant::now() < deadline,
                "waited too long for {what}: {asked:?}"
            );
            drop(asked);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    pub fn running(&self) {
        self.wait("the script to run", |script, _| {
            script.media.is_running().then_some(())
        });
    }

    /// The reason the script gave when it stopped.
    pub fn failure(&self) -> String {
        self.wait("the script to fail", |_, asked| {
            let mut reasons = asked.changes.iter().map(|change| change.reason.clone());
            reasons.find_map(|reason| reason)
        })
    }

    /// The processes started, all by the launcher.
    pub fn starts(&self) -> u32 {
        self.launcher.0.load(Ordering::Relaxed)
    }

    /// Turn it off, and say how long that took.
    pub fn stop(&self) -> Duration {
        let start = Instant::now();
        self.host.set_enabled(&self.id, false).unwrap();
        start.elapsed()
    }
}

impl Drop for Script {
    fn drop(&mut self) {
        self.ended.store(true, Ordering::Release);
        if let Some(polling) = self.polling.take() {
            let _ = polling.join();
        }
        self.host.stop_all();
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

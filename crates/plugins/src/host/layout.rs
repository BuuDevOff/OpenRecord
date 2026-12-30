//! Where the plugins' files are (ADR-0422): one folder, `plugins`, beside
//! the settings, which holds all there is to know of them.
//!
//! ```text
//! <config>/plugins/plugin-trust.json       whom the user trusts
//! <config>/plugins/plugins.json            the state (`state.rs`)
//! <config>/plugins/installed/<id>/<version>/
//! <config>/plugins/data/<id>/              a plugin's own data
//! <config>/plugins/marketplace/            the last registry list accepted
//! <config>/plugins/marketplace-showcase/   its pictures and longer texts
//! <config>/plugins/staging/                packages not installed yet
//! ```
//!
//! Versions up to 0.9.0-alpha.4 kept the trust file beside the settings and
//! the rest among the other files of `<config>/data`. [`bring_over`] moves
//! what they left, once.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::state::STATE_FILE_NAME;
use crate::trust::TRUST_FILE_NAME;

/// The folder of the plugins, beside the settings.
pub const PLUGINS_DIR: &str = "plugins";
/// Each installed version.
pub const INSTALLED_DIR: &str = "installed";
/// What each plugin keeps for itself.
pub const PLUGIN_DATA_DIR: &str = "data";
/// The last registry list accepted, and its signature.
pub const MARKETPLACE_DIR: &str = "marketplace";
/// What the site last said of the plugins beside that list, unsigned
/// (ADR-0453). The host neither reads nor writes it.
pub const SHOWCASE_DIR: &str = "marketplace-showcase";
/// Packages reviewed and not installed yet.
pub const STAGING_DIR: &str = "staging";

/// The folder of the plugins of `config`, made if it is missing, with what
/// an earlier version kept elsewhere moved into it. Nothing already there is
/// replaced.
///
/// Each move is a rename on one volume. The state goes last: stopped half
/// way, the next start goes on from there.
///
/// # Errors
///
/// When the folder cannot be made or a file cannot be moved. The host must
/// not be opened then: it would take the plugins for uninstalled.
pub fn bring_over(config: &Path) -> io::Result<PathBuf> {
    let plugins = config.join(PLUGINS_DIR);
    fs::create_dir_all(&plugins)?;
    let before = config.join("data");
    let moves = [
        (config.join(TRUST_FILE_NAME), TRUST_FILE_NAME),
        (before.join("plugins"), INSTALLED_DIR),
        (before.join("plugin-data"), PLUGIN_DATA_DIR),
        (before.join("plugin-registry"), MARKETPLACE_DIR),
        (before.join(STATE_FILE_NAME), STATE_FILE_NAME),
    ];
    for (from, name) in moves {
        let to = plugins.join(name);
        if from.try_exists()? && !to.try_exists()? {
            fs::rename(from, to)?;
        }
    }
    // Emptied at every start: nothing in it is kept.
    let _ = fs::remove_dir_all(before.join("plugin-staging"));
    Ok(plugins)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scratch::Scratch;

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn read(path: &Path) -> String {
        fs::read_to_string(path).unwrap()
    }

    /// The settings folder as 0.9.0-alpha.4 left it.
    fn earlier(config: &Path) {
        write(&config.join("plugin-trust.json"), "trust");
        let data = config.join("data");
        write(&data.join("plugins.json"), "state");
        write(&data.join("plugins/org.a.b/1.0.0/program"), "program");
        write(&data.join("plugin-data/org.a.b/notes"), "notes");
        write(&data.join("plugin-registry/index.json"), "index");
        write(&data.join("plugin-staging/1/program"), "staged");
        write(&data.join("clips.json"), "clips");
        write(&data.join("library.json"), "library");
    }

    #[test]
    fn what_an_earlier_version_kept_is_moved_once_and_nothing_else() {
        let scratch = Scratch::new("plugins-layout");
        let config = scratch.path();
        earlier(config);
        for _ in 0..2 {
            let plugins = bring_over(config).unwrap();
            assert_eq!(plugins, config.join("plugins"));
            assert_eq!(read(&plugins.join("plugin-trust.json")), "trust");
            assert_eq!(read(&plugins.join("plugins.json")), "state");
            assert_eq!(
                read(&plugins.join("installed/org.a.b/1.0.0/program")),
                "program"
            );
            assert_eq!(read(&plugins.join("data/org.a.b/notes")), "notes");
            assert_eq!(read(&plugins.join("marketplace/index.json")), "index");
        }
        assert!(!config.join("plugin-trust.json").exists());
        let mut left: Vec<_> = fs::read_dir(config.join("data"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort_unstable();
        assert_eq!(left, ["clips.json", "library.json"]);
    }

    #[test]
    fn a_move_stopped_half_way_goes_on_at_the_next_start() {
        let scratch = Scratch::new("plugins-layout-half");
        let config = scratch.path();
        earlier(config);
        let plugins = config.join("plugins");
        fs::create_dir_all(&plugins).unwrap();
        fs::rename(config.join("data/plugins"), plugins.join("installed")).unwrap();
        bring_over(config).unwrap();
        assert_eq!(read(&plugins.join("plugins.json")), "state");
        assert_eq!(read(&plugins.join("data/org.a.b/notes")), "notes");
    }

    #[test]
    fn what_is_already_there_is_never_replaced() {
        let scratch = Scratch::new("plugins-layout-kept");
        let config = scratch.path();
        write(&config.join("plugins/plugins.json"), "newer");
        write(&config.join("plugins/plugin-trust.json"), "newer");
        // As after going back to an earlier version for a while.
        earlier(config);
        let plugins = bring_over(config).unwrap();
        assert_eq!(read(&plugins.join("plugins.json")), "newer");
        assert_eq!(read(&plugins.join("plugin-trust.json")), "newer");
        assert_eq!(read(&config.join("data/plugins.json")), "state");
    }

    #[test]
    fn a_first_start_has_an_empty_folder() {
        let scratch = Scratch::new("plugins-layout-first");
        let plugins = bring_over(scratch.path()).unwrap();
        assert_eq!(fs::read_dir(plugins).unwrap().count(), 0);
    }
}

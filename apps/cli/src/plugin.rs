//! `or plugin`: the list of plugins the user adds to the Marketplace
//! ([`openrecord_plugins::added`]).
//!
//! Adding one reads what its package says of itself and writes it in the
//! list. It installs nothing and gives no trust: Open Record checks the
//! whole package and asks when the user installs it.

use std::ffi::OsStr;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use openrecord_domain::plugin::{Capability, PluginKind, PluginManifest};
use openrecord_plugins::added::{self, Added, Origin};
use openrecord_plugins::compatibility::{CompatibilityError, HOST_API_VERSION};
use openrecord_plugins::host::layout::PLUGINS_DIR;
use openrecord_plugins::host::{installed_version, kept_index};
use openrecord_plugins::manifest::Target;
use openrecord_plugins::package::{glance, CheckedPackage, Checks, PackageError, Unvouched};
use openrecord_plugins::registry::{ReleaseFile, MAX_FILE_BYTES};
use openrecord_plugins::signature::sha256_of_file;
use openrecord_plugins::trust::{TrustStore, TRUST_FILE_NAME};
use openrecord_updates::{is_link, FindError, FolderError, ReleaseFiles};

use crate::Failure;

/// Where the packages of links come from. The tests have one of their own.
pub trait Releases {
    /// The address of the package `link` leads to.
    fn find(&self, link: &str) -> Result<String, FindError>;
    /// Save the file at `address`, of at most `most` bytes, as `into`.
    fn save(&self, address: &str, most: u64, into: &Path) -> Result<(), FolderError>;
}

impl Releases for ReleaseFiles {
    fn find(&self, link: &str) -> Result<String, FindError> {
        Self::find(self, link)
    }

    fn save(&self, address: &str, most: u64, into: &Path) -> Result<(), FolderError> {
        Self::save(self, address, most, into)
    }
}

/// The folder of the plugins.
#[derive(Debug)]
pub struct Plugins(PathBuf);

/// A file that goes when it is no longer needed.
struct Temporary(PathBuf);

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

impl Plugins {
    /// That of the settings in `config`.
    pub fn of(config: &Path) -> Self {
        Self(config.join(PLUGINS_DIR))
    }

    fn added(&self) -> Result<Vec<Added>, Failure> {
        added::load(&self.0).map_err(|error| {
            format!(
                "the list of added plugins could not be read: {error}.\nIt is {}.",
                self.0.join(added::ADDED_FILE_NAME).display()
            )
        })
    }

    fn save(&self, list: &[Added]) -> Result<(), Failure> {
        fs::create_dir_all(&self.0)
            .and_then(|()| added::save(&self.0, list))
            .map_err(|error| format!("the list of added plugins could not be written: {error}."))
    }

    /// Add the plugin `what` names, in place of the one with its identifier.
    pub fn add(
        &self,
        what: &OsStr,
        releases: &dyn Releases,
        out: &mut dyn Write,
    ) -> Result<(), Failure> {
        let mut list = self.added()?;
        let link = what.to_str().map(str::trim).filter(|text| is_link(text));
        let (package, origin) = if let Some(link) = link {
            self.fetch(link, releases, out)?
        } else {
            let path = std::path::absolute(what)
                .map_err(|error| format!("this path cannot be read: {error}."))?;
            if !path.exists() {
                return Err(format!("there is nothing at {}.", path.display()));
            }
            (self.look(&path)?, Origin::Path(path))
        };
        let manifest = package.file.manifest();
        let new = Added::new(manifest, origin);
        let before = list.iter().position(|added| added.id == new.id);
        describe(&package, &new, out);
        match before {
            Some(at) => list[at] = new,
            None => list.push(new),
        }
        self.save(&list)?;
        say(
            out,
            if before.is_some() {
                "Updated in the Marketplace."
            } else {
                "Added to the Marketplace."
            },
        );
        say(
            out,
            "Open the Marketplace tab of Open Record to install it.",
        );
        Ok(())
    }

    fn fetch(
        &self,
        link: &str,
        releases: &dyn Releases,
        out: &mut dyn Write,
    ) -> Result<(CheckedPackage, Origin), Failure> {
        say(out, &format!("Reading {link}..."));
        let _ = out.flush();
        let address = releases.find(link).map_err(why_not_found)?;
        let saved = Temporary(
            std::env::temp_dir().join(format!("openrecord-or-{}.orplugin", std::process::id())),
        );
        releases
            .save(&address, MAX_FILE_BYTES, &saved.0)
            .map_err(|error| format!("the plugin could not be downloaded: {error}."))?;
        let package = self.look(&saved.0)?;
        let unread = |_| "the downloaded plugin could not be read.".to_owned();
        let size = fs::metadata(&saved.0).map_err(unread)?.len();
        let file = ReleaseFile {
            url: address,
            size,
            sha256: sha256_of_file(&saved.0, size)
                .ok_or("the downloaded plugin could not be read.")?,
        };
        let page = link.to_owned();
        Ok((package, Origin::Web { page, file }))
    }

    /// What the package at `path` says it is, and who vouches for it.
    fn look(&self, path: &Path) -> Result<CheckedPackage, Failure> {
        // A trust file with a mistake trusts nobody, as in Open Record.
        let trust = TrustStore::load(&self.0.join(TRUST_FILE_NAME))
            .map_or_default(TrustStore::or_open_record);
        let index = kept_index(&self.0, &trust);
        let checks = Checks {
            trust: &trust,
            index: index.as_ref(),
            unvouched: Unvouched::Show,
            host_api: HOST_API_VERSION,
            target: Target::current(),
        };
        glance(path, &checks).map_err(|error| why_not(error, path))
    }

    /// Take out the plugin `what` names: its title, identifier, link or path.
    pub fn delete(&self, what: &OsStr, out: &mut dyn Write) -> Result<(), Failure> {
        let mut list = self.added()?;
        let named: Vec<usize> = (0..list.len())
            .filter(|&at| is_named(&list[at], what))
            .collect();
        let at = match named.as_slice() {
            [] if list.is_empty() => return Err("you have not added any plugin.".to_owned()),
            [] => {
                return Err(format!(
                    "no plugin you added is named `{}`.\nRun `or plugin list` to see them.",
                    what.to_string_lossy()
                ))
            }
            [at] => *at,
            several => {
                let mut said = "several plugins have this title. Use an identifier:".to_owned();
                for &at in several {
                    said.push_str("\n  ");
                    said.push_str(list[at].id.as_str());
                }
                return Err(said);
            }
        };
        let gone = list.remove(at);
        self.save(&list)?;
        say(out, &format!("Removed {} from the Marketplace.", gone.name));
        if installed_version(&self.0, &gone.id).is_some() {
            say(
                out,
                "It is still installed. To uninstall it, open Settings > Plugins in Open Record.",
            );
        }
        Ok(())
    }

    /// Show the plugins the user added.
    pub fn list(&self, out: &mut dyn Write) -> Result<(), Failure> {
        let list = self.added()?;
        if list.is_empty() {
            say(out, "You have not added any plugin.");
            say(out, "Add one with `or plugin add <GitHub link or path>`.");
            return Ok(());
        }
        for (at, added) in list.iter().enumerate() {
            if at > 0 {
                say(out, "");
            }
            let state = match installed_version(&self.0, &added.id) {
                Some(version) if version == added.version => ", installed".to_owned(),
                Some(version) => format!(", {version} installed"),
                None => String::new(),
            };
            say(out, &format!("{} {}{state}", added.name, added.version));
            row(out, "Publisher", &added.publisher);
            row(out, "Identifier", added.id.as_str());
            row(out, "Source", &added.origin.to_string());
        }
        Ok(())
    }
}

/// Print a line. A reader that left is no error.
pub(crate) fn say(out: &mut dyn Write, line: &str) {
    let _ = writeln!(out, "{line}");
}

pub(crate) fn row(out: &mut dyn Write, name: &str, value: &str) {
    say(out, &format!("  {name:<12} {value}"));
}

/// What the user should know of a plugin before they add it.
fn describe(package: &CheckedPackage, new: &Added, out: &mut dyn Write) {
    let manifest = package.file.manifest();
    say(out, "");
    say(out, &format!("{} {}", manifest.name, manifest.version));
    row(out, "Publisher", &manifest.publisher);
    row(out, "Identifier", manifest.id.as_str());
    row(out, "Source", &new.origin.to_string());
    row(
        out,
        "Runs",
        match manifest.kind {
            PluginKind::MediaProcess => "as a program, with your rights",
            PluginKind::Component | PluginKind::Script => "in a sandbox",
            PluginKind::Effect => "on your graphics card, checked by Open Record",
        },
    );
    for (at, permission) in permissions(manifest).iter().enumerate() {
        row(out, if at == 0 { "Permissions" } else { "" }, permission);
    }
    say(out, "");
    if !package.signature.is_vouched() {
        say(
            out,
            "Warning: the registry has not checked this plugin, and it could be harmful.",
        );
        say(out, "Install it only if you know where it comes from.");
        say(out, "");
    }
}

pub(crate) fn permissions(manifest: &PluginManifest) -> Vec<String> {
    if manifest.capabilities.is_empty() {
        return vec!["none".to_owned()];
    }
    manifest
        .capabilities
        .iter()
        .map(|capability| {
            match capability {
                Capability::ReadScenes => "see your scenes",
                Capability::SwitchScenes => "switch scenes",
                Capability::ReadOutputState => "see whether you record or stream",
                Capability::ControlOutputs => "start and stop recordings and streams",
                Capability::ReadChat => "read your chat",
                Capability::SendChat => "send chat messages in your name",
                Capability::Notify => "show notifications",
                Capability::Storage { .. } => "keep data of its own",
                Capability::VideoSource => "provide a video source",
                Capability::AudioSource => "provide an audio source",
                Capability::AudioEffect => "process the sound of an audio track",
                Capability::VideoFilter => "process the video of a source",
                Capability::StreamOutput => "receive your live stream and send it elsewhere",
                Capability::ReadViewers => "see how many people watch your streams",
                Capability::GpuFilter => {
                    "change the picture of a source on your graphics card, without seeing it"
                }
                Capability::AudioAnalysis => {
                    "know the level, the frequencies and the shape of the wave of your sounds, up to 60 times a second; it tells when somebody speaks, and a plugin that kept it all could rebuild a rough copy of the sound"
                }
                Capability::MediaSession => "see what this computer plays",
                Capability::Hotkeys => "offer actions you can give shortcuts to",
                Capability::InputEvents => {
                    "see the keys and buttons you press while its overlay is shown in a scene"
                }
            }
            .to_owned()
        })
        .collect()
}

/// A link without what does not change where it leads.
fn plain_link(link: &str) -> String {
    let link = link.trim().to_ascii_lowercase();
    let link = link
        .strip_prefix("https://")
        .or_else(|| link.strip_prefix("http://"))
        .unwrap_or(&link);
    let link = link.strip_prefix("www.").unwrap_or(link);
    let link = link.trim_end_matches('/');
    link.strip_suffix(".git").unwrap_or(link).to_owned()
}

fn is_named(added: &Added, what: &OsStr) -> bool {
    if let Some(text) = what.to_str() {
        if added.name.to_lowercase() == text.trim().to_lowercase()
            || added.id.as_str() == text.trim()
        {
            return true;
        }
    }
    match &added.origin {
        Origin::Web { page, file } => what.to_str().is_some_and(|text| {
            is_link(text)
                && [page, &file.url]
                    .iter()
                    .any(|link| plain_link(link) == plain_link(text))
        }),
        Origin::Path(path) => std::path::absolute(what).is_ok_and(|given| same_path(path, &given)),
    }
}

/// Whether two whole paths are the same, a last separator aside. The folder
/// may be gone: nothing is read.
fn same_path(a: &Path, b: &Path) -> bool {
    let parts = |path: &Path| -> Vec<String> {
        path.components()
            .map(|part| {
                let part = part.as_os_str().to_string_lossy();
                if cfg!(windows) {
                    part.to_lowercase()
                } else {
                    part.into_owned()
                }
            })
            .collect()
    };
    parts(a) == parts(b)
}

fn why_not_found(error: FindError) -> Failure {
    match error {
        FindError::NotALink => "this is not a link to a GitHub repository, release or file.",
        FindError::Network => "GitHub could not be reached. Check your connection.",
        FindError::NotFound => "GitHub has no such public repository or release.",
        FindError::Later => "GitHub asks to wait before the next request. Try again in an hour.",
        FindError::NoPackage => "this repository has no release with an .orplugin file.",
        FindError::Several => {
            "this release has several .orplugin files. Give the link of the one you want."
        }
    }
    .to_owned()
}

fn why_not(error: PackageError, path: &Path) -> Failure {
    match error {
        PackageError::Unreadable if path.is_dir() => {
            "this folder holds no plugin: it has no openrecord-plugin.json that can be read."
                .to_owned()
        }
        PackageError::Unreadable => "this is not a plugin file.".to_owned(),
        PackageError::Untrusted => "its signature does not match, or the registry gives its \
                                    identifier to another publisher."
            .to_owned(),
        PackageError::Revoked => "the registry withdrew this version of the plugin.".to_owned(),
        PackageError::Incompatible(CompatibilityError::WrongSystem) => {
            "this plugin does not run on this computer.".to_owned()
        }
        PackageError::Incompatible(CompatibilityError::HostTooOld { .. }) => {
            "this plugin needs a newer version of Open Record.".to_owned()
        }
        PackageError::Incompatible(CompatibilityError::HostTooNew { .. }) => {
            "this plugin was made for an older version of Open Record.".to_owned()
        }
        other => format!("{other}."),
    }
}

#[cfg(test)]
#[path = "plugin_tests.rs"]
mod tests;

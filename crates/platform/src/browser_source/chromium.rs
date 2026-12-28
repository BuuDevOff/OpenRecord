//! A page drawn by a Chromium-family browser of this computer, without a
//! window (ADR-0399).
//!
//! Open Record ships no browser and links none: the page's process starts
//! the Chromium, Chrome, Edge, Brave or Vivaldi it finds ([`find`]),
//! headless, with its own sandbox on and a profile that is empty and
//! removed afterwards, and drives it over two pipes ([`pipe`]). The
//! browser sends a picture when the page changed, its transparency kept.
//!
//! What a page may not do is turned off before it loads: it opens no
//! window, download or dialog, gets no permission, and is muted. Every
//! address the page, its frames and its workers ask for passes through
//! [`requests`], redirects included.

mod find;
mod page;
mod picture;
mod pipe;
mod requests;

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use rustix::process::getuid;

use self::find::{browsers, Kind, Program};
use self::page::ChromiumPage;
use super::host::PageView;
use super::policy::Target;
use super::profile::ProfileFolder;
use super::protocol::{HostProblem, Opening};

/// Below the app and the games beside it: a page waits for them.
const NICE: i32 = 5;

/// Give way to the rest of the computer, the browser started from here
/// included.
pub(super) fn prepare_process() {
    let _ = rustix::process::nice(NICE);
}

/// Open the page of `opening`, drawn from [`PageView::turn`].
///
/// # Errors
///
/// This computer has no browser that can draw it, or its address may not
/// be opened.
pub(super) fn open(opening: &Opening) -> Result<Box<dyn PageView>, HostProblem> {
    let target = Target::of(&opening.page).ok_or(HostProblem::Failed)?;
    let programs: VecDeque<Program> = browsers(Path::new("/")).into();
    if programs.is_empty() {
        return Err(HostProblem::RuntimeMissing);
    }
    Ok(Box::new(ChromiumPage::new(opening, target, programs)?))
}

/// Where a browser keeps its files, and the variables it is given.
struct Place {
    profile: PathBuf,
    variables: Vec<(&'static str, String)>,
    /// The folder made here for a browser that cannot write in the page's
    /// own, removed with this.
    own: Option<ProfileFolder>,
}

impl Place {
    /// The place of `program` for a page whose folder is `given`; `None`
    /// when it has nowhere to write.
    fn of(program: &Program, given: &Path) -> Option<Self> {
        let path = ("PATH", "/usr/bin:/bin:/usr/sbin:/sbin".to_owned());
        let language = ("LANG", "C.UTF-8".to_owned());
        match program.kind {
            Kind::Plain => {
                let home = given.to_str()?.to_owned();
                let mut variables = vec![
                    ("XDG_CONFIG_HOME", format!("{home}/config")),
                    ("XDG_CACHE_HOME", format!("{home}/cache")),
                    ("XDG_DATA_HOME", format!("{home}/data")),
                    // No bus: nothing of the user's session answers it.
                    ("DBUS_SESSION_BUS_ADDRESS", "disabled:".to_owned()),
                    path,
                    language,
                ];
                // The browser puts a socket there, whose path has a limit.
                if home.len() < 56 {
                    variables.push(("TMPDIR", home.clone()));
                }
                variables.push(("HOME", home));
                Some(Self {
                    profile: given.join("browser"),
                    variables,
                    own: None,
                })
            }
            Kind::Snap => {
                // A snap sees its own folder of the user's home only, and
                // needs the session to start.
                let home = home_folder()?;
                let common = Path::new(&home).join("snap/chromium/common");
                let parent = common.join("openrecord-browser-source");
                ProfileFolder::sweep(&parent);
                let own = ProfileFolder::create(&parent).ok()?;
                let runtime = format!("/run/user/{}", getuid().as_raw());
                Some(Self {
                    profile: own.path().to_owned(),
                    variables: vec![
                        ("HOME", home),
                        (
                            "DBUS_SESSION_BUS_ADDRESS",
                            format!("unix:path={runtime}/bus"),
                        ),
                        ("XDG_RUNTIME_DIR", runtime),
                        path,
                        language,
                    ],
                    own: Some(own),
                })
            }
        }
    }

    /// Remove what was made here, once the browser ended.
    fn leave(self) {
        if let Some(own) = self.own {
            own.remove();
        }
    }
}

/// The user's home as the system's list of users says it: this process
/// has no environment.
fn home_folder() -> Option<String> {
    let users = std::fs::read_to_string("/etc/passwd").ok()?;
    home_in(&users, getuid().as_raw())
}

fn home_in(users: &str, user: u32) -> Option<String> {
    users.lines().find_map(|line| {
        let fields: Vec<&str> = line.split(':').collect();
        (fields.get(2)?.parse() == Ok(user))
            .then(|| fields.get(5).map(|home| (*home).to_owned()))
            .flatten()
            .filter(|home| home.starts_with('/'))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_browser_is_given_folders_of_the_page_only() {
        let program = Program {
            path: "/usr/bin/chromium".into(),
            kind: Kind::Plain,
        };
        let given = Path::new("/run/pages/12-0");
        let place = Place::of(&program, given).unwrap();
        assert!(place.profile.starts_with(given));
        for (name, value) in &place.variables {
            let elsewhere = ["PATH", "LANG", "DBUS_SESSION_BUS_ADDRESS"].contains(name);
            assert!(elsewhere || Path::new(value).starts_with(given), "{name}");
        }
        let long = format!("/run/{}", "a".repeat(80));
        let place = Place::of(&program, Path::new(&long)).unwrap();
        assert!(place.variables.iter().all(|(name, _)| *name != "TMPDIR"));
    }

    #[test]
    fn the_home_of_a_user_is_read_from_the_systems_list() {
        let users = "root:x:0:0:root:/root:/bin/bash\n\
                     ana:x:1000:1000:Ana,,,:/home/ana:/bin/bash\nodd:x:7\n";
        assert_eq!(home_in(users, 1000).as_deref(), Some("/home/ana"));
        assert_eq!(home_in(users, 7), None);
        assert_eq!(home_in(users, 5), None);
    }
}

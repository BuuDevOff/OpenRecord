//! The command lines of the installer and of the uninstaller.
//!
//! - What a person or Open Record starts: the switches of the Inno Setup
//!   installer it replaces, since every published version updates itself
//!   with them (`crates/updates`, ADR-0036). A switch that means nothing
//!   here is passed over.
//! - The step this program starts again with administrator rights:
//!   exactly one of two forms, and anything else that looks like it is
//!   refused. The folder to install in, when a person chose one, is one
//!   more word of the first form, encoded and checked ([`crate::place`],
//!   ADR-0469); a path as it is written is never an argument.

use std::ffi::OsString;

use crate::place;

/// The step that installs: then the account's SID, the camera, the
/// desktop shortcut, and the folder when one was chosen.
pub const INSTALL: &str = "--setup-install";
/// The step that uninstalls.
pub const UNINSTALL: &str = "--setup-uninstall";
const STEP_PREFIX: &str = "--setup-";
/// Inno Setup's switch for the folder, which people who script an
/// installation know.
const DIR: &str = "/DIR=";

/// What to do about something a computer may already have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// Leave it on or off as it is.
    Keep,
    /// Have it.
    On,
    /// Do not have it.
    Off,
}

impl Choice {
    /// Its word on the step's command line.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Keep => "keep",
            Self::On => "on",
            Self::Off => "off",
        }
    }

    fn read(word: &str) -> Option<Self> {
        [Self::Keep, Self::On, Self::Off]
            .into_iter()
            .find(|choice| choice.word() == word)
    }
}

impl From<bool> for Choice {
    fn from(on: bool) -> Self {
        if on {
            Self::On
        } else {
            Self::Off
        }
    }
}

/// What the step with administrator rights does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Install for every account of this computer.
    Install {
        /// The account that may use the camera.
        user: String,
        /// The virtual camera.
        camera: Choice,
        /// The desktop shortcut.
        desktop: Choice,
        /// The folder a person chose, checked ([`place::check`]). `None`
        /// installs where the program is, or in Program Files.
        place: Option<String>,
    },
    /// Remove what was installed.
    Uninstall,
}

impl Step {
    /// The arguments that start it.
    #[must_use]
    pub fn arguments(&self) -> Vec<String> {
        match self {
            Self::Install {
                user,
                camera,
                desktop,
                place,
            } => [INSTALL, user, camera.word(), desktop.word()]
                .into_iter()
                .map(str::to_owned)
                .chain(place.as_deref().map(place::encode))
                .collect(),
            Self::Uninstall => vec![UNINSTALL.to_owned()],
        }
    }
}

/// How the program was started by a person or by Open Record.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Start {
    /// Ask nothing.
    pub silent: bool,
    /// Show nothing either.
    pub hidden: bool,
    /// Open Open Record once installed.
    pub relaunch: bool,
    /// The folder asked for with `/DIR=`, as it was written: completed
    /// and checked like one written in the window. Empty when it is not
    /// text.
    pub dir: Option<String>,
}

/// A command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandLine {
    /// A person or Open Record started it.
    Start(Start),
    /// It started itself again.
    Step(Step),
    /// It looks like the step and is not.
    Refused,
}

/// Read the command line, program name excluded.
pub fn parse<I: IntoIterator<Item = OsString>>(arguments: I) -> CommandLine {
    let whole: Vec<OsString> = arguments.into_iter().collect();
    let arguments: Vec<String> = whole
        .iter()
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect();
    let is_step = |argument: &String| {
        argument
            .get(..STEP_PREFIX.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(STEP_PREFIX))
    };
    if arguments.iter().any(is_step) {
        return step(&arguments).map_or(CommandLine::Refused, CommandLine::Step);
    }
    let mut start = Start::default();
    for (argument, whole) in arguments.iter().zip(&whole) {
        match argument.to_ascii_uppercase().as_str() {
            "/SILENT" => start.silent = true,
            "/VERYSILENT" => {
                start.silent = true;
                start.hidden = true;
            }
            "/RELAUNCH=1" => start.relaunch = true,
            switch if switch.starts_with(DIR) => {
                // Never a folder made of what could not be read.
                let dir = whole.to_str().and_then(|text| text.get(DIR.len()..));
                start.dir = Some(dir.unwrap_or_default().to_owned());
            }
            _ => {}
        }
    }
    CommandLine::Start(start)
}

fn step(arguments: &[String]) -> Option<Step> {
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match words.as_slice() {
        [INSTALL, user, camera, desktop, rest @ ..] if is_sid(user) => Some(Step::Install {
            user: (*user).to_owned(),
            camera: Choice::read(camera)?,
            desktop: Choice::read(desktop)?,
            place: match rest {
                [] => None,
                [word] => Some(place::decode(word)?),
                _ => return None,
            },
        }),
        [UNINSTALL] => Some(Step::Uninstall),
        _ => None,
    }
}

/// The form of a SID. The camera's own step reads it strictly
/// (`user_account_sid`) before it uses it.
fn is_sid(text: &str) -> bool {
    text.len() <= 184
        && text
            .strip_prefix("S-1-")
            .is_some_and(|rest| rest.bytes().all(|b| b.is_ascii_digit() || b == b'-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    const USER: &str = "S-1-5-21-1004336348-1177238915-682003330-1001";

    fn read(arguments: &[&str]) -> CommandLine {
        parse(arguments.iter().map(OsString::from))
    }

    #[test]
    fn the_arguments_of_the_published_versions_are_understood() {
        // crates/updates/src/installer.rs, since 0.1.0-alpha.1.
        assert_eq!(
            read(&["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/RELAUNCH=1"]),
            CommandLine::Start(Start {
                silent: true,
                hidden: false,
                relaunch: true,
                dir: None,
            })
        );
        assert_eq!(
            read(&["/verysilent", "/CURRENTUSER", "/LOG=C:\\a b.log", "what"]),
            CommandLine::Start(Start {
                silent: true,
                hidden: true,
                relaunch: false,
                dir: None,
            })
        );
        assert_eq!(read(&[]), CommandLine::Start(Start::default()));
    }

    #[test]
    fn the_step_is_read_back_as_it_was_written() {
        for step in [
            Step::Uninstall,
            Step::Install {
                user: USER.into(),
                camera: Choice::On,
                desktop: Choice::Keep,
                place: None,
            },
            Step::Install {
                user: USER.into(),
                camera: Choice::Keep,
                desktop: Choice::Off,
                place: Some("D:\\Mes jeux\\Open Record".into()),
            },
        ] {
            let arguments = step.arguments();
            // The permission prompt takes no word with a space or a quote.
            assert!(arguments
                .iter()
                .all(|word| !word.is_empty() && !word.contains([' ', '"', '\\'])));
            let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
            assert_eq!(read(&words), CommandLine::Step(step));
        }
    }

    #[test]
    fn the_folder_of_inno_setup_is_read_as_it_was_written() {
        let dir = |arguments: &[&str]| match read(arguments) {
            CommandLine::Start(start) => start.dir,
            other => panic!("{other:?}"),
        };
        assert_eq!(
            dir(&["/SILENT", "/DIR=D:\\My apps"]).as_deref(),
            Some("D:\\My apps")
        );
        assert_eq!(dir(&["/dir=d:\\apps\\"]).as_deref(), Some("d:\\apps\\"));
        assert_eq!(dir(&["/DIR="]).as_deref(), Some(""));
        assert_eq!(dir(&["/DIR=A:\\x", "/DIR=B:\\y"]).as_deref(), Some("B:\\y"));
        assert_eq!(dir(&["/DIRECTORY", "/SILENT"]), None);
        // It never makes a step of what a person starts.
        assert_eq!(
            read(&["/DIR=C:\\Windows", "--setup-uninstall"]),
            CommandLine::Refused
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_folder_that_is_not_text_is_no_folder() {
        use std::os::windows::ffi::OsStringExt;
        let mut units: Vec<u16> = "/DIR=D:\\a".encode_utf16().collect();
        units.push(0xD800);
        let start = parse([OsString::from_wide(&units)]);
        let CommandLine::Start(start) = start else {
            panic!("{start:?}");
        };
        assert_eq!(start.dir.as_deref(), Some(""));
    }

    #[test]
    fn anything_else_that_looks_like_the_step_is_refused() {
        for arguments in [
            &["--setup-install"][..],
            &["--SETUP-UNINSTALL"],
            &["--setup-uninstall", "/SILENT"],
            &["/SILENT", "--setup-uninstall"],
            &["--setup-install", "Everyone", "on", "on"],
            &["--setup-install", USER, "on"],
            &["--setup-install", USER, "on", "yes"],
            &["--setup-install", USER, "on", "on", "C:\\Windows"],
            &["--setup-install", USER, "on", "on", "D:\\Open Record"],
            &[
                "--setup-install",
                USER,
                "on",
                "on",
                "in=433a5c57696e646f7773",
            ],
            &[
                "--setup-install",
                USER,
                "on",
                "on",
                "in=443a5c4f70656e205265636f7264",
                "in=443a5c4f70656e205265636f7264",
            ],
            &["--setup-uninstall", "in=443a5c4f70656e205265636f7264"],
            &["--setup-other"],
        ] {
            assert_eq!(read(arguments), CommandLine::Refused, "{arguments:?}");
        }
    }
}

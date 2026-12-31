//! Open Record among the programs Windows starts with the user's session
//! (`TASK.md` 18.5b, ADR-0391).
//!
//! [`SystemStartup`] implements [`SystemStarts`] over two values of the
//! user's registry: the program's command in the `Run` key, and what Windows
//! writes beside it when the user turns the program off in its Settings or in
//! Task Manager. That second one is only read. The logic is over
//! [`StartupValues`], so the tests write nothing to a real registry.

use std::path::Path;
use std::sync::Arc;

use openrecord_application::ports::system_start::{
    SystemStart, SystemStartError, SystemStarts, BACKGROUND_ARG,
};

#[cfg(windows)]
mod task;
#[cfg(windows)]
mod win32;

type Result<T> = std::result::Result<T, SystemStartError>;

/// The two values.
trait StartupValues: Send + Sync {
    /// The command Windows runs, if any.
    fn command(&self) -> Result<Option<String>>;
    /// Write it, or remove it.
    fn set_command(&self, command: Option<&str>) -> Result<()>;
    /// What Windows notes of the user's own switch, if anything.
    fn approval(&self) -> Result<Option<Vec<u8>>>;
}

/// Starts this program with the user's session.
pub struct SystemStartup {
    values: Box<dyn StartupValues>,
    /// What Windows is to run.
    command: String,
}

impl std::fmt::Debug for SystemStartup {
    // The command holds the user's folder.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SystemStartup").finish_non_exhaustive()
    }
}

impl SystemStartup {
    /// For the program at `program`. `None` where nothing starts it.
    /// Touches nothing.
    #[must_use]
    pub fn of(program: &Path) -> Option<Self> {
        #[cfg(windows)]
        {
            Some(Self::over(Box::new(win32::UserRegistry), program))
        }
        #[cfg(not(windows))]
        {
            let _ = program;
            None
        }
    }

    #[cfg_attr(not(any(windows, test)), allow(dead_code))]
    fn over(values: Box<dyn StartupValues>, program: &Path) -> Self {
        Self {
            values,
            command: format!("\"{}\" {BACKGROUND_ARG}", program.display()),
        }
    }
}

/// How the running copy at `program` starts with the user's session: by the
/// task of its package in the copy of the Microsoft Store (ADR-0472), by the
/// user's registry otherwise. `None` where nothing starts it.
#[must_use]
pub fn of_this_copy(program: &Path) -> Option<Arc<dyn SystemStarts>> {
    #[cfg(windows)]
    if crate::package::is_packaged() {
        return Some(Arc::new(task::PackageTask));
    }
    SystemStartup::of(program).map(|starts| Arc::new(starts) as Arc<dyn SystemStarts>)
}

/// Whether `approval` says the user turned the program off: its first byte
/// is odd then.
fn refused(approval: Option<&[u8]>) -> bool {
    approval
        .and_then(<[u8]>::first)
        .is_some_and(|first| first % 2 == 1)
}

impl SystemStarts for SystemStartup {
    fn state(&self) -> Result<SystemStart> {
        // The command of another copy starts that one, not this one.
        let ours = self
            .values
            .command()?
            .is_some_and(|command| command.eq_ignore_ascii_case(&self.command));
        Ok(if !ours {
            SystemStart::Off
        } else if refused(self.values.approval()?.as_deref()) {
            SystemStart::Refused
        } else {
            SystemStart::On
        })
    }

    fn set(&self, on: bool) -> Result<()> {
        self.values.set_command(on.then_some(&self.command))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    /// A registry in memory.
    #[derive(Default)]
    struct Fake {
        command: Mutex<Option<String>>,
        approval: Mutex<Option<Vec<u8>>>,
        denied: bool,
    }

    impl StartupValues for Arc<Fake> {
        fn command(&self) -> Result<Option<String>> {
            Ok(self.command.lock().unwrap().clone())
        }
        fn set_command(&self, command: Option<&str>) -> Result<()> {
            if self.denied {
                return Err(SystemStartError::Denied);
            }
            *self.command.lock().unwrap() = command.map(str::to_owned);
            Ok(())
        }
        fn approval(&self) -> Result<Option<Vec<u8>>> {
            Ok(self.approval.lock().unwrap().clone())
        }
    }

    fn over(fake: &Arc<Fake>, program: &str) -> SystemStartup {
        SystemStartup::over(Box::new(Arc::clone(fake)), Path::new(program))
    }

    #[test]
    fn it_is_off_until_asked_and_removed_when_no_longer() {
        let fake = Arc::new(Fake::default());
        let start = over(&fake, r"C:\Open Record\openrecord.exe");
        assert_eq!(start.state(), Ok(SystemStart::Off));
        start.set(true).unwrap();
        assert_eq!(start.state(), Ok(SystemStart::On));
        assert_eq!(
            fake.command.lock().unwrap().as_deref(),
            Some(r#""C:\Open Record\openrecord.exe" --background"#)
        );
        // Another copy sees that it is not the one started.
        assert_eq!(
            over(&fake, r"D:\openrecord.exe").state(),
            Ok(SystemStart::Off)
        );
        start.set(false).unwrap();
        assert_eq!(*fake.command.lock().unwrap(), None);
        assert!(!format!("{start:?}").contains("Open Record"));
    }

    #[test]
    fn what_the_user_turned_off_in_windows_stays_off() {
        let fake = Arc::new(Fake::default());
        let start = over(&fake, r"C:\openrecord.exe");
        start.set(true).unwrap();
        for (approval, state) in [
            (vec![2, 0, 0, 0], SystemStart::On),
            (vec![3, 0, 0, 0, 9], SystemStart::Refused),
            (vec![], SystemStart::On),
        ] {
            *fake.approval.lock().unwrap() = Some(approval);
            assert_eq!(start.state(), Ok(state));
        }
    }

    #[test]
    fn a_refusal_of_the_system_is_reported() {
        let fake = Arc::new(Fake {
            denied: true,
            ..Fake::default()
        });
        let start = over(&fake, r"C:\openrecord.exe");
        assert_eq!(start.set(true), Err(SystemStartError::Denied));
        assert_eq!(start.state(), Ok(SystemStart::Off));
    }
}

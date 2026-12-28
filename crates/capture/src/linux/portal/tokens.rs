//! Where the portal's restore tokens are kept.
//!
//! With its token a source chosen once is captured again without asking.
//! A token works once: the portal gives a new one each time. It is worth
//! what the choice is worth, so it is never logged.

use std::collections::BTreeMap;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, Write as _};
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

/// Tokens by the name of the source they are for.
pub type Tokens = BTreeMap<String, String>;

/// Keeps the tokens of the sources chosen through the portal.
pub trait PortalTokens: Send + Sync + fmt::Debug {
    /// Every token kept.
    fn all(&self) -> Tokens;

    /// Keep `token` for the source `name` in place of the one it had, or
    /// none.
    ///
    /// # Errors
    ///
    /// The token could not be written down: the source works, and is asked
    /// for again after a restart.
    fn set(&self, name: &str, token: Option<&str>) -> io::Result<()>;
}

fn change(tokens: &mut Tokens, name: &str, token: Option<&str>) {
    match token {
        Some(token) => tokens.insert(name.to_owned(), token.to_owned()),
        None => tokens.remove(name),
    };
}

/// Tokens forgotten with the process.
#[derive(Default)]
pub struct MemoryTokens(Mutex<Tokens>);

impl fmt::Debug for MemoryTokens {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("MemoryTokens")
    }
}

impl PortalTokens for MemoryTokens {
    fn all(&self) -> Tokens {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn set(&self, name: &str, token: Option<&str>) -> io::Result<()> {
        let mut tokens = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        change(&mut tokens, name, token);
        Ok(())
    }
}

/// Tokens in a file only this user can read, one `name=token` a line.
pub struct FileTokens {
    path: PathBuf,
    /// Held while the file is read and written.
    changing: Mutex<()>,
}

impl fmt::Debug for FileTokens {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("FileTokens")
    }
}

impl FileTokens {
    /// Tokens kept in the file `path`, made when there is one to keep. Its
    /// folder must exist.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            changing: Mutex::new(()),
        }
    }

    fn read(&self) -> Tokens {
        let text = fs::read_to_string(&self.path).unwrap_or_default();
        text.lines()
            .filter_map(|line| line.split_once('='))
            .map(|(name, token)| (name.to_owned(), token.to_owned()))
            .collect()
    }
}

impl PortalTokens for FileTokens {
    fn all(&self) -> Tokens {
        let _changing = self.changing.lock().unwrap_or_else(PoisonError::into_inner);
        self.read()
    }

    fn set(&self, name: &str, token: Option<&str>) -> io::Result<()> {
        if token.is_some_and(|token| token.contains(['\n', '\r'])) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let _changing = self.changing.lock().unwrap_or_else(PoisonError::into_inner);
        let mut tokens = self.read();
        change(&mut tokens, name, token);
        let mut text = String::new();
        for (name, token) in &tokens {
            text.extend([name, "=", token, "\n"]);
        }
        // Written aside, then put in place: never half a file.
        let mut aside = self.path.clone().into_os_string();
        aside.push(".new");
        let _ = fs::remove_file(&aside);
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&aside)?
            .write_all(text.as_bytes())?;
        fs::rename(&aside, &self.path)
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt as _;

    use super::*;

    #[test]
    fn tokens_are_kept_in_a_private_file() {
        let folder = std::env::temp_dir().join(format!("openrecord-tokens-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("tokens");
        let tokens = FileTokens::new(&path);
        assert_eq!(tokens.all(), Tokens::new());
        tokens.set("display:1", Some("first=1")).unwrap();
        tokens.set("window:1", Some("other")).unwrap();
        tokens.set("display:1", Some("second=2")).unwrap();
        let again = FileTokens::new(&path).all();
        assert_eq!(again["display:1"], "second=2");
        assert_eq!(again["window:1"], "other");
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        tokens.set("display:1", None).unwrap();
        assert_eq!(tokens.all().len(), 1);
        assert!(tokens.set("display:1", Some("a\nwindow:1=b")).is_err());
        assert_eq!(tokens.all().len(), 1);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn tokens_are_not_shown() {
        let tokens = MemoryTokens::default();
        tokens.set("display:1", Some("secret")).unwrap();
        assert_eq!(tokens.all()["display:1"], "secret");
        assert!(!format!("{tokens:?}").contains("secret"));
    }
}

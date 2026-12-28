//! Where the sound server listens and the cookie it may ask for.
//!
//! The same places as libpulse, for the local servers a desktop runs:
//! `$PULSE_SERVER`, `$PULSE_RUNTIME_PATH/native`,
//! `$XDG_RUNTIME_DIR/pulse/native`, then `/run/user/<uid>/pulse/native`.
//! Servers reached over a network are left out, and so are the client
//! configuration files.
//!
//! Reference:
//! <https://www.freedesktop.org/wiki/Software/PulseAudio/Documentation/User/ServerStrings/>.

use std::ffi::OsString;
use std::path::PathBuf;

/// Bytes of an authentication cookie. The server refuses any other size.
pub(super) const COOKIE_LEN: usize = 256;

/// The variables that name the server and its cookie.
#[derive(Debug, Default, Clone)]
pub(super) struct Environment {
    pub(super) server: Option<String>,
    pub(super) runtime_path: Option<OsString>,
    pub(super) xdg_runtime_dir: Option<OsString>,
    pub(super) cookie: Option<OsString>,
    pub(super) xdg_config_home: Option<OsString>,
    pub(super) home: Option<OsString>,
    pub(super) uid: u32,
}

impl Environment {
    /// As this process sees them.
    pub(super) fn of_process() -> Self {
        let read = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty());
        Self {
            server: read("PULSE_SERVER").and_then(|value| value.into_string().ok()),
            runtime_path: read("PULSE_RUNTIME_PATH"),
            xdg_runtime_dir: read("XDG_RUNTIME_DIR"),
            cookie: read("PULSE_COOKIE"),
            xdg_config_home: read("XDG_CONFIG_HOME"),
            home: read("HOME"),
            uid: rustix::process::getuid().as_raw(),
        }
    }

    /// The sockets to try, in order. A `PULSE_SERVER` is obeyed alone;
    /// it gives none when it only names servers on a network.
    pub(super) fn sockets(&self) -> Vec<PathBuf> {
        if let Some(server) = &self.server {
            return server.split_whitespace().filter_map(local_socket).collect();
        }
        let mut sockets = Vec::new();
        if let Some(path) = &self.runtime_path {
            sockets.push(PathBuf::from(path).join("native"));
        }
        if let Some(path) = &self.xdg_runtime_dir {
            sockets.push(PathBuf::from(path).join("pulse/native"));
        }
        let usual = PathBuf::from(format!("/run/user/{}/pulse/native", self.uid));
        if !sockets.contains(&usual) {
            sockets.push(usual);
        }
        sockets
    }

    /// The files that may hold the cookie, in order.
    fn cookie_files(&self) -> Vec<PathBuf> {
        let mut files = Vec::new();
        if let Some(cookie) = &self.cookie {
            files.push(PathBuf::from(cookie));
        }
        let home = self.home.as_ref().map(PathBuf::from);
        if let Some(config) = self
            .xdg_config_home
            .as_ref()
            .map(PathBuf::from)
            .or_else(|| home.as_ref().map(|home| home.join(".config")))
        {
            files.push(config.join("pulse/cookie"));
        }
        if let Some(home) = home {
            files.push(home.join(".pulse-cookie"));
        }
        files
    }

    /// The cookie, or zeroes when there is none: a server of the same
    /// user recognises it by its user id and does not look at the cookie.
    pub(super) fn cookie(&self) -> Vec<u8> {
        self.cookie_files()
            .into_iter()
            .filter_map(|path| std::fs::read(path).ok())
            .find(|cookie| cookie.len() == COOKIE_LEN)
            .unwrap_or_else(|| vec![0; COOKIE_LEN])
    }
}

/// The socket of one entry of a server string: `unix:/path` or `/path`,
/// perhaps after the name of a computer in braces.
fn local_socket(entry: &str) -> Option<PathBuf> {
    let entry = match entry.strip_prefix('{') {
        Some(rest) => rest.split_once('}')?.1,
        None => entry,
    };
    let path = entry.strip_prefix("unix:").unwrap_or(entry);
    path.starts_with('/').then(|| PathBuf::from(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_runtime_folders_are_tried_in_order() {
        let mut environment = Environment {
            uid: 1000,
            ..Environment::default()
        };
        assert_eq!(
            environment.sockets(),
            [PathBuf::from("/run/user/1000/pulse/native")]
        );
        environment.xdg_runtime_dir = Some("/run/user/1000".into());
        assert_eq!(environment.sockets().len(), 1, "not tried twice");
        environment.xdg_runtime_dir = Some("/tmp/run".into());
        environment.runtime_path = Some("/tmp/pulse".into());
        assert_eq!(
            environment.sockets(),
            [
                PathBuf::from("/tmp/pulse/native"),
                PathBuf::from("/tmp/run/pulse/native"),
                PathBuf::from("/run/user/1000/pulse/native"),
            ]
        );
    }

    #[test]
    fn a_server_string_is_obeyed_alone_and_networks_are_left_out() {
        let sockets = |server: &str| {
            Environment {
                server: Some(server.into()),
                xdg_runtime_dir: Some("/run/user/1".into()),
                ..Environment::default()
            }
            .sockets()
        };
        assert_eq!(sockets("unix:/a/native"), [PathBuf::from("/a/native")]);
        assert_eq!(
            sockets("tcp:host:4713 {0123}unix:/b /c"),
            [PathBuf::from("/b"), PathBuf::from("/c")]
        );
        let none: [PathBuf; 0] = [];
        assert_eq!(sockets("tcp:host"), none);
        assert_eq!(sockets("host"), none);
    }

    #[test]
    fn without_a_cookie_file_zeroes_are_sent() {
        assert_eq!(Environment::default().cookie(), vec![0; COOKIE_LEN]);
    }
}

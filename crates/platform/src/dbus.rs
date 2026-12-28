//! The D-Bus connections of this crate's Linux adapters (ADR-0397), over
//! zbus: no libdbus is linked. Each adapter has its own connection, so that
//! what a service holds for it ends with it.

use std::time::Duration;

use zbus::connection::Builder;
use zbus::Connection;

/// How long a service has to answer a call; the first one may start it.
const ANSWER: Duration = Duration::from_secs(5);

/// A message bus.
#[derive(Debug, Clone)]
pub(crate) enum Bus {
    /// The user's.
    Session,
    /// The computer's.
    System,
    /// A test's own.
    #[cfg(test)]
    At(String),
}

impl Bus {
    /// A new connection to it.
    pub(crate) async fn connect(&self) -> zbus::Result<Connection> {
        match self {
            Self::Session => Builder::session(),
            Self::System => Builder::system(),
            #[cfg(test)]
            Self::At(address) => Builder::address(address.as_str()),
        }
        .method_timeout(ANSWER)
        .build()
        .await
    }
}

/// Whether `error` says that nobody offers what was called, as opposed to
/// someone who refused it.
pub(crate) fn is_absent(error: &zbus::Error) -> bool {
    use zbus::fdo::Error as Fdo;
    match error {
        zbus::Error::FDO(error) => matches!(
            **error,
            Fdo::ServiceUnknown(_)
                | Fdo::NameHasNoOwner(_)
                | Fdo::UnknownObject(_)
                | Fdo::UnknownInterface(_)
                | Fdo::UnknownMethod(_)
                | Fdo::NoServer(_)
        ),
        _ => false,
    }
}

/// Private buses for the tests, never the desktop's.
#[cfg(test)]
pub(crate) mod test_bus {
    use std::io::{BufRead, BufReader};
    use std::process::{Child, Command, Stdio};
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::Bus;

    /// Everyone of this user may own any name and call anyone; nothing is
    /// started.
    const CONFIG: &str = r#"<!DOCTYPE busconfig PUBLIC
 "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:tmpdir=/tmp</listen>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
"#;

    /// A `dbus-daemon` of the test's own, ended with it.
    pub(crate) struct TestBus {
        daemon: Child,
        address: String,
    }

    impl TestBus {
        pub(crate) fn start() -> Self {
            // Not the session's configuration: it would start the
            // computer's services when they are called.
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let config = std::env::temp_dir().join(format!(
                "openrecord-test-bus-{}-{}.conf",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::write(&config, CONFIG).unwrap();
            let mut daemon = Command::new("dbus-daemon")
                .arg(format!("--config-file={}", config.display()))
                .args(["--nofork", "--print-address=1"])
                .stdout(Stdio::piped())
                .spawn()
                .expect("dbus-daemon is installed");
            let mut address = String::new();
            BufReader::new(daemon.stdout.take().unwrap())
                .read_line(&mut address)
                .unwrap();
            // Read by now.
            let _ = std::fs::remove_file(&config);
            Self {
                daemon,
                address: address.trim().to_owned(),
            }
        }

        pub(crate) fn bus(&self) -> Bus {
            Bus::At(self.address.clone())
        }

        /// A service called `name` on this bus, to be given its objects.
        pub(crate) fn serve(&self, name: &'static str) -> zbus::connection::Builder<'static> {
            zbus::connection::Builder::address(self.address.as_str()).name(name)
        }
    }

    impl Drop for TestBus {
        fn drop(&mut self) {
            let _ = self.daemon.kill();
            let _ = self.daemon.wait();
        }
    }
}

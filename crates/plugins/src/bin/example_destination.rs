//! Example destination plugin, a stub (`TASK.md` 12.5): says it is
//! ready, then waits.
//!
//! A destination receives the encoded stream. Protocol 1 has no message
//! for packets and no destination capability (ADR-0064 lists none): this
//! stub shows the shape of such a plugin only. It notifies "Destination
//! stub ready", records `packets` = `0` in its storage, logs a line, and
//! answers heartbeats until it is stopped.
//! Manifest capabilities: `read-output-state`, `notify`, `storage`.

use std::io;
use std::process::ExitCode;

use openrecord_plugins::protocol::Call;
use openrecord_plugins::sdk::{Event, PluginSession, SdkError};

const PLUGIN_ID: &str = "org.openrecord.example.destination";
const PLUGIN_VERSION: &str = "1.0.0";

fn main() -> ExitCode {
    match run() {
        Ok(()) | Err(SdkError::Shutdown) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

fn run() -> Result<(), SdkError> {
    let mut session = PluginSession::connect(
        io::stdin().lock(),
        io::stdout().lock(),
        PLUGIN_ID,
        PLUGIN_VERSION,
    )?;
    if session.holds("notify") {
        session.request(Call::Notify {
            text: "Destination stub ready".into(),
        })?;
    }
    if session.holds("storage") {
        session.request(Call::Store {
            key: "packets".into(),
            value: "0".into(),
        })?;
    }
    session.log("waiting for packets")?;
    while let Event::Tick(_) = session.next_event()? {}
    Ok(())
}

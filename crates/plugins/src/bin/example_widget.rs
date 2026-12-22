//! Example widget plugin (`TASK.md` 12.5): the data of a small widget
//! that counts the host's heartbeats, about one a second.
//!
//! A widget's drawing belongs to Open Record; the plugin provides its
//! text. Protocol 1 has no widget message yet, so the plugin keeps the
//! text in its storage under `widget.text` ("Ticks: 1", "Ticks: 2", …)
//! for its first three heartbeats, then keeps answering quietly.
//! Manifest capabilities: `storage`.

use std::io;
use std::process::ExitCode;

use openrecord_plugins::protocol::Call;
use openrecord_plugins::sdk::{Event, PluginSession, SdkError};

const PLUGIN_ID: &str = "org.openrecord.example.widget";
const PLUGIN_VERSION: &str = "1.0.0";
const UPDATES: u32 = 3;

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
    let mut ticks = 0_u32;
    while let Event::Tick(_) = session.next_event()? {
        ticks += 1;
        if ticks <= UPDATES && session.holds("storage") {
            session.request(Call::Store {
                key: "widget.text".into(),
                value: format!("Ticks: {ticks}"),
            })?;
        }
    }
    Ok(())
}

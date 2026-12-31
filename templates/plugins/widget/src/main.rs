//! Example widget plugin (`TASK.md` 12.5): counts the host's heartbeats,
//! about one a second, and shows the count.
//!
//! A widget gives its text and Open Record draws it (ADR-0306), so the
//! plugin needs no font. Asked for a picture before its first text, it
//! answers that it has none.
//! Manifest capabilities: `video-source`.

use std::io;
use std::process::ExitCode;

use openrecord_plugin_kit::sdk::{Event, PluginSession, SdkError};

const PLUGIN_ID: &str = "org.openrecord.example.widget";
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
    loop {
        match session.next_event()? {
            Event::Tick(count) => {
                session.show_text(&format!("Ticks: {count}"))?;
            }
            Event::Draw(draw) => session.no_frame(draw)?,
            Event::Shutdown | Event::Closed => return Ok(()),
            _ => {}
        }
    }
}

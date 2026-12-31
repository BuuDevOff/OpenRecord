//! Example audio effect plugin (`TASK.md` 12.5): a gain of -6.02 dB, a
//! factor of one half, on every sample.
//!
//! The user adds it to the effects of a source, a bus or a track in the
//! mixer (ADR-0449). Open Record hands over a block and waits for the same
//! block back, processed (ADR-0306). An effect answers well within the
//! time the block lasts, 10 ms for 480 samples at 48 kHz: a block that
//! comes back later than 20 ms is heard without the effect.
//!
//! One plugin can stand in several places of the mixer. This one remembers
//! nothing between two blocks; one that does, a filter or an echo, keeps
//! it apart by `block.instance` and forgets it at `Event::AudioEnd`.
//! Manifest capabilities: `audio-effect`.

use std::io;
use std::process::ExitCode;

use openrecord_plugin_kit::sdk::{Event, PluginSession, SdkError};

const PLUGIN_ID: &str = "org.openrecord.example.gain";
const PLUGIN_VERSION: &str = "1.0.0";
const GAIN: f32 = 0.5;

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
            Event::Audio(mut block) => {
                for sample in &mut block.samples {
                    *sample *= GAIN;
                }
                session.audio(block)?;
            }
            Event::Shutdown | Event::Closed => return Ok(()),
            _ => {}
        }
    }
}

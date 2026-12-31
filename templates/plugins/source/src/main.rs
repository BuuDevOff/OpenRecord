//! Example source plugin (`TASK.md` 12.5): a test pattern, a white bar
//! that crosses a black 64 x 36 picture at 60 pixels a second.
//!
//! Open Record asks for the picture of a given time and shows what comes
//! back (ADR-0306): the plugin keeps no clock and draws nothing while
//! nobody looks at it.
//! Manifest capabilities: `video-source`, `notify`.

use std::io;
use std::process::ExitCode;

use openrecord_plugin_kit::protocol::Call;
use openrecord_plugin_kit::sdk::{Event, PluginSession, SdkError};

const PLUGIN_ID: &str = "org.openrecord.example.source";
const PLUGIN_VERSION: &str = "1.0.0";
const WIDTH: u32 = 64;
const HEIGHT: u32 = 36;
const PIXELS_PER_SECOND: u64 = 60;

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
            text: "Test pattern ready".into(),
        })?;
    }
    loop {
        match session.next_event()? {
            Event::Draw(draw) => {
                let pixels = picture(draw.time_us);
                session.frame(draw, WIDTH, HEIGHT, &pixels)?;
            }
            Event::Shutdown | Event::Closed => return Ok(()),
            _ => {}
        }
    }
}

/// The picture of `time_us`: black, with a white bar 4 pixels wide.
fn picture(time_us: u64) -> Vec<u8> {
    let left = time_us.saturating_mul(PIXELS_PER_SECOND) / 1_000_000 % u64::from(WIDTH);
    (0..HEIGHT)
        .flat_map(|_| 0..u64::from(WIDTH))
        .flat_map(|column| {
            if (left..left + 4).contains(&column) {
                [255, 255, 255, 255]
            } else {
                [0, 0, 0, 255]
            }
        })
        .collect()
}

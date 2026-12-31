//! Example video filter plugin (`TASK.md` 12.9g): the picture of a source
//! in shades of gray.
//!
//! The user adds it to the filters of a source, in its settings on the
//! Production tab (ADR-0451). Open Record hands over a picture, 1920 x 1080
//! at most, and waits for a picture of the same size. The next one of the
//! same source comes once this one is answered: a filter that takes longer
//! than a frame lasts gives fewer pictures a second, and one that gives
//! none for half a second is left out until it answers.
//!
//! One plugin can filter several sources. This one remembers nothing
//! between two pictures; one that does, a trail or an average, keeps it
//! apart by `picture.instance` and forgets it at `Event::FilterEnd`.
//! Manifest capabilities: `video-filter`.

use std::io;
use std::process::ExitCode;

use openrecord_plugin_kit::sdk::{Event, PluginSession, SdkError};

const PLUGIN_ID: &str = "org.openrecord.example.grayscale";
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
            Event::Filter(mut picture) => {
                for pixel in picture.rgba.as_chunks_mut::<4>().0 {
                    let [red, green, blue, alpha] = *pixel;
                    let gray = gray(red, green, blue);
                    *pixel = [gray, gray, gray, alpha];
                }
                session.filtered(picture)?;
            }
            Event::Shutdown | Event::Closed => return Ok(()),
            _ => {}
        }
    }
}

/// The luma of a colour, with the weights of BT.709 in 256ths.
fn gray(red: u8, green: u8, blue: u8) -> u8 {
    let sum = 54 * u32::from(red) + 183 * u32::from(green) + 19 * u32::from(blue);
    u8::try_from(sum / 256).unwrap_or(u8::MAX)
}

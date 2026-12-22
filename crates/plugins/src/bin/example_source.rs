//! Example source plugin (`TASK.md` 12.5): draws a test pattern, a bar
//! that moves across a 64 x 36 RGBA frame, 30 frames at a time.
//!
//! Protocol 1 has no message for frames: the shared memory rings that
//! will carry them (ADR-0064) are not built. So the plugin draws its
//! frames on its own side and tells the host what it made through its
//! storage: `frames` (how many) and `frame-bytes` (their size together).
//! Manifest capabilities: `video-source`, `notify`, `storage`.

use std::io;
use std::process::ExitCode;

use openrecord_plugins::protocol::Call;
use openrecord_plugins::sdk::{Event, PluginSession, SdkError};

const PLUGIN_ID: &str = "org.openrecord.example.source";
const PLUGIN_VERSION: &str = "1.0.0";
const WIDTH: usize = 64;
const HEIGHT: usize = 36;
const FRAMES: usize = 30;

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
    let bytes: usize = (0..FRAMES).map(|n| frame(n).len()).sum();
    if session.holds("storage") {
        session.request(store("frames", FRAMES))?;
        session.request(store("frame-bytes", bytes))?;
    }
    if session.holds("notify") {
        session.request(Call::Notify {
            text: "Test pattern ready".into(),
        })?;
    }
    while let Event::Tick(_) = session.next_event()? {}
    Ok(())
}

/// Frame `n`: black, with a white bar 4 pixels wide at column `2 n`.
fn frame(n: usize) -> Vec<u8> {
    let mut pixels = vec![0_u8; WIDTH * HEIGHT * 4];
    let left = (2 * n) % WIDTH;
    for row in 0..HEIGHT {
        for column in left..(left + 4).min(WIDTH) {
            let at = (row * WIDTH + column) * 4;
            pixels[at..at + 4].copy_from_slice(&[255; 4]);
        }
    }
    pixels
}

fn store(key: &str, value: usize) -> Call {
    Call::Store {
        key: key.into(),
        value: value.to_string(),
    }
}

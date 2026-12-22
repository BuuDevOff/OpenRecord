//! Example audio effect plugin (`TASK.md` 12.5): a gain of -6.02 dB (a
//! factor of one half) applied to a block of 480 samples of a 1 kHz sine
//! at 48 kHz.
//!
//! Protocol 1 has no message for samples: the shared memory rings that
//! will carry them (ADR-0064) are not built. So the plugin processes a
//! block it makes itself and reports the peaks before and after through
//! its storage: `peak-in` and `peak-out`, with three decimals.
//! Manifest capabilities: `audio-effect`, `storage`.

use std::f32::consts::TAU;
use std::io;
use std::process::ExitCode;

use openrecord_plugins::protocol::Call;
use openrecord_plugins::sdk::{Event, PluginSession, SdkError};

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
    // One period of 1 kHz is 48 samples: 480 samples hold ten, and
    // sample 12 of each is the crest.
    let mut block: Vec<f32> = (0..480_u16)
        .map(|n| (TAU * 1_000.0 * f32::from(n) / 48_000.0).sin())
        .collect();
    let peak_in = peak(&block);
    process(&mut block, GAIN);
    let peak_out = peak(&block);
    if session.holds("storage") {
        session.request(store("peak-in", peak_in))?;
        session.request(store("peak-out", peak_out))?;
    }
    while let Event::Tick(_) = session.next_event()? {}
    Ok(())
}

/// The effect: every sample times `gain`.
fn process(block: &mut [f32], gain: f32) {
    for sample in block {
        *sample *= gain;
    }
}

fn peak(block: &[f32]) -> f32 {
    block
        .iter()
        .fold(0.0_f32, |peak, sample| peak.max(sample.abs()))
}

fn store(key: &str, value: f32) -> Call {
    Call::Store {
        key: key.into(),
        value: format!("{value:.3}"),
    }
}

//! A plugin process that listens to a sound of the mixer, for the tests of
//! the host (ADR-0459). It is given the sound, then what it does: `tell`
//! stores what it heard, `deaf` never reads again.

use std::io;
use std::process::ExitCode;
use std::time::Duration;

use openrecord_plugins::protocol::{Call, Outcome};
use openrecord_plugins::sdk::{Event, PluginSession, SdkError, Spectrum};

const PLUGIN_ID: &str = "org.openrecord.example.listener";
const BANDS: u16 = 32;

fn main() -> ExitCode {
    match run() {
        Ok(()) | Err(SdkError::Closed) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

fn run() -> Result<(), SdkError> {
    let mut args = std::env::args().skip(1);
    let sound = args.next().unwrap_or_default();
    let mode = args.next().unwrap_or_default();
    let (input, output) = (io::stdin().lock(), io::stdout().lock());
    let mut session = PluginSession::connect(input, output, PLUGIN_ID, "1.0.0")?;
    let answer = session.listen(5, &sound, (BANDS, 8), 60)?;
    if answer != Outcome::Done {
        session.log(&format!("{answer:?}"))?;
    }
    if mode == "deaf" {
        std::thread::sleep(Duration::from_secs(600));
    }
    let mut said = String::new();
    loop {
        match session.next_event()? {
            Event::Spectrum(spectrum) => {
                let heard = say(&spectrum);
                if heard != said {
                    session.request(Call::Store {
                        key: "heard".into(),
                        value: heard.clone(),
                    })?;
                    said = heard;
                }
            }
            Event::Shutdown | Event::Closed => return Ok(()),
            _ => {}
        }
    }
}

/// `5: bands 14 and 14, 8 points`, or `5: silence`.
fn say(spectrum: &Spectrum) -> String {
    let number = spectrum.listener;
    if spectrum.peak.iter().all(|&peak| peak == 0) {
        return format!("{number}: silence");
    }
    let (left, right) = spectrum.bands.split_at(usize::from(BANDS));
    let loudest = |bands: &[u16]| (0..bands.len()).max_by_key(|&at| bands[at]).unwrap_or(0);
    let (left, right) = (loudest(left), loudest(right));
    let points = spectrum.wave.len();
    format!("{number}: bands {left} and {right}, {points} points")
}

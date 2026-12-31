//! Example destination plugin (`TASK.md` 12.5): receives the encoded
//! stream and writes its video to `stream.bin` in the plugin's own data
//! folder, where a real destination would send it over the network.
//!
//! The packets come as the encoder made them, in the layout
//! `StreamVideo::framing` names (ADR-0306). Once the stream ends, the
//! plugin stores how many packets of each kind it received, under
//! `video-packets` and `audio-packets`.
//! Manifest capabilities: `stream-output`, `storage`.

use std::fs::File;
use std::io::{self, Write};
use std::process::ExitCode;

use openrecord_plugin_kit::protocol::Call;
use openrecord_plugin_kit::sdk::{Event, PluginSession, SdkError};

const PLUGIN_ID: &str = "org.openrecord.example.destination";
const PLUGIN_VERSION: &str = "1.0.0";
const FILE: &str = "stream.bin";

fn main() -> ExitCode {
    match run() {
        Ok(()) | Err(SdkError::Shutdown) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

/// What a running stream wrote so far.
struct Received {
    file: File,
    video: u64,
    audio: u64,
}

fn run() -> Result<(), SdkError> {
    let mut session = PluginSession::connect(
        io::stdin().lock(),
        io::stdout().lock(),
        PLUGIN_ID,
        PLUGIN_VERSION,
    )?;
    let mut stream: Option<Received> = None;
    loop {
        match session.next_event()? {
            // The working folder is the plugin's data folder.
            Event::StreamStart { .. } => {
                stream = File::create(FILE).ok().map(|file| Received {
                    file,
                    video: 0,
                    audio: 0,
                });
            }
            Event::Packet(packet) => {
                if let Some(received) = &mut stream {
                    if packet.audio_track.is_some() {
                        received.audio += 1;
                    } else if received.file.write_all(&packet.data).is_ok() {
                        received.video += 1;
                    }
                }
            }
            Event::StreamEnd => {
                if let Some(Received { video, audio, .. }) = stream.take() {
                    for (key, count) in [("video-packets", video), ("audio-packets", audio)] {
                        session.request(Call::Store {
                            key: key.into(),
                            value: count.to_string(),
                        })?;
                    }
                }
            }
            Event::Shutdown | Event::Closed => return Ok(()),
            _ => {}
        }
    }
}

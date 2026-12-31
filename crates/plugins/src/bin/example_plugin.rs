//! A tiny plugin process speaking protocol 1 on its standard input and
//! output (ADR-0215). The host's tests start it; it is not shipped.
//!
//! Its first argument picks a behaviour: `steady` is a plugin that works;
//! every other mode breaks one rule, so the tests can watch the host
//! contain it. Started without an argument, as an installed package's
//! entry is, it reads the mode from the file [`MODE_FILE`] in its working
//! folder (its data folder), and is `steady` without one.
//!
//! | Mode | What it does after the hello |
//! |---|---|
//! | `steady` | welcomes, asks to notify and to store 5 bytes, logs a line, answers every heartbeat, picture and block of sound asked for, hands back each picture to filter as it was, says goodbye on shutdown |
//! | `crash` | welcomes, then exits with status 3 |
//! | `hang` | welcomes, then reads and never answers |
//! | `silent` | never welcomes |
//! | `garbage` | welcomes, then writes a frame that is not JSON |
//! | `wrong-protocol` | welcomes with protocol 2 |
//! | `wrong-id` | welcomes with another identifier |
//! | `flood` | welcomes, then sends 1,000 log lines at once |
//! | `unasked` | welcomes, then sends a picture nobody asked for |
//! | `wrong-size` | as `steady`, but answers a picture asked for with fewer bytes than its size needs |
//! | `large` | as `steady`, with pictures of 1920 x 1080 pixels |
//! | `told` | as `steady`, offers the action `start`, and stores what it is told: `playing`, `scenes` and `action` |
//! | `inputs` | asks for the keys and shows, as a text, whether it was told it is paused and how many keys are held: never which |
//! | `undrawn` | as `steady`, but never answers a picture asked for, nor one to filter |

use std::io::{self, Read, Write};
use std::process::ExitCode;

use openrecord_plugins::manifest::{decode, MANIFEST_FILE_NAME};
use openrecord_plugins::protocol::media::{read_payload, samples_to_bytes};
use openrecord_plugins::protocol::{
    read_frame, write_frame, write_frame_with, Call, HostMessage, Input, OfferedAction,
    PluginMessage,
    PROTOCOL_VERSION,
};

/// The identifier in the example's manifest.
const PLUGIN_ID: &str = "org.openrecord.example";

/// The version in the example's manifest, when it is not started from an
/// installed package.
const PLUGIN_VERSION: &str = "1.0.0";

/// The file in the working folder that names the mode when no argument
/// does.
const MODE_FILE: &str = "example-mode";

/// The version of the package this program was installed from, read in
/// the manifest beside its `bin` folder, so one program serves the tests
/// that update it.
fn version() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|program| {
            let manifest = program.parent()?.parent()?.join(MANIFEST_FILE_NAME);
            let file = decode(&std::fs::read(manifest).ok()?).ok()?;
            Some(file.manifest().version.to_string())
        })
        .unwrap_or_else(|| PLUGIN_VERSION.to_owned())
}

fn main() -> ExitCode {
    let mode = std::env::args()
        .nth(1)
        .or_else(|| {
            std::fs::read_to_string(MODE_FILE)
                .ok()
                .map(|mode| mode.trim().to_owned())
        })
        .unwrap_or_default();
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    match read_frame::<_, HostMessage>(&mut input) {
        Ok(Some(HostMessage::Hello { protocol, .. })) if protocol == PROTOCOL_VERSION => {}
        _ => return ExitCode::from(2),
    }
    if mode == "silent" {
        return drain(&mut input);
    }
    let (protocol, plugin_id) = match mode.as_str() {
        "wrong-protocol" => (PROTOCOL_VERSION + 1, PLUGIN_ID),
        "wrong-id" => (PROTOCOL_VERSION, "org.openrecord.other"),
        _ => (PROTOCOL_VERSION, PLUGIN_ID),
    };
    let welcome = PluginMessage::Welcome {
        protocol,
        plugin_id: plugin_id.to_owned(),
        plugin_version: version(),
    };
    if write_frame(&mut output, &welcome).is_err() {
        return ExitCode::FAILURE;
    }
    match mode.as_str() {
        "crash" => ExitCode::from(3),
        "fail" => {
            let reason = "main.js:12: no luck".to_owned();
            let _ = write_frame(&mut output, &PluginMessage::Failed { reason });
            drain(&mut input)
        }
        "hang" => drain(&mut input),
        "garbage" => {
            let body = b"not json";
            let mut frame = u32::try_from(body.len())
                .unwrap_or(0)
                .to_le_bytes()
                .to_vec();
            frame.extend_from_slice(body);
            let _ = output.write_all(&frame).and_then(|()| output.flush());
            drain(&mut input)
        }
        "flood" => {
            for line in 0..1_000 {
                let log = PluginMessage::Log {
                    text: format!("line {line}"),
                };
                if write_frame(&mut output, &log).is_err() {
                    break;
                }
            }
            drain(&mut input)
        }
        "unasked" => {
            let _ = write_frame_with(&mut output, &picture(1, 2), &[255; 16]);
            drain(&mut input)
        }
        "inputs" => inputs(&mut input, &mut output),
        mode => steady(mode, &mut input, &mut output),
    }
}

/// The answer to a picture asked for as `seq`: 2 x 2 pixels, said to be
/// `width` wide.
fn picture(seq: u64, width: u32) -> PluginMessage {
    PluginMessage::VideoFrame {
        seq,
        width,
        height: 2,
        bytes: 16,
    }
}

/// Answer `seq` with `ms` milliseconds of sound: one channel at 8 kHz,
/// every sample at half of full scale.
fn sound(output: &mut impl Write, seq: u64, ms: u32) -> bool {
    let payload = samples_to_bytes(&vec![0.5; ms as usize * 8]);
    let block = PluginMessage::SoundBlock {
        seq,
        sample_rate: 8_000,
        channels: 1,
        bytes: ms * 8 * 4,
    };
    write_frame_with(output, &block, &payload).is_ok()
}

/// Ask for two calls, log a line, then answer the host until shutdown.
fn steady(mode: &str, input: &mut impl Read, output: &mut impl Write) -> ExitCode {
    let requests = [
        PluginMessage::Request {
            id: 1,
            call: Call::Notify {
                text: "Example plugin started".to_owned(),
            },
        },
        PluginMessage::Request {
            id: 2,
            call: Call::Store {
                key: "greeting".to_owned(),
                value: "hello".to_owned(),
            },
        },
        PluginMessage::Log {
            text: "started".to_owned(),
        },
    ];
    for message in &requests {
        if write_frame(output, message).is_err() {
            return ExitCode::FAILURE;
        }
    }
    if mode == "told" && write_frame(output, &offer()).is_err() {
        return ExitCode::FAILURE;
    }
    loop {
        let answer = match read_frame::<_, HostMessage>(input) {
            Ok(Some(HostMessage::Ping { seq })) => PluginMessage::Pong { seq },
            Ok(Some(HostMessage::Reply { .. } | HostMessage::EndFilter { .. })) => continue,
            Ok(Some(HostMessage::DrawFrame { seq, .. })) => {
                let drawn = match mode {
                    "undrawn" => continue,
                    "wrong-size" => write_frame_with(output, &picture(seq, 3), &[255; 16]),
                    "large" => {
                        let large = PluginMessage::VideoFrame {
                            seq,
                            width: 1920,
                            height: 1080,
                            bytes: 1920 * 1080 * 4,
                        };
                        write_frame_with(output, &large, &vec![255; 1920 * 1080 * 4])
                    }
                    _ => write_frame_with(output, &picture(seq, 2), &[255; 16]),
                };
                if drawn.is_err() {
                    return ExitCode::FAILURE;
                }
                continue;
            }
            Ok(Some(HostMessage::FilterFrame { seq, bytes, .. })) => {
                let Ok(rgba) = read_payload(input, bytes) else {
                    return ExitCode::FAILURE;
                };
                let same = PluginMessage::FilteredFrame { seq, bytes };
                if mode != "undrawn" && write_frame_with(output, &same, &rgba).is_err() {
                    return ExitCode::FAILURE;
                }
                continue;
            }
            Ok(Some(HostMessage::MakeSound { seq, ms })) => {
                if sound(output, seq, ms) {
                    continue;
                }
                return ExitCode::FAILURE;
            }
            Ok(Some(HostMessage::Shutdown {})) => {
                let _ = write_frame(output, &PluginMessage::Goodbye {});
                return ExitCode::SUCCESS;
            }
            Ok(None) => return ExitCode::SUCCESS,
            Ok(Some(told)) if mode == "told" => {
                if keep(input, output, &told) {
                    continue;
                }
                return ExitCode::FAILURE;
            }
            Ok(Some(_)) | Err(_) => return ExitCode::FAILURE,
        };
        if write_frame(output, &answer).is_err() {
            return ExitCode::FAILURE;
        }
    }
}

/// The action `start`, offered.
fn offer() -> PluginMessage {
    let label = [("en", "Start"), ("fr", "Lancer")];
    let label = label.map(|(language, text)| (language.to_owned(), text.to_owned()));
    PluginMessage::Request {
        id: 3,
        call: Call::OfferActions {
            actions: vec![OfferedAction {
                id: "start".to_owned(),
                label: label.into(),
            }],
        },
    }
}

/// Store what was `told`, in few words.
fn keep(input: &mut impl Read, output: &mut impl Write, told: &HostMessage) -> bool {
    let (key, value) = match told {
        HostMessage::NowPlaying { playing, art_bytes } => {
            let Ok(art) = read_payload(input, *art_bytes) else {
                return false;
            };
            let title = playing.as_ref().map(|playing| playing.title.as_str());
            let title = title.unwrap_or("nothing");
            ("playing", format!("{title} {}", art.len()))
        }
        HostMessage::Scenes { active, names } => {
            let active = active.as_deref().unwrap_or("none");
            ("scenes", format!("{active} of {}", names.join(", ")))
        }
        HostMessage::Action { action } => ("action", action.clone()),
        _ => return false,
    };
    let call = Call::Store {
        key: key.to_owned(),
        value,
    };
    write_frame(output, &PluginMessage::Request { id: 4, call }).is_ok()
}

/// Show how many keys are held, as the host tells them.
fn inputs(input: &mut impl Read, output: &mut impl Write) -> ExitCode {
    let ask = |output: &mut _, id, call| {
        write_frame(output, &PluginMessage::Request { id, call }).is_ok()
    };
    let watch = Call::WatchInputs {
        keyboard: true,
        mouse: false,
        gamepads: false,
    };
    if !ask(output, 1, watch) {
        return ExitCode::FAILURE;
    }
    let (mut held, mut paused, mut id) = (0_usize, false, 1);
    loop {
        match read_frame::<_, HostMessage>(input) {
            Ok(Some(HostMessage::Ping { seq })) => {
                if write_frame(output, &PluginMessage::Pong { seq }).is_err() {
                    return ExitCode::FAILURE;
                }
                continue;
            }
            Ok(Some(HostMessage::DrawFrame { seq, .. })) => {
                if write_frame(output, &PluginMessage::NoFrame { seq }).is_err() {
                    return ExitCode::FAILURE;
                }
                continue;
            }
            Ok(Some(HostMessage::Inputs { events, .. })) => {
                for event in events {
                    match event {
                        Input::Key { down: true, .. } => held += 1,
                        Input::Key { down: false, .. } => held = held.saturating_sub(1),
                        _ => return ExitCode::FAILURE,
                    }
                }
            }
            Ok(Some(HostMessage::InputsPaused { paused: now })) => (held, paused) = (0, now),
            Ok(Some(HostMessage::Reply { .. })) => continue,
            Ok(Some(HostMessage::Shutdown {})) => {
                let _ = write_frame(output, &PluginMessage::Goodbye {});
                return ExitCode::SUCCESS;
            }
            Ok(None) => return ExitCode::SUCCESS,
            Ok(Some(_)) | Err(_) => return ExitCode::FAILURE,
        }
        id += 1;
        let text = if paused {
            "paused".to_owned()
        } else {
            format!("{held} held")
        };
        if !ask(output, id, Call::ShowText { text }) {
            return ExitCode::FAILURE;
        }
    }
}

/// Read and ignore everything until the host closes the pipe.
fn drain(input: &mut impl Read) -> ExitCode {
    let _ = io::copy(input, &mut io::sink());
    ExitCode::SUCCESS
}

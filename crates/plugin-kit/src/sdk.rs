//! The plugin side of protocol 1, for plugins written in Rust (ADR-0215,
//! ADR-0233). A plugin in another language does the same with the frames
//! of `docs/guide/plugin-sdk.md`.
//!
//! ```no_run
//! use openrecord_plugin_kit::protocol::Call;
//! use openrecord_plugin_kit::sdk::{Event, PluginSession};
//!
//! let stdin = std::io::stdin().lock();
//! let stdout = std::io::stdout().lock();
//! let mut session = PluginSession::connect(stdin, stdout, "org.example.hello", "1.0.0")?;
//! if session.holds("notify") {
//!     session.request(Call::Notify { text: "Hello".into() })?;
//! }
//! while let Event::Tick(_) = session.next_event()? {}
//! # Ok::<(), openrecord_plugin_kit::sdk::SdkError>(())
//! ```
//!
//! [`PluginSession::connect`] waits for the host's `hello` and answers
//! `welcome`. [`PluginSession::request`] sends a request and waits for
//! its reply, answering heartbeats meanwhile. [`PluginSession::next_event`]
//! answers the next heartbeat and returns [`Event::Tick`], or says goodbye
//! when the host asks the plugin to stop and returns [`Event::Shutdown`].
//! Standard output belongs to the protocol: a plugin never prints there.
//!
//! Since host API 0.1.1 a plugin also takes part in the media Open Record
//! handles (ADR-0306), one event at a time and always asked first:
//!
//! - [`Event::Draw`] asks for a picture, answered with
//!   [`PluginSession::frame`], or [`PluginSession::no_frame`] when it did
//!   not change;
//! - [`Event::Audio`] hands over a block of sound, answered with
//!   [`PluginSession::audio`], within the few milliseconds a block lasts;
//! - [`Event::Filter`] hands over a picture of a source, answered with
//!   [`PluginSession::filtered`] once its pixels are changed (ADR-0451);
//! - [`Event::MakeSound`] asks an audio source for its next milliseconds
//!   of sound, answered with [`PluginSession::sound`] (ADR-0342);
//! - [`Event::StreamStart`], [`Event::Packet`] and [`Event::StreamEnd`]
//!   hand over the encoded stream, and are not answered.

use std::collections::{BTreeMap, VecDeque};
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::Path;

use thiserror::Error;

use crate::protocol::media::{
    picture_bytes, read_payload, samples_from_bytes, samples_to_bytes, sound_bytes, StreamAudio,
    StreamVideo,
};
use crate::protocol::settings::{Audience, Setting};
use crate::protocol::{
    is_key, read_frame, write_frame, write_frame_with, Call, HostMessage, Input, OfferedAction,
    Outcome, Playing, PluginMessage, ProtocolError, Refusal, MAX_FRAME_BYTES, PROTOCOL_VERSION,
};

/// The folder of a plugin's data folder that holds what it stored, a file
/// for each key.
pub const STORE_FOLDER: &str = "store";

/// What ended or broke a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum SdkError {
    /// A frame could not be read or written.
    #[error(transparent)]
    Protocol(#[from] ProtocolError),
    /// The host closed the pipe.
    #[error("the host closed the connection")]
    Closed,
    /// The host speaks another protocol version.
    #[error("the host speaks another protocol version")]
    WrongProtocol,
    /// The host sent a message out of turn.
    #[error("the host sent a message out of turn")]
    Unexpected,
    /// The host asked the plugin to stop while it waited for a reply;
    /// goodbye was said.
    #[error("the host asked the plugin to stop")]
    Shutdown,
    /// The picture's pixels do not fit its size, or the block answered is
    /// not of the size asked: nothing was sent.
    #[error("the picture or the block has the wrong size")]
    WrongSize,
}

/// A picture asked for, to answer with [`PluginSession::frame`] or
/// [`PluginSession::no_frame`].
#[derive(Debug, PartialEq, Eq)]
#[must_use = "the host waits for an answer, and stops a plugin that gives none"]
pub struct Draw {
    seq: u64,
    /// Which picture it is: draw it with the settings
    /// [`Event::PictureSettings`] gave for it. 0 is the one of a source
    /// where nothing was set.
    pub picture: u32,
    /// The time the picture is for, in microseconds.
    pub time_us: u64,
}

/// A block of sound to process in place and answer with
/// [`PluginSession::audio`].
#[derive(Debug, PartialEq)]
#[must_use = "the host waits for an answer, and stops a plugin that gives none"]
pub struct Block {
    seq: u64,
    length: usize,
    /// Which place of the mixer it is for: keep what the effect remembers
    /// of each apart, until [`Event::AudioEnd`]. 0 for a plugin built for a
    /// host API before 0.1.3.
    pub instance: u32,
    /// Samples per second.
    pub sample_rate: u32,
    /// Channels, interleaved in `samples`.
    pub channels: u8,
    /// The samples, from -1.0 to 1.0 at full scale.
    pub samples: Vec<f32>,
}

/// A picture of a source to filter in place and answer with
/// [`PluginSession::filtered`].
#[derive(Debug, PartialEq, Eq)]
#[must_use = "the host waits for an answer, and stops a plugin that gives none"]
pub struct Picture {
    seq: u64,
    length: usize,
    /// Which source it is a picture of: keep what the filter remembers of
    /// each apart, until [`Event::FilterEnd`].
    pub instance: u32,
    /// When it was handed over, in microseconds: a filter that moves
    /// counts with it.
    pub time_us: u64,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// The pixels, 4 bytes each: red, green, blue and straight alpha, row
    /// after row from the top.
    pub rgba: Vec<u8>,
}

/// Sound asked for, to answer with [`PluginSession::sound`].
#[derive(Debug, PartialEq, Eq)]
#[must_use = "the host waits for an answer, and stops a plugin that gives none"]
pub struct SoundWanted {
    seq: u64,
    /// How much, in milliseconds.
    pub ms: u32,
}

/// One encoded packet of the stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Packet {
    /// The audio track it belongs to, `None` for the video.
    pub audio_track: Option<u8>,
    /// When it is shown or heard, in microseconds of the stream.
    pub pts_us: i64,
    /// When it is decoded, in microseconds of the stream.
    pub dts_us: i64,
    /// Whether decoding can start here.
    pub keyframe: bool,
    /// The encoded bytes.
    pub data: Vec<u8>,
}

/// What the host did next. A later version may bring others: a plugin
/// leaves aside those it does not know.
#[derive(Debug, PartialEq)]
#[non_exhaustive]
pub enum Event {
    /// A heartbeat, already answered; `seq` grows by one each time, about
    /// once a second.
    Tick(u64),
    /// The host asked the plugin to stop and goodbye was said: exit now.
    Shutdown,
    /// The host closed the pipe: exit now.
    Closed,
    /// The host asks for a picture. Needs `video-source`.
    Draw(Draw),
    /// What the user set for a picture, before it is first asked for.
    PictureSettings {
        /// The picture, as [`Draw::picture`] names it.
        picture: u32,
        /// The value of each setting, by key.
        settings: BTreeMap<String, String>,
    },
    /// No source shows this picture any more.
    PictureEnd(u32),
    /// How many people watch the user's streams. Needs `read-viewers`.
    Viewers(Vec<Audience>),
    /// The host hands over a block of sound. Needs `audio-effect`.
    Audio(Block),
    /// The place of the mixer this numbers is gone: what the effect
    /// remembers of it can go too.
    AudioEnd(u32),
    /// The host hands over a picture of a source. Needs `video-filter`.
    Filter(Picture),
    /// The source this numbers is not filtered any more: what the filter
    /// remembers of it can go too.
    FilterEnd(u32),
    /// The host asks for the plugin's own sound. Needs `audio-source`.
    MakeSound(SoundWanted),
    /// A stream starts. Needs `stream-output`.
    StreamStart {
        /// The video track.
        video: StreamVideo,
        /// The audio tracks.
        audio: Vec<StreamAudio>,
    },
    /// A packet of the stream.
    Packet(Packet),
    /// The stream ended.
    StreamEnd,
    /// The sound the plugin listens to: [`PluginSession::listen`]. Needs
    /// `audio-analysis`.
    Spectrum(Spectrum),
    /// What the computer plays changed. Needs `media-session`.
    NowPlaying {
        /// Nothing when nothing plays.
        playing: Option<Playing>,
        /// The picture of the album, PNG or JPEG; empty without one, or
        /// when it is the one given last.
        art: Vec<u8>,
    },
    /// What the user did with the keyboard, the mouse and the gamepads.
    /// Needs `input-events`.
    Inputs {
        /// When, on the clock of [`Draw::time_us`].
        time_us: u64,
        /// In order.
        events: Vec<Input>,
    },
    /// Nothing is told until it comes again with `false`: let go of every
    /// key shown.
    InputsPaused(bool),
    /// The user asked for this action, by its `id`. Needs `hotkeys`.
    Action(String),
    /// The scene on air, first and when it changes. Needs `read-scenes`.
    Scenes {
        /// The one on air.
        active: Option<String>,
        /// All of them.
        names: Vec<String>,
    },
}

/// What was heard of a sound: `HostMessage::Spectrum` says how each number
/// is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spectrum {
    /// The number given to [`PluginSession::listen`].
    pub listener: u32,
    /// When, on the clock of [`Draw::time_us`].
    pub time_us: u64,
    /// The highest sample, left and right.
    pub peak: Vec<u16>,
    /// The level, left and right.
    pub rms: Vec<u16>,
    /// The bands, low to high, left then right.
    pub bands: Vec<u16>,
    /// The points of the wave.
    pub wave: Vec<u16>,
}

/// A plugin's side of a connection to the host.
#[derive(Debug)]
pub struct PluginSession<R, W> {
    input: R,
    output: W,
    host_api: String,
    granted: Vec<String>,
    next_id: u64,
    /// Media that came while a request waited for its reply.
    waiting: VecDeque<Event>,
    /// The plugin says goodbye itself.
    own_goodbye: bool,
}

impl<R: Read, W: Write> PluginSession<R, W> {
    /// Wait for the host's `hello` on `input` and answer `welcome` on
    /// `output` with the manifest's identifier and version.
    pub fn connect(
        mut input: R,
        mut output: W,
        plugin_id: &str,
        plugin_version: &str,
    ) -> Result<Self, SdkError> {
        let (host_api, granted) = match read_frame::<_, HostMessage>(&mut input)? {
            Some(HostMessage::Hello {
                protocol,
                host_api,
                granted,
                ..
            }) if protocol == PROTOCOL_VERSION => (host_api, granted),
            Some(HostMessage::Hello { .. }) => return Err(SdkError::WrongProtocol),
            Some(_) => return Err(SdkError::Unexpected),
            None => return Err(SdkError::Closed),
        };
        write_frame(
            &mut output,
            &PluginMessage::Welcome {
                protocol: PROTOCOL_VERSION,
                plugin_id: plugin_id.to_owned(),
                plugin_version: plugin_version.to_owned(),
            },
        )?;
        Ok(Self {
            input,
            output,
            host_api,
            granted,
            next_id: 1,
            waiting: VecDeque::new(),
            own_goodbye: false,
        })
    }

    /// From now on [`Event::Shutdown`] and [`SdkError::Shutdown`] come
    /// before goodbye is said, for a plugin that has something to finish:
    /// it says it with [`Self::goodbye`], within half a second. What it
    /// asks for meanwhile is not answered any more.
    pub fn say_goodbye_myself(&mut self) {
        self.own_goodbye = true;
    }

    /// Say goodbye: the last message of a plugin that was asked to stop.
    pub fn goodbye(&mut self) -> Result<(), SdkError> {
        write_frame(&mut self.output, &PluginMessage::Goodbye {})?;
        Ok(())
    }

    /// Tell the host why the plugin cannot go on, then exit: the user reads
    /// it. At most 256 characters, on one line.
    pub fn fail(&mut self, reason: &str) -> Result<(), SdkError> {
        let reason = reason.to_owned();
        write_frame(&mut self.output, &PluginMessage::Failed { reason })?;
        Ok(())
    }

    /// The host API of this Open Record as it says it, `MAJOR.MINOR.PATCH`:
    /// `0.1.3`. [`Self::host_api_is_at_least`] compares it.
    #[must_use]
    pub fn host_api(&self) -> &str {
        &self.host_api
    }

    /// Whether the host API is `major.minor.patch` or later, for a plugin
    /// that does more with a later Open Record. `false` when the host says
    /// something else than three numbers.
    #[must_use]
    pub fn host_api_is_at_least(&self, major: u32, minor: u32, patch: u32) -> bool {
        let numbers: Option<Vec<u32>> = self.host_api.split('.').map(|n| n.parse().ok()).collect();
        numbers
            .is_some_and(|numbers| numbers.len() == 3 && numbers[..] >= [major, minor, patch][..])
    }

    /// The capabilities the host granted, by their manifest names
    /// (`storage` for storage).
    #[must_use]
    pub fn granted(&self) -> &[String] {
        &self.granted
    }

    /// Whether the host granted the capability named `name`.
    #[must_use]
    pub fn holds(&self, name: &str) -> bool {
        self.granted.iter().any(|held| held == name)
    }

    /// Ask the host to do `call` and wait for its answer, answering
    /// heartbeats meanwhile. A refusal is an answer, not an error.
    pub fn request(&mut self, call: Call) -> Result<Outcome, SdkError> {
        let id = self.next_id;
        self.next_id += 1;
        write_frame(&mut self.output, &PluginMessage::Request { id, call })?;
        loop {
            match self.read()? {
                HostMessage::Reply {
                    id: answered,
                    outcome,
                } if answered == id => return Ok(outcome),
                HostMessage::Ping { seq } => self.pong(seq)?,
                HostMessage::Shutdown {} => {
                    self.asked_to_stop()?;
                    return Err(SdkError::Shutdown);
                }
                HostMessage::Reply { .. } | HostMessage::Hello { .. } => {
                    return Err(SdkError::Unexpected)
                }
                media => {
                    let event = self.media(media)?;
                    self.waiting.push_back(event);
                }
            }
        }
    }

    /// Show `text`, which Open Record draws, instead of a picture: a
    /// widget. Empty shows nothing.
    pub fn show_text(&mut self, text: &str) -> Result<Outcome, SdkError> {
        self.request(Call::ShowText {
            text: text.to_owned(),
        })
    }

    /// Listen to `sound`, the value of a setting of the type `sound`, or the
    /// whole mix when it is empty, as number `listener`: `bands` for each
    /// side and `wave` points, `per_second` times at most. Asking again
    /// changes it.
    pub fn listen(
        &mut self,
        listener: u32,
        sound: &str,
        (bands, wave): (u16, u16),
        per_second: u8,
    ) -> Result<Outcome, SdkError> {
        self.request(Call::Listen {
            listener,
            sound: sound.to_owned(),
            bands,
            wave,
            per_second,
        })
    }

    /// Let the user give each of `actions` a shortcut.
    pub fn offer_actions(&mut self, actions: Vec<OfferedAction>) -> Result<Outcome, SdkError> {
        self.request(Call::OfferActions { actions })
    }

    /// Be told what the user does with the keyboard, the mouse and the
    /// gamepads.
    pub fn watch_inputs(
        &mut self,
        keyboard: bool,
        mouse: bool,
        gamepads: bool,
    ) -> Result<Outcome, SdkError> {
        self.request(Call::WatchInputs {
            keyboard,
            mouse,
            gamepads,
        })
    }

    /// Let the user set `settings` on each source that shows the plugin:
    /// what they choose comes with [`Event::PictureSettings`].
    pub fn offer_settings(&mut self, settings: Vec<Setting>) -> Result<Outcome, SdkError> {
        self.request(Call::OfferSettings { settings })
    }

    /// Answer `draw` with a picture of `width` by `height` pixels, 4 bytes
    /// each: red, green, blue and straight alpha, row after row from the
    /// top.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "taking the request makes a second answer to it a compile error"
    )]
    pub fn frame(
        &mut self,
        draw: Draw,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Result<(), SdkError> {
        let bytes = picture_bytes(width, height)
            .filter(|&bytes| bytes as usize == rgba.len())
            .ok_or(SdkError::WrongSize)?;
        write_frame_with(
            &mut self.output,
            &PluginMessage::VideoFrame {
                seq: draw.seq,
                width,
                height,
                bytes,
            },
            rgba,
        )?;
        Ok(())
    }

    /// Answer `draw` with nothing new: what was shown last stays.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "taking the request makes a second answer to it a compile error"
    )]
    pub fn no_frame(&mut self, draw: Draw) -> Result<(), SdkError> {
        write_frame(&mut self.output, &PluginMessage::NoFrame { seq: draw.seq })?;
        Ok(())
    }

    /// Answer `block` with its samples, processed: as many as were given.
    pub fn audio(&mut self, mut block: Block) -> Result<(), SdkError> {
        let samples = std::mem::take(&mut block.samples);
        self.audio_with(block, &samples)
    }

    /// The same with `samples` kept elsewhere: those of `block` are left
    /// aside.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "taking the request makes a second answer to it a compile error"
    )]
    pub fn audio_with(&mut self, block: Block, samples: &[f32]) -> Result<(), SdkError> {
        let Block { seq, length, .. } = block;
        if samples.len() != length {
            return Err(SdkError::WrongSize);
        }
        let bytes = samples_to_bytes(samples);
        write_frame_with(
            &mut self.output,
            &PluginMessage::AudioBlock {
                seq,
                bytes: u32::try_from(bytes.len()).map_err(|_| SdkError::WrongSize)?,
            },
            &bytes,
        )?;
        Ok(())
    }

    /// Answer `picture` with its pixels, filtered: as many as were given.
    pub fn filtered(&mut self, mut picture: Picture) -> Result<(), SdkError> {
        let rgba = std::mem::take(&mut picture.rgba);
        self.filtered_with(picture, &rgba)
    }

    /// The same with the pixels `rgba` kept elsewhere: those of `picture`
    /// are left aside.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "taking the request makes a second answer to it a compile error"
    )]
    pub fn filtered_with(&mut self, picture: Picture, rgba: &[u8]) -> Result<(), SdkError> {
        let Picture { seq, length, .. } = picture;
        if rgba.len() != length {
            return Err(SdkError::WrongSize);
        }
        let bytes = u32::try_from(length).map_err(|_| SdkError::WrongSize)?;
        let answer = PluginMessage::FilteredFrame { seq, bytes };
        write_frame_with(&mut self.output, &answer, rgba)?;
        Ok(())
    }

    /// Answer `wanted` with the next samples of the plugin's sound at
    /// `sample_rate`, its channels interleaved: exactly the milliseconds
    /// asked for, or none when they are silent. The rate has to make a
    /// whole number of samples of them (44,100 and 48,000 do for 20 ms).
    #[expect(
        clippy::needless_pass_by_value,
        reason = "taking the request makes a second answer to it a compile error"
    )]
    pub fn sound(
        &mut self,
        wanted: SoundWanted,
        sample_rate: u32,
        channels: u8,
        samples: &[f32],
    ) -> Result<(), SdkError> {
        let payload = samples_to_bytes(samples);
        let bytes = sound_bytes(sample_rate, channels, wanted.ms)
            .and_then(|whole| {
                [0, whole]
                    .into_iter()
                    .find(|&n| n as usize == payload.len())
            })
            .ok_or(SdkError::WrongSize)?;
        write_frame_with(
            &mut self.output,
            &PluginMessage::SoundBlock {
                seq: wanted.seq,
                sample_rate,
                channels,
                bytes,
            },
            &payload,
        )?;
        Ok(())
    }

    /// What an earlier or this run of the plugin stored under `key`, read
    /// from `working_dir`, the folder the plugin was started in. `None`
    /// when nothing is, or it cannot be read.
    #[must_use]
    pub fn load(&self, working_dir: &Path, key: &str) -> Option<String> {
        let kept = self
            .holds("storage")
            .then(|| working_dir.join(STORE_FOLDER))?;
        stored(&kept, key).ok().flatten()
    }

    /// Send a log line; the host keeps it only in developer mode.
    pub fn log(&mut self, text: &str) -> Result<(), SdkError> {
        write_frame(
            &mut self.output,
            &PluginMessage::Log {
                text: text.to_owned(),
            },
        )?;
        Ok(())
    }

    /// Wait for the host's next message: answer a heartbeat, say goodbye
    /// to a shutdown, or hand over the media it came with.
    pub fn next_event(&mut self) -> Result<Event, SdkError> {
        if let Some(event) = self.waiting.pop_front() {
            return Ok(event);
        }
        match self.read() {
            Ok(HostMessage::Ping { seq }) => {
                self.pong(seq)?;
                Ok(Event::Tick(seq))
            }
            Ok(HostMessage::Shutdown {}) => {
                self.asked_to_stop()?;
                Ok(Event::Shutdown)
            }
            Ok(HostMessage::Reply { .. } | HostMessage::Hello { .. }) => Err(SdkError::Unexpected),
            Ok(media) => self.media(media),
            Err(SdkError::Closed) => Ok(Event::Closed),
            Err(error) => Err(error),
        }
    }

    /// The event of a media message, with the bytes that follow it.
    fn media(&mut self, message: HostMessage) -> Result<Event, SdkError> {
        let bytes = message
            .payload_bytes()
            .ok_or(SdkError::Protocol(ProtocolError::Malformed))?;
        let payload = read_payload(&mut self.input, bytes)?;
        Ok(match message {
            HostMessage::DrawFrame {
                seq,
                time_us,
                picture,
            } => Event::Draw(Draw {
                seq,
                time_us,
                picture: picture.unwrap_or(0),
            }),
            HostMessage::PictureSettings { picture, settings } => {
                Event::PictureSettings { picture, settings }
            }
            HostMessage::EndPicture { picture } => Event::PictureEnd(picture),
            HostMessage::Viewers { platforms } => Event::Viewers(platforms),
            HostMessage::MakeSound { seq, ms } => Event::MakeSound(SoundWanted { seq, ms }),
            HostMessage::ProcessAudio {
                seq,
                sample_rate,
                channels,
                instance,
                ..
            } => {
                let samples = samples_from_bytes(&payload);
                Event::Audio(Block {
                    seq,
                    instance: instance.unwrap_or(0),
                    length: samples.len(),
                    sample_rate,
                    channels,
                    samples,
                })
            }
            HostMessage::StreamStart { video, audio } => Event::StreamStart { video, audio },
            HostMessage::Packet {
                audio_track,
                pts_us,
                dts_us,
                keyframe,
                ..
            } => Event::Packet(Packet {
                audio_track,
                pts_us,
                dts_us,
                keyframe,
                data: payload,
            }),
            HostMessage::EndAudio { instance } => Event::AudioEnd(instance),
            HostMessage::FilterFrame {
                seq,
                instance,
                time_us,
                width,
                height,
                ..
            } => Event::Filter(Picture {
                seq,
                length: payload.len(),
                instance,
                time_us,
                width,
                height,
                rgba: payload,
            }),
            HostMessage::EndFilter { instance } => Event::FilterEnd(instance),
            HostMessage::StreamEnd {} => Event::StreamEnd,
            HostMessage::Spectrum {
                listener,
                time_us,
                peak,
                rms,
                bands,
                wave,
            } => Event::Spectrum(Spectrum {
                listener,
                time_us,
                peak,
                rms,
                bands,
                wave,
            }),
            HostMessage::NowPlaying { playing, .. } => Event::NowPlaying {
                playing,
                art: payload,
            },
            HostMessage::Inputs { time_us, events } => Event::Inputs { time_us, events },
            HostMessage::InputsPaused { paused } => Event::InputsPaused(paused),
            HostMessage::Action { action } => Event::Action(action),
            HostMessage::Scenes { active, names } => Event::Scenes { active, names },
            HostMessage::Hello { .. }
            | HostMessage::Ping { .. }
            | HostMessage::Reply { .. }
            | HostMessage::Shutdown {} => return Err(SdkError::Unexpected),
        })
    }

    fn read(&mut self) -> Result<HostMessage, SdkError> {
        read_frame::<_, HostMessage>(&mut self.input)?.ok_or(SdkError::Closed)
    }

    fn pong(&mut self, seq: u64) -> Result<(), SdkError> {
        write_frame(&mut self.output, &PluginMessage::Pong { seq })?;
        Ok(())
    }

    fn asked_to_stop(&mut self) -> Result<(), SdkError> {
        if self.own_goodbye {
            return Ok(());
        }
        self.goodbye()
    }
}

/// What `folder`, a [`STORE_FOLDER`], keeps under `key`: `None` when
/// nothing is. A key is a plain file name, so nothing outside the folder is
/// read.
pub fn stored(folder: &Path, key: &str) -> Result<Option<String>, Refusal> {
    if !is_key(key) {
        return Err(Refusal::Invalid);
    }
    let path = folder.join(key);
    match path.symlink_metadata() {
        Ok(found) if found.is_file() && found.len() <= MAX_FRAME_BYTES as u64 => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Ok(_) | Err(_) => return Err(Refusal::Failed),
    }
    let mut value = String::new();
    File::open(path)
        .and_then(|file| file.take(MAX_FRAME_BYTES as u64).read_to_string(&mut value))
        .map(|_| Some(value))
        .map_err(|_| Refusal::Failed)
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    fn frames(messages: &[HostMessage]) -> Cursor<Vec<u8>> {
        let mut bytes = Vec::new();
        for message in messages {
            write_frame(&mut bytes, message).unwrap();
        }
        Cursor::new(bytes)
    }

    fn sent(bytes: &[u8]) -> Vec<PluginMessage> {
        let mut input = Cursor::new(bytes);
        let mut out = Vec::new();
        while let Some(message) = read_frame::<_, PluginMessage>(&mut input).unwrap() {
            out.push(message);
        }
        out
    }

    fn hello(protocol: u32) -> HostMessage {
        HostMessage::Hello {
            protocol,
            host_api: "0.1.0".into(),
            plugin_id: "org.example.hello".into(),
            granted: vec!["notify".into()],
        }
    }

    #[test]
    fn a_session_welcomes_requests_ticks_and_says_goodbye() {
        let input = frames(&[
            hello(PROTOCOL_VERSION),
            HostMessage::Ping { seq: 1 },
            HostMessage::Reply {
                id: 1,
                outcome: Outcome::Done,
            },
            HostMessage::Reply {
                id: 2,
                outcome: Outcome::Refused(Refusal::NotGranted),
            },
            HostMessage::Ping { seq: 2 },
            HostMessage::Shutdown {},
        ]);
        let mut output = Vec::new();
        let mut session =
            PluginSession::connect(input, &mut output, "org.example.hello", "1.0.0").unwrap();
        assert!(session.holds("notify"));
        assert!(!session.holds("storage"));
        assert_eq!(session.granted(), ["notify".to_owned()]);
        let notify = Call::Notify { text: "hi".into() };
        assert_eq!(session.request(notify.clone()), Ok(Outcome::Done));
        let store = Call::Store {
            key: "k".into(),
            value: "v".into(),
        };
        assert_eq!(
            session.request(store.clone()),
            Ok(Outcome::Refused(Refusal::NotGranted))
        );
        session.log("working").unwrap();
        assert_eq!(session.next_event(), Ok(Event::Tick(2)));
        assert_eq!(session.next_event(), Ok(Event::Shutdown));
        assert_eq!(session.next_event(), Ok(Event::Closed));
        assert_eq!(
            sent(&output),
            vec![
                PluginMessage::Welcome {
                    protocol: PROTOCOL_VERSION,
                    plugin_id: "org.example.hello".into(),
                    plugin_version: "1.0.0".into(),
                },
                PluginMessage::Request {
                    id: 1,
                    call: notify
                },
                PluginMessage::Pong { seq: 1 },
                PluginMessage::Request { id: 2, call: store },
                PluginMessage::Log {
                    text: "working".into()
                },
                PluginMessage::Pong { seq: 2 },
                PluginMessage::Goodbye {},
            ]
        );
    }

    #[test]
    fn a_session_knows_the_host_api_it_speaks_to() {
        let session = |host_api: &str| {
            let hello = HostMessage::Hello {
                protocol: PROTOCOL_VERSION,
                host_api: host_api.into(),
                plugin_id: "a.b".into(),
                granted: Vec::new(),
            };
            PluginSession::connect(frames(&[hello]), Vec::new(), "a.b", "1.0.0").unwrap()
        };
        let ten = session("0.1.10");
        assert_eq!(ten.host_api(), "0.1.10");
        assert!(ten.host_api_is_at_least(0, 1, 9));
        assert!(ten.host_api_is_at_least(0, 1, 10));
        assert!(!ten.host_api_is_at_least(0, 1, 11));
        assert!(!ten.host_api_is_at_least(0, 2, 0));
        assert!(session("1.0.0").host_api_is_at_least(0, 9, 9));
        // The connection goes on with a host that says it another way.
        for odd in ["", "1", "0.2", "0.2.0.1", "0.2.x"] {
            assert_eq!(session(odd).host_api(), odd);
            assert!(!session(odd).host_api_is_at_least(0, 0, 0), "{odd}");
        }
    }

    #[test]
    fn a_plugin_may_finish_something_before_its_goodbye() {
        let input = frames(&[hello(PROTOCOL_VERSION), HostMessage::Shutdown {}]);
        let mut output = Vec::new();
        let mut session = PluginSession::connect(input, &mut output, "a.b", "1.0.0").unwrap();
        session.say_goodbye_myself();
        assert_eq!(session.next_event(), Ok(Event::Shutdown));
        session.log("finishing").unwrap();
        session.goodbye().unwrap();
        session.fail("main.lua:3: no luck").unwrap();
        let log = PluginMessage::Log {
            text: "finishing".into(),
        };
        let failed = PluginMessage::Failed {
            reason: "main.lua:3: no luck".into(),
        };
        assert_eq!(sent(&output)[1..], [log, PluginMessage::Goodbye {}, failed]);
    }

    #[test]
    fn a_host_out_of_turn_ends_the_session() {
        let mut output = Vec::new();
        assert_eq!(
            PluginSession::connect(frames(&[hello(2)]), &mut output, "a.b", "1.0.0").err(),
            Some(SdkError::WrongProtocol)
        );
        assert_eq!(
            PluginSession::connect(frames(&[]), &mut output, "a.b", "1.0.0").err(),
            Some(SdkError::Closed)
        );
        assert_eq!(
            PluginSession::connect(
                frames(&[HostMessage::Ping { seq: 1 }]),
                &mut output,
                "a.b",
                "1.0.0"
            )
            .err(),
            Some(SdkError::Unexpected)
        );
        let input = frames(&[hello(PROTOCOL_VERSION), HostMessage::Shutdown {}]);
        let mut output = Vec::new();
        let mut session = PluginSession::connect(input, &mut output, "a.b", "1.0.0").unwrap();
        assert_eq!(
            session.request(Call::Notify { text: "x".into() }),
            Err(SdkError::Shutdown)
        );
        assert_eq!(sent(&output).last(), Some(&PluginMessage::Goodbye {}));
        let input = frames(&[
            hello(PROTOCOL_VERSION),
            HostMessage::Reply {
                id: 9,
                outcome: Outcome::Done,
            },
        ]);
        let mut session = PluginSession::connect(input, Vec::new(), "a.b", "1.0.0").unwrap();
        assert_eq!(
            session.request(Call::Notify { text: "x".into() }),
            Err(SdkError::Unexpected)
        );
    }
    #[test]
    fn media_is_handed_over_and_answered_even_during_a_request() {
        let mut input = Vec::new();
        write_frame(&mut input, &hello(PROTOCOL_VERSION)).unwrap();
        // The picture and the block come before the request's reply.
        write_frame(
            &mut input,
            &HostMessage::DrawFrame {
                seq: 1,
                time_us: 40,
                picture: None,
            },
        )
        .unwrap();
        write_frame_with(
            &mut input,
            &HostMessage::ProcessAudio {
                seq: 2,
                sample_rate: 48_000,
                channels: 2,
                instance: Some(3),
                bytes: 8,
            },
            &samples_to_bytes(&[1.0, -1.0]),
        )
        .unwrap();
        let reply = HostMessage::Reply {
            id: 1,
            outcome: Outcome::Done,
        };
        write_frame(&mut input, &reply).unwrap();
        write_frame_with(
            &mut input,
            &HostMessage::Packet {
                audio_track: None,
                pts_us: 7,
                dts_us: 5,
                keyframe: true,
                bytes: 3,
            },
            b"abc",
        )
        .unwrap();
        write_frame(&mut input, &HostMessage::StreamEnd {}).unwrap();

        let mut output = Vec::new();
        let mut session =
            PluginSession::connect(Cursor::new(input), &mut output, "a.b", "1.0.0").unwrap();
        assert_eq!(session.show_text("hi"), Ok(Outcome::Done));
        let Ok(Event::Draw(draw)) = session.next_event() else {
            panic!("a picture asked for");
        };
        assert_eq!(draw.time_us, 40);
        session.frame(draw, 1, 1, &[1, 2, 3, 4]).unwrap();
        let Ok(Event::Audio(mut block)) = session.next_event() else {
            panic!("a block of sound");
        };
        assert_eq!((block.sample_rate, block.channels), (48_000, 2));
        assert_eq!(block.instance, 3);
        assert_eq!(block.samples, [1.0, -1.0]);
        block.samples = vec![0.5, -0.5];
        session.audio(block).unwrap();
        assert_eq!(
            session.next_event(),
            Ok(Event::Packet(Packet {
                audio_track: None,
                pts_us: 7,
                dts_us: 5,
                keyframe: true,
                data: b"abc".to_vec(),
            }))
        );
        assert_eq!(session.next_event(), Ok(Event::StreamEnd));
        assert_eq!(session.next_event(), Ok(Event::Closed));

        let mut written = Cursor::new(output);
        let mut next = || read_frame::<_, PluginMessage>(&mut written).unwrap();
        assert!(matches!(next(), Some(PluginMessage::Welcome { .. })));
        assert!(matches!(next(), Some(PluginMessage::Request { .. })));
        assert_eq!(
            next(),
            Some(PluginMessage::VideoFrame {
                seq: 1,
                width: 1,
                height: 1,
                bytes: 4
            })
        );
        assert_eq!(read_payload(&mut written, 4), Ok(vec![1, 2, 3, 4]));
        assert_eq!(
            read_frame(&mut written),
            Ok(Some(PluginMessage::AudioBlock { seq: 2, bytes: 8 }))
        );
        assert_eq!(
            read_payload(&mut written, 8),
            Ok(samples_to_bytes(&[0.5, -0.5]))
        );
    }

    #[test]
    fn an_audio_source_answers_with_the_sound_asked_for() {
        let input = frames(&[
            hello(PROTOCOL_VERSION),
            HostMessage::MakeSound { seq: 4, ms: 1 },
            HostMessage::MakeSound { seq: 5, ms: 1 },
        ]);
        let mut output = Vec::new();
        let mut session = PluginSession::connect(input, &mut output, "a.b", "1.0.0").unwrap();
        let mut wanted = || match session.next_event() {
            Ok(Event::MakeSound(wanted)) => wanted,
            other => panic!("{other:?}"),
        };
        let (first, second) = (wanted(), wanted());
        assert_eq!(first.ms, 1);
        session.sound(first, 8_000, 1, &[0.5; 8]).unwrap();
        // Half of what was asked for is not sent.
        assert_eq!(
            session.sound(second, 8_000, 1, &[0.5; 4]),
            Err(SdkError::WrongSize)
        );
        let mut written = Cursor::new(output);
        let mut next = || read_frame::<_, PluginMessage>(&mut written).unwrap();
        assert!(matches!(next(), Some(PluginMessage::Welcome { .. })));
        assert_eq!(
            next(),
            Some(PluginMessage::SoundBlock {
                seq: 4,
                sample_rate: 8_000,
                channels: 1,
                bytes: 32
            })
        );
        assert_eq!(
            read_payload(&mut written, 32),
            Ok(samples_to_bytes(&[0.5; 8]))
        );
        assert!(matches!(
            read_frame::<_, PluginMessage>(&mut written),
            Ok(None)
        ));
    }

    #[test]
    fn a_filter_answers_with_a_picture_of_the_size_given() {
        let mut input = Vec::new();
        write_frame(&mut input, &hello(PROTOCOL_VERSION)).unwrap();
        for seq in [7, 8] {
            let handed = HostMessage::FilterFrame {
                seq,
                instance: 2,
                time_us: 30,
                width: 2,
                height: 1,
                bytes: 8,
            };
            write_frame_with(&mut input, &handed, &[5; 8]).unwrap();
        }
        write_frame(&mut input, &HostMessage::EndFilter { instance: 2 }).unwrap();
        let mut output = Vec::new();
        let mut session =
            PluginSession::connect(Cursor::new(input), &mut output, "a.b", "1.0.0").unwrap();
        let mut handed = || match session.next_event() {
            Ok(Event::Filter(picture)) => picture,
            other => panic!("{other:?}"),
        };
        let (mut first, mut second) = (handed(), handed());
        assert_eq!((first.instance, first.time_us), (2, 30));
        assert_eq!((first.width, first.height), (2, 1));
        assert_eq!(first.rgba, [5; 8]);
        first.rgba.fill(6);
        second.rgba.pop();
        session.filtered(first).unwrap();
        assert_eq!(session.filtered(second), Err(SdkError::WrongSize));
        assert_eq!(session.next_event(), Ok(Event::FilterEnd(2)));
        let mut written = Cursor::new(output);
        let mut next = || read_frame::<_, PluginMessage>(&mut written).unwrap();
        assert!(matches!(next(), Some(PluginMessage::Welcome { .. })));
        let answer = PluginMessage::FilteredFrame { seq: 7, bytes: 8 };
        assert_eq!(next(), Some(answer));
        assert_eq!(read_payload(&mut written, 8), Ok(vec![6; 8]));
        assert_eq!(read_frame::<_, PluginMessage>(&mut written), Ok(None));
    }

    #[test]
    fn an_answer_of_the_wrong_size_is_not_sent() {
        let mut output = Vec::new();
        let mut session =
            PluginSession::connect(frames(&[hello(1)]), &mut output, "a.b", "1.0.0").unwrap();
        let draw = || Draw {
            seq: 1,
            time_us: 0,
            picture: 0,
        };
        assert_eq!(
            session.frame(draw(), 2, 2, &[0; 15]),
            Err(SdkError::WrongSize)
        );
        assert_eq!(session.frame(draw(), 0, 2, &[]), Err(SdkError::WrongSize));
        let short = Block {
            instance: 0,
            seq: 1,
            length: 2,
            sample_rate: 48_000,
            channels: 1,
            samples: vec![0.0],
        };
        assert_eq!(session.audio(short), Err(SdkError::WrongSize));
        assert_eq!(sent(&output).len(), 1, "the welcome only");
    }
}

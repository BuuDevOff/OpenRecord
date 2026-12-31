//! What a script is called for, and what it answers, whatever its language.

use std::collections::BTreeMap;
use std::fmt;

use openrecord_plugins::protocol::media::{StreamAudio, StreamVideo};
use openrecord_plugins::protocol::settings::{Audience, OnAir};
use openrecord_plugins::protocol::{Input, Playing, MAX_TEXT_CHARS};
use openrecord_plugins::sdk::{Packet, Spectrum};

/// Why a script stopped, as the user reads it: `main.js:12: x is not
/// defined`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Fault(String);

impl Fault {
    /// One line of at most [`MAX_TEXT_CHARS`] characters.
    pub(crate) fn new(text: &str) -> Self {
        let line: String = text
            .trim()
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .take(MAX_TEXT_CHARS)
            .collect();
        Self(if line.trim().is_empty() {
            "the script failed and gave no reason".to_owned()
        } else {
            line
        })
    }

    /// `message`, which happened at `place` if that is known.
    pub(crate) fn at(place: Option<&str>, message: &str) -> Self {
        match place {
            Some(place) => Self::new(&format!("{place}: {message}")),
            None => Self::new(message),
        }
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A value handed to a script. The keys are written `as_here`; JavaScript
/// is given them `asHere`.
#[derive(Debug)]
pub(crate) enum Given {
    Whole(i64),
    Yes(bool),
    Text(String),
    Bytes(Vec<u8>),
    Samples(Vec<f32>),
    List(Vec<Given>),
    Fields(Vec<(&'static str, Given)>),
    /// Keys that are the plugin's own, given as they are.
    Named(BTreeMap<String, String>),
}

fn whole(value: impl TryInto<i64>) -> Given {
    Given::Whole(value.try_into().unwrap_or(i64::MAX))
}

/// What the script is called for.
#[derive(Debug)]
pub(crate) enum Event {
    Start,
    Tick,
    Draw {
        picture: u32,
        time_us: u64,
        settings: BTreeMap<String, String>,
    },
    PictureEnd(u32),
    Audio {
        instance: u32,
        sample_rate: u32,
        channels: u8,
        samples: Vec<f32>,
    },
    AudioEnd(u32),
    Filter {
        instance: u32,
        time_us: u64,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    },
    FilterEnd(u32),
    Sound {
        ms: u32,
    },
    Viewers(Vec<Audience>),
    StreamStart {
        video: StreamVideo,
        audio: Vec<StreamAudio>,
    },
    Packet(Packet),
    StreamEnd,
    Spectrum(Spectrum),
    NowPlaying {
        playing: Option<Playing>,
        art: Vec<u8>,
    },
    Inputs {
        time_us: u64,
        events: Vec<Input>,
    },
    InputsPaused(bool),
    Action(String),
    Scenes {
        active: Option<String>,
        names: Vec<String>,
    },
    Stop,
}

/// What an event's own memory is called, when the script changes it in
/// place and it is the answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum InPlace {
    Samples,
    Pixels,
}

/// What a script answers with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Answer<'a> {
    Nothing,
    Text(&'a str),
    Picture {
        width: u32,
        height: u32,
        rgba: &'a [u8],
    },
    Sound {
        sample_rate: u32,
        channels: u8,
        samples: &'a [f32],
    },
    /// The event's own samples or pixels, changed in place.
    Samples(&'a [f32]),
    Pixels(&'a [u8]),
}

/// Takes a script's answer while it is still in the engine's memory.
pub(crate) type Answering<'a> = dyn FnMut(Answer<'_>) + 'a;

/// A script loaded in its engine.
pub(crate) trait Engine {
    /// Whether the script gives a function for `event`.
    fn takes(&self, event: &Event) -> bool;

    /// What it lets the user set, as it wrote it.
    fn settings(&self) -> Result<Option<serde_json::Value>, Fault>;

    /// Call the script's function for `event`, and hand what it answers to
    /// `answer`: once, unless the call failed.
    fn call(&self, event: Event, answer: &mut Answering<'_>) -> Result<(), Fault>;
}

impl Event {
    /// The name of the script's function, in JavaScript and in Lua.
    pub(crate) const fn names(&self) -> (&'static str, &'static str) {
        match self {
            Self::Start => ("start", "start"),
            Self::Tick => ("tick", "tick"),
            Self::Draw { .. } => ("draw", "draw"),
            Self::PictureEnd(_) => ("pictureEnd", "picture_end"),
            Self::Audio { .. } => ("audio", "audio"),
            Self::AudioEnd(_) => ("audioEnd", "audio_end"),
            Self::Filter { .. } => ("filter", "filter"),
            Self::FilterEnd(_) => ("filterEnd", "filter_end"),
            Self::Sound { .. } => ("sound", "sound"),
            Self::Viewers(_) => ("viewers", "viewers"),
            Self::StreamStart { .. } => ("streamStart", "stream_start"),
            Self::Packet(_) => ("packet", "packet"),
            Self::StreamEnd => ("streamEnd", "stream_end"),
            Self::Spectrum(_) => ("spectrum", "spectrum"),
            Self::NowPlaying { .. } => ("nowPlaying", "now_playing"),
            Self::Inputs { .. } => ("inputs", "inputs"),
            Self::InputsPaused(_) => ("inputsPaused", "inputs_paused"),
            Self::Action(_) => ("action", "action"),
            Self::Scenes { .. } => ("scenes", "scenes"),
            Self::Stop => ("stop", "stop"),
        }
    }

    /// Whether it changes the event's own memory, and which.
    pub(crate) const fn in_place(&self) -> Option<InPlace> {
        match self {
            Self::Audio { .. } => Some(InPlace::Samples),
            Self::Filter { .. } => Some(InPlace::Pixels),
            _ => None,
        }
    }

    /// Whether what the function returns is an answer: the others may
    /// return anything, which is left aside.
    pub(crate) const fn is_asked(&self) -> bool {
        matches!(self, Self::Draw { .. } | Self::Sound { .. })
    }

    /// The function's argument after `host`, if it has one.
    pub(crate) fn given(self) -> Option<Given> {
        Some(match self {
            Self::Start | Self::Tick | Self::StreamEnd | Self::Stop => return None,
            Self::PictureEnd(number) | Self::AudioEnd(number) | Self::FilterEnd(number) => {
                whole(number)
            }
            Self::Draw {
                picture,
                time_us,
                settings,
            } => Given::Fields(vec![
                ("picture", whole(picture)),
                ("time_us", whole(time_us)),
                ("settings", Given::Named(settings)),
            ]),
            Self::Audio {
                instance,
                sample_rate,
                channels,
                samples,
            } => Given::Fields(vec![
                ("instance", whole(instance)),
                ("sample_rate", whole(sample_rate)),
                ("channels", whole(channels)),
                ("samples", Given::Samples(samples)),
            ]),
            Self::Filter {
                instance,
                time_us,
                width,
                height,
                rgba,
            } => Given::Fields(vec![
                ("instance", whole(instance)),
                ("time_us", whole(time_us)),
                ("width", whole(width)),
                ("height", whole(height)),
                ("rgba", Given::Bytes(rgba)),
            ]),
            Self::Sound { ms } => Given::Fields(vec![("ms", whole(ms))]),
            Self::Viewers(platforms) => Given::List(platforms.into_iter().map(audience).collect()),
            Self::StreamStart { video, audio } => Given::Fields(vec![
                ("video", video_track(video)),
                (
                    "audio",
                    Given::List(audio.into_iter().map(audio_track).collect()),
                ),
            ]),
            Self::Packet(packet) => stream_packet(packet),
            Self::Spectrum(heard) => spectrum(heard),
            Self::NowPlaying { playing, art } => {
                let mut fields = vec![("art", Given::Bytes(art))];
                fields.extend(playing.map(|playing| ("playing", what_plays(playing))));
                Given::Fields(fields)
            }
            Self::Inputs { time_us, events } => Given::Fields(vec![
                ("time_us", whole(time_us)),
                (
                    "events",
                    Given::List(events.into_iter().filter_map(input).collect()),
                ),
            ]),
            Self::InputsPaused(paused) => Given::Yes(paused),
            Self::Action(action) => Given::Text(action),
            Self::Scenes { active, names } => {
                let names = names.into_iter().map(Given::Text).collect();
                let mut fields = vec![("names", Given::List(names))];
                fields.extend(active.map(|active| ("active", Given::Text(active))));
                Given::Fields(fields)
            }
        })
    }
}

fn spectrum(heard: Spectrum) -> Given {
    let levels = |levels: Vec<u16>| Given::List(levels.into_iter().map(whole).collect());
    Given::Fields(vec![
        ("listener", whole(heard.listener)),
        ("time_us", whole(heard.time_us)),
        ("peak", levels(heard.peak)),
        ("rms", levels(heard.rms)),
        ("bands", levels(heard.bands)),
        ("wave", levels(heard.wave)),
    ])
}

fn what_plays(playing: Playing) -> Given {
    Given::Fields(vec![
        ("player", Given::Text(playing.player)),
        ("title", Given::Text(playing.title)),
        ("artist", Given::Text(playing.artist)),
        ("album", Given::Text(playing.album)),
        ("playing", Given::Yes(playing.playing)),
        ("position_ms", whole(playing.position_ms)),
        ("duration_ms", whole(playing.duration_ms)),
        ("at_us", whole(playing.at_us)),
    ])
}

/// `None` for a kind this version does not know.
fn input(input: Input) -> Option<Given> {
    let of = |what: &str, mut fields: Vec<(&'static str, Given)>| {
        fields.push(("what", Given::Text(what.to_owned())));
        Some(Given::Fields(fields))
    };
    match input {
        Input::Key { code, down } => of(
            "key",
            vec![("code", Given::Text(code)), ("down", Given::Yes(down))],
        ),
        Input::Button { button, down } => of(
            "button",
            vec![("button", whole(button)), ("down", Given::Yes(down))],
        ),
        Input::Move { dx, dy } => of("move", vec![("dx", whole(dx)), ("dy", whole(dy))]),
        Input::Wheel { dy } => of("wheel", vec![("dy", whole(dy))]),
        Input::PadButton { pad, button, down } => of(
            "pad-button",
            vec![
                ("pad", whole(pad)),
                ("button", Given::Text(button)),
                ("down", Given::Yes(down)),
            ],
        ),
        Input::PadAxis { pad, axis, value } => of(
            "pad-axis",
            vec![
                ("pad", whole(pad)),
                ("axis", Given::Text(axis)),
                ("value", whole(value)),
            ],
        ),
        _ => None,
    }
}

fn audience(of: Audience) -> Given {
    let state = match of.state {
        OnAir::Live => "live",
        OnAir::Offline => "offline",
        OnAir::Unknown => "unknown",
    };
    let mut fields = vec![
        ("platform", Given::Text(of.platform)),
        ("state", Given::Text(state.to_owned())),
    ];
    fields.extend(of.viewers.map(|count| ("viewers", whole(count))));
    Given::Fields(fields)
}

fn video_track(video: StreamVideo) -> Given {
    Given::Fields(vec![
        ("codec", Given::Text(video.codec)),
        ("width", whole(video.width)),
        ("height", whole(video.height)),
        ("fps_num", whole(video.fps_num)),
        ("fps_den", whole(video.fps_den)),
        ("framing", Given::Text(video.framing)),
        ("config", Given::Text(video.config)),
    ])
}

fn audio_track(audio: StreamAudio) -> Given {
    Given::Fields(vec![
        ("codec", Given::Text(audio.codec)),
        ("sample_rate", whole(audio.sample_rate)),
        ("channels", whole(audio.channels)),
        ("config", Given::Text(audio.config)),
    ])
}

fn stream_packet(packet: Packet) -> Given {
    let mut fields = vec![
        ("pts_us", whole(packet.pts_us)),
        ("dts_us", whole(packet.dts_us)),
        ("keyframe", Given::Yes(packet.keyframe)),
        ("data", Given::Bytes(packet.data)),
    ];
    fields.extend(
        packet
            .audio_track
            .map(|track| ("audio_track", whole(track))),
    );
    Given::Fields(fields)
}

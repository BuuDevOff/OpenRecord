//! A clip's notification and sound on Linux (ADR-0397): the desktop's
//! notification service, and the sound server's own protocol, which
//! PulseAudio and PipeWire speak. No library is loaded.

use std::ffi::CString;
use std::io::{BufReader, Error, ErrorKind, Result};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;

use openrecord_application::ports::clip_notice::ClipNews;
use pulseaudio::protocol::stream::{BufferAttr, StreamFlags};
use pulseaudio::protocol::{
    read_command_message, read_reply_message, write_command_message, write_memblock, AuthParams,
    AuthReply, ChannelMap, ChannelVolume, Command, CreatePlaybackStreamReply, PlaybackStreamParams,
    Prop, Props, SampleFormat, SampleSpec, SetClientNameReply, DEFAULT_SINK, MAX_VERSION,
};
use tracing::{debug, warn};

use super::notification::Notification;
use super::{on_a_thread, HEADER, RATE, SHOWN_FOR};
use crate::dbus::Bus;
use crate::toast::linux::{Service, Stays};

/// How long the sound server has to answer, the end of the sound included.
const ANSWER: Duration = Duration::from_secs(5);

/// Whether the desktop has a notification service.
pub(super) fn can_show() -> bool {
    Service::open(&Bus::Session).is_ok()
}

/// The clips' notification.
pub(super) struct Card {
    service: Service,
    shown: Option<u32>,
}

impl Card {
    pub(super) fn open() -> Option<Self> {
        Self::on(&Bus::Session)
    }

    fn on(bus: &Bus) -> Option<Self> {
        Some(Self {
            service: Service::open(bus).ok()?,
            shown: None,
        })
    }
}

impl Notification for Card {
    fn show(&mut self, news: &ClipNews) -> bool {
        let shown = self.service.notify(
            self.shown.unwrap_or(0),
            (&news.title, &news.detail),
            Stays::For(SHOWN_FOR),
            false,
        );
        if shown.is_err() {
            warn!("the notice of a clip was not shown");
        }
        self.shown = shown.ok();
        self.shown.is_some()
    }

    fn clear(&mut self) {
        if let Some(id) = self.shown.take() {
            // Often gone already, by the time it was given.
            let _ = self.service.close(id);
        }
    }
}

/// Play `sound`, a file of [`super::wav`], on the default output.
pub(super) fn play(sound: &'static [u8]) {
    on_a_thread(move || {
        let played = pulseaudio::socket_path_from_env()
            .ok_or_else(|| Error::from(ErrorKind::NotFound))
            .and_then(|server| play_on(&server, &sound[HEADER..]));
        if let Err(error) = played {
            debug!(kind = ?error.kind(), "the sound of a clip was not played");
        }
    });
}

/// Play the mono 16-bit `samples` on the server that listens at `server`,
/// until they were heard.
fn play_on(server: &Path, samples: &[u8]) -> Result<()> {
    let stream = UnixStream::connect(server)?;
    stream.set_read_timeout(Some(ANSWER))?;
    stream.set_write_timeout(Some(ANSWER))?;
    let mut server = BufReader::new(stream);
    let cookie = pulseaudio::cookie_path_from_env()
        .and_then(|path| std::fs::read(path).ok())
        .unwrap_or_default();
    let hello = Command::Auth(AuthParams {
        version: MAX_VERSION,
        supports_shm: false,
        supports_memfd: false,
        cookie,
    });
    write_command_message(server.get_mut(), 0, &hello, MAX_VERSION).map_err(failed)?;
    let (_, hello) = read_reply_message::<AuthReply>(&mut server, MAX_VERSION).map_err(failed)?;
    let version = MAX_VERSION.min(hello.version);

    let name = |name: &str| CString::new(name).map_err(Error::other);
    let mut client = Props::new();
    client.set(Prop::ApplicationName, name("Open Record")?);
    write_command_message(
        server.get_mut(),
        1,
        &Command::SetClientName(client),
        version,
    )
    .map_err(failed)?;
    read_reply_message::<SetClientNameReply>(&mut server, version).map_err(failed)?;

    let mut props = Props::new();
    props.set(Prop::MediaName, name("Clip")?);
    props.set(Prop::MediaRole, name("event")?);
    let stream = Command::CreatePlaybackStream(PlaybackStreamParams {
        sample_spec: SampleSpec {
            format: SampleFormat::S16Le,
            channels: 1,
            sample_rate: RATE,
        },
        channel_map: ChannelMap::mono(),
        cvolume: Some(ChannelVolume::norm(1)),
        sink_name: Some(DEFAULT_SINK.to_owned()),
        // Heard at once: an output may otherwise keep two seconds ahead.
        buffer_attr: BufferAttr {
            target_length: RATE * 2 / 10,
            ..BufferAttr::default()
        },
        flags: StreamFlags {
            adjust_latency: true,
            ..StreamFlags::default()
        },
        props,
        ..PlaybackStreamParams::default()
    });
    write_command_message(server.get_mut(), 2, &stream, version).map_err(failed)?;
    let (_, stream) =
        read_reply_message::<CreatePlaybackStreamReply>(&mut server, version).map_err(failed)?;

    let mut left = samples;
    let mut wanted = stream.requested_bytes as usize;
    loop {
        // Whole samples.
        let (now, later) = left.split_at(wanted.min(left.len()) & !1);
        if !now.is_empty() {
            write_memblock(server.get_mut(), stream.channel, now, 0).map_err(failed)?;
            left = later;
            if left.is_empty() {
                let drain = Command::DrainPlaybackStream(stream.channel);
                write_command_message(server.get_mut(), DRAINED, &drain, version)
                    .map_err(failed)?;
            }
        }
        wanted = 0;
        match read_command_message(&mut server, version).map_err(failed)? {
            (DRAINED, Command::Reply) => return Ok(()),
            (_, Command::Request(request)) => wanted = request.length as usize,
            (_, Command::Error(_) | Command::PlaybackStreamKilled(_)) => {
                return Err(Error::from(ErrorKind::ConnectionRefused));
            }
            _ => {}
        }
    }
}

/// The number of the message that asks to be told of the end.
const DRAINED: u32 = 3;

fn failed(error: impl std::error::Error + Send + Sync + 'static) -> Error {
    Error::other(error)
}

#[cfg(test)]
mod tests {
    use std::process::Command as Process;
    use std::time::Instant;

    use super::super::sound;
    use super::*;

    /// Plays both sounds on the sound server of the session, where the test
    /// is run with one of its own (a null output in a container).
    #[test]
    #[ignore = "plays a sound on the default output"]
    fn the_sound_is_played_to_its_end_live() {
        let server = pulseaudio::socket_path_from_env().expect("a sound server runs");
        for saved in [true, false] {
            let samples = &sound(saved)[HEADER..];
            let began = Instant::now();
            play_on(&server, samples).unwrap();
            // Told of its end once it was heard, 0.22 seconds after its
            // start: not dropped.
            assert!(began.elapsed() >= Duration::from_millis(200));
        }
    }

    #[test]
    fn without_a_sound_server_nothing_is_played() {
        let nowhere = Path::new("/nonexistent/openrecord-test-sound");
        assert!(play_on(nowhere, &sound(true)[HEADER..]).is_err());
    }

    /// The whole of it over the session's own service, dunst for example:
    /// `dunstctl` then tells what it shows.
    #[test]
    #[ignore = "shows a real notification; needs dunst"]
    fn a_clip_is_shown_and_taken_back_live() {
        let shown = || {
            let count = Process::new("dunstctl")
                .args(["count", "displayed"])
                .output()
                .expect("dunst runs");
            String::from_utf8(count.stdout).unwrap().trim().to_owned()
        };
        assert!(can_show());
        let mut card = Card::open().unwrap();
        assert!(card.show(&ClipNews {
            saved: true,
            title: "Clip saved".into(),
            detail: String::new(),
        }));
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(shown(), "1");
        card.clear();
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(shown(), "0");
    }
}

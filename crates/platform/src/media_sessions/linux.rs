//! The players of the session bus that speak MPRIS.
//!
//! Sources: "MPRIS D-Bus Interface Specification", version 2.2, and its
//! "Metadata" page on freedesktop.org. A player is a name under
//! `org.mpris.MediaPlayer2`; its properties change with
//! `PropertiesChanged`, but `Position`, which only `Seeked` tells. The
//! picture is read when `mpris:artUrl` is a file: Open Record fetches none
//! from the network.

use std::collections::HashMap;
use std::io::Read;
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_io::Timer;
use futures::channel::oneshot;
use futures::future::{select, Either};
use futures::stream::{select_all, StreamExt as _};
use openrecord_application::ports::media_sessions::{
    album_art, playing_text, MediaSessionError, MediaWatch, NowPlaying, Tell, MAX_ART_BYTES,
};
use zbus::message::Type;
use zbus::wire::{OwnedVariant, Variant};
use zbus::{Connection, MatchRule, MessageStream};

use super::{chosen, Standing};
use crate::dbus::Bus;

const PLAYERS: &str = "org.mpris.MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const PATH: &str = "/org/mpris/MediaPlayer2";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";

/// How long after a signal the others of the same change are waited for.
const SETTLE: Duration = Duration::from_millis(80);

/// How long after a failure the bus is asked again.
const AGAIN: Duration = Duration::from_secs(30);

/// Most players looked at.
const MAX_PLAYERS: usize = 16;

type Properties = HashMap<String, OwnedVariant>;

/// Watch the players of `bus` until the watch is dropped.
pub(super) fn watch(tell: Tell, bus: Bus) -> Result<MediaWatch, MediaSessionError> {
    // Never sent: dropped with the watch, it ends the thread.
    let (held, over) = oneshot::channel::<()>();
    std::thread::Builder::new()
        .name("openrecord-now-playing".into())
        .spawn(move || {
            zbus::block_on(async {
                let watched = pin!(run(&bus, &tell));
                select(watched, over).await;
            });
        })
        .map_err(|_| MediaSessionError::Failed)?;
    Ok(MediaWatch::new(held))
}

/// Watch without end, starting over after a failure.
async fn run(bus: &Bus, tell: &Tell) {
    loop {
        if let Err(error) = follow(bus, tell).await {
            // The kind alone: the text of an error may quote a message.
            let absent = crate::dbus::is_absent(&error);
            tracing::warn!(
                absent,
                "what the computer plays is not known; asked again later"
            );
        }
        tell(None);
        Timer::after(AGAIN).await;
    }
}

async fn signals(
    bus: &Connection,
    interface: &'static str,
    member: &'static str,
) -> zbus::Result<MessageStream> {
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .interface(interface)
        .member(member);
    let rule = if member == "NameOwnerChanged" {
        rule.arg0ns(PLAYERS)
    } else {
        rule.path(PATH)
    };
    MessageStream::for_match_rule(rule.build()?, bus, None).await
}

/// Read what plays now and after each signal, until the bus closes.
async fn follow(bus: &Bus, tell: &Tell) -> zbus::Result<()> {
    let bus = bus.connect().await?;
    let mut heard = select_all([
        signals(&bus, PROPERTIES, "PropertiesChanged").await?,
        signals(&bus, PLAYER, "Seeked").await?,
        signals(&bus, "org.freedesktop.DBus", "NameOwnerChanged").await?,
    ]);
    let mut art = Art::default();
    loop {
        tell(read(&bus, &mut art).await?);
        if heard.next().await.is_none() {
            return Ok(());
        }
        let mut settled = Timer::after(SETTLE);
        while let Either::Left((Some(_), _)) = select(heard.next(), &mut settled).await {}
    }
}

/// What the player that plays has.
async fn read(bus: &Connection, art: &mut Art) -> zbus::Result<Option<NowPlaying>> {
    let names: Vec<String> = bus
        .call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "ListNames",
            &(),
        )
        .await?
        .body()
        .deserialize()?;
    let is_player = |name: &String| {
        let end = name.strip_prefix(PLAYERS);
        end.is_some_and(|end| end.starts_with('.'))
    };
    let mut players = Vec::new();
    for name in names.into_iter().filter(is_player).take(MAX_PLAYERS) {
        // One that went, or does not answer, is left out.
        if let Ok(properties) = all(bus, &name, PLAYER).await {
            players.push((name, properties, Instant::now()));
        }
    }
    let standings: Vec<Standing> = players
        .iter()
        .map(|(_, properties, _)| standing(properties))
        .collect();
    let Some(chosen) = chosen(&standings, None) else {
        return Ok(None);
    };
    let (name, properties, at) = &players[chosen];
    let about = all(bus, name, PLAYERS).await.unwrap_or_default();
    let player = text(about.get("Identity"));
    let playing = standings[chosen] == Standing::Plays;
    Ok(Some(now_playing(&player, properties, playing, *at, art)))
}

async fn all(bus: &Connection, name: &str, interface: &str) -> zbus::Result<Properties> {
    bus.call_method(Some(name), PATH, Some(PROPERTIES), "GetAll", &interface)
        .await?
        .body()
        .deserialize()
}

fn standing(properties: &Properties) -> Standing {
    match text(properties.get("PlaybackStatus")).as_str() {
        "Playing" => Standing::Plays,
        "Paused" => Standing::Paused,
        _ => Standing::Silent,
    }
}

fn now_playing(
    player: &str,
    properties: &Properties,
    playing: bool,
    at: Instant,
    art: &mut Art,
) -> NowPlaying {
    let none = HashMap::new();
    let piece = properties
        .get("Metadata")
        .and_then(|piece| HashMap::<String, OwnedVariant>::try_from(piece.clone()).ok())
        .unwrap_or(none);
    NowPlaying {
        player: player.to_owned(),
        title: text(piece.get("xesam:title")),
        artist: text(piece.get("xesam:artist")),
        album: text(piece.get("xesam:album")),
        playing,
        position: micros(properties.get("Position")),
        length: micros(piece.get("mpris:length")),
        at,
        art: art.of(&text(piece.get("mpris:artUrl"))),
    }
}

/// A text, or several with commas; empty for anything else.
fn text(value: Option<&OwnedVariant>) -> String {
    fn read(value: &Variant<'_>) -> String {
        match value {
            Variant::Str(text) => text.as_str().to_owned(),
            Variant::Variant(inner) => read(inner),
            Variant::Array(all) => {
                let all: Vec<String> = all.iter().map(read).collect();
                all.join(", ")
            }
            _ => String::new(),
        }
    }
    value.map_or_else(String::new, |value| playing_text(&read(value)))
}

/// Microseconds, whatever the whole number a player writes them in.
fn micros(value: Option<&OwnedVariant>) -> Duration {
    let micros = match value.map(|value| &**value) {
        Some(Variant::I64(micros)) => u64::try_from(*micros).unwrap_or(0),
        Some(Variant::U64(micros)) => *micros,
        Some(Variant::I32(micros)) => u64::try_from(*micros).unwrap_or(0),
        Some(Variant::U32(micros)) => u64::from(*micros),
        _ => 0,
    };
    Duration::from_micros(micros)
}

/// The picture read last, and where from.
#[derive(Debug, Default)]
struct Art {
    url: String,
    art: Option<Arc<[u8]>>,
}

impl Art {
    /// The picture at `url`, read once while it stays the same. One that
    /// could not be read is tried again: some players write it late.
    fn of(&mut self, url: &str) -> Option<Arc<[u8]>> {
        if self.url != url || self.art.is_none() {
            url.clone_into(&mut self.url);
            self.art = local_path(url).and_then(|path| read_art(&path));
        }
        self.art.clone()
    }
}

/// The file `url` names on this computer.
fn local_path(url: &str) -> Option<PathBuf> {
    let path = url.strip_prefix("file://")?;
    let path = path.strip_prefix("localhost").unwrap_or(path);
    if !path.starts_with('/') {
        return None;
    }
    let mut bytes = Vec::with_capacity(path.len());
    let mut rest = path.as_bytes();
    while let Some((&first, after)) = rest.split_first() {
        let escaped = after.get(..2).filter(|_| first == b'%');
        let escaped = escaped.and_then(|hex| std::str::from_utf8(hex).ok());
        if let Some(byte) = escaped.and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
            bytes.push(byte);
            rest = &after[2..];
        } else {
            bytes.push(first);
            rest = after;
        }
    }
    Some(PathBuf::from(std::ffi::OsString::from_vec(bytes)))
}

fn read_art(path: &Path) -> Option<Arc<[u8]>> {
    // A pipe or a device would never end.
    let about = std::fs::metadata(path).ok()?;
    if !about.is_file() || about.len() > MAX_ART_BYTES as u64 {
        return None;
    }
    let mut bytes = Vec::new();
    let file = std::fs::File::open(path).ok()?;
    let most = MAX_ART_BYTES as u64 + 1;
    file.take(most).read_to_end(&mut bytes).ok()?;
    album_art(bytes)
}

#[cfg(test)]
mod tests;

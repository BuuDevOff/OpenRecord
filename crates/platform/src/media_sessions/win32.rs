//! The media sessions of Windows, `Windows.Media.Control` (Windows 10,
//! version 1809 and later). The calls are WinRT methods the `windows` crate
//! makes safe; this module has no `unsafe`.
//!
//! The events come on threads of the system: they set what has to be read
//! again and wake this watch's thread, which waits otherwise. A call to a
//! program that does not answer holds up that thread alone, so nobody waits
//! for its end.
//!
//! Source: the `GlobalSystemMediaTransportControlsSessionManager`,
//! `...Session` and `...SessionTimelineProperties` pages of
//! learn.microsoft.com.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, RecvTimeoutError, SyncSender};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use openrecord_application::ports::media_sessions::{
    album_art, playing_text, MediaSessionError, MediaWatch, NowPlaying, Tell, MAX_ART_BYTES,
};
use windows::core::Result;
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Storage::Streams::{DataReader, IRandomAccessStreamReference};

use super::{chosen, Standing};

/// How long after an event the others of the same change are waited for.
const SETTLE: Duration = Duration::from_millis(80);

/// How long after a failure the system is asked again.
const AGAIN: Duration = Duration::from_secs(30);

/// From 1601, where Windows counts from, to 1970, in ticks of 100 ns.
const TO_1970: i64 = 116_444_736_000_000_000;

/// What an event says has to be read again.
#[derive(Debug, Default)]
struct Changed {
    /// Programs came or went.
    sessions: AtomicBool,
    /// Another piece, or its picture came.
    piece: AtomicBool,
    /// The watch ended.
    over: AtomicBool,
}

/// Sets and wakes, from the threads of the system.
#[derive(Clone)]
struct Waker {
    changed: Arc<Changed>,
    wake: SyncSender<()>,
}

impl Waker {
    fn wake(&self, what: impl Fn(&Changed) -> Option<&AtomicBool>) {
        if let Some(what) = what(&self.changed) {
            what.store(true, Ordering::Release);
        }
        // Full: a wake waits already.
        let _ = self.wake.try_send(());
    }
}

/// Ends the thread when dropped.
struct Held(Waker);

impl Drop for Held {
    fn drop(&mut self) {
        self.0.wake(|changed| Some(&changed.over));
    }
}

pub(super) fn watch(tell: Tell) -> std::result::Result<MediaWatch, MediaSessionError> {
    let (wake, woken) = sync_channel(1);
    let waker = Waker {
        changed: Arc::default(),
        wake,
    };
    let ours = waker.clone();
    std::thread::Builder::new()
        .name("openrecord-now-playing".into())
        .spawn(move || run(&ours, &woken, &tell))
        .map_err(|_| MediaSessionError::Failed)?;
    Ok(MediaWatch::new(Held(waker)))
}

/// Watch until the end, starting over after a failure.
fn run(waker: &Waker, woken: &Receiver<()>, tell: &Tell) {
    while !waker.changed.over.load(Ordering::Acquire) {
        if let Err(error) = follow(waker, woken, tell) {
            let code = format_args!("{:#010x}", error.code().0);
            tracing::warn!(
                code,
                "what the computer plays is not known; asked again later"
            );
            tell(None);
            let until = Instant::now() + AGAIN;
            while !waker.changed.over.load(Ordering::Acquire) {
                let left = until.saturating_duration_since(Instant::now());
                if left.is_zero() || woken.recv_timeout(left) == Err(RecvTimeoutError::Timeout) {
                    break;
                }
            }
        }
    }
}

/// Read what plays now and after each event, until the watch ends.
fn follow(waker: &Waker, woken: &Receiver<()>, tell: &Tell) -> Result<()> {
    let manager = Watched::new(waker)?;
    let mut sessions = manager.sessions(waker)?;
    let mut kept: Option<(Session, Piece)> = None;
    loop {
        // Taken before the reads: an event since is read at the next turn.
        let piece_changed = waker.changed.piece.swap(false, Ordering::AcqRel);
        if waker.changed.sessions.swap(false, Ordering::AcqRel) {
            sessions = manager.sessions(waker)?;
        }
        let playing = read(&manager.manager, &sessions, &mut kept, piece_changed);
        if waker.changed.over.load(Ordering::Acquire) {
            return Ok(());
        }
        tell(playing);
        if woken.recv().is_err() {
            return Ok(());
        }
        std::thread::sleep(SETTLE);
        let _ = woken.try_recv();
        if waker.changed.over.load(Ordering::Acquire) {
            return Ok(());
        }
    }
}

/// The manager with its events, given back when dropped.
struct Watched {
    manager: Manager,
    current: i64,
    listed: i64,
}

impl Watched {
    fn new(waker: &Waker) -> Result<Self> {
        let manager = Manager::RequestAsync()?.join()?;
        let ours = waker.clone();
        let current = manager.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
            ours.wake(|_| None);
            Ok(())
        }))?;
        let ours = waker.clone();
        let listed = manager.SessionsChanged(&TypedEventHandler::new(move |_, _| {
            ours.wake(|changed| Some(&changed.sessions));
            Ok(())
        }))?;
        Ok(Self {
            manager,
            current,
            listed,
        })
    }

    fn sessions(&self, waker: &Waker) -> Result<Vec<Followed>> {
        let all = self.manager.GetSessions()?;
        // One that went since is left out: another event comes.
        let all = (0..all.Size()?).filter_map(|at| all.GetAt(at).ok());
        Ok(all
            .filter_map(|session| Followed::new(session, waker).ok())
            .collect())
    }
}

impl Drop for Watched {
    fn drop(&mut self) {
        let _ = self.manager.RemoveCurrentSessionChanged(self.current);
        let _ = self.manager.RemoveSessionsChanged(self.listed);
    }
}

/// A program with its events, given back when dropped.
struct Followed {
    session: Session,
    state: i64,
    piece: i64,
    timeline: i64,
}

impl Followed {
    fn new(session: Session, waker: &Waker) -> Result<Self> {
        let ours = waker.clone();
        let state = session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
            ours.wake(|_| None);
            Ok(())
        }))?;
        let ours = waker.clone();
        let piece = session.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
            ours.wake(|changed| Some(&changed.piece));
            Ok(())
        }))?;
        let ours = waker.clone();
        let timeline =
            session.TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| {
                ours.wake(|_| None);
                Ok(())
            }))?;
        Ok(Self {
            session,
            state,
            piece,
            timeline,
        })
    }

    fn standing(&self) -> Standing {
        let status = self.session.GetPlaybackInfo();
        match status.and_then(|info| info.PlaybackStatus()) {
            Ok(Status::Playing) => Standing::Plays,
            Ok(Status::Paused) => Standing::Paused,
            _ => Standing::Silent,
        }
    }
}

impl Drop for Followed {
    fn drop(&mut self) {
        let _ = self.session.RemovePlaybackInfoChanged(self.state);
        let _ = self.session.RemoveMediaPropertiesChanged(self.piece);
        let _ = self.session.RemoveTimelinePropertiesChanged(self.timeline);
    }
}

/// What a program plays, without where it is.
#[derive(Clone, Default)]
struct Piece {
    player: String,
    title: String,
    artist: String,
    album: String,
    art: Option<Arc<[u8]>>,
}

/// What plays now. The texts and the picture are read again only when they
/// changed, or for another program than the one `kept`.
fn read(
    manager: &Manager,
    sessions: &[Followed],
    kept: &mut Option<(Session, Piece)>,
    piece_changed: bool,
) -> Option<NowPlaying> {
    let current = manager.GetCurrentSession().ok();
    let preferred = current.and_then(|current| {
        sessions
            .iter()
            .position(|followed| followed.session == current)
    });
    let standings: Vec<Standing> = sessions.iter().map(Followed::standing).collect();
    let Some(at) = chosen(&standings, preferred) else {
        *kept = None;
        return None;
    };
    let session = &sessions[at].session;
    let same = kept.as_ref().is_some_and(|(of, _)| of == session);
    if piece_changed || !same {
        let piece = read_piece(session).unwrap_or_default();
        *kept = Some((session.clone(), piece));
    }
    let (_, piece) = kept.as_ref()?;
    let playing = standings[at] == Standing::Plays;
    let (position, length, at) = timeline(session, playing);
    Some(NowPlaying {
        player: piece.player.clone(),
        title: piece.title.clone(),
        artist: piece.artist.clone(),
        album: piece.album.clone(),
        playing,
        position,
        length,
        at,
        art: piece.art.clone(),
    })
}

fn read_piece(session: &Session) -> Result<Piece> {
    let player = session.SourceAppUserModelId().unwrap_or_default();
    let piece = session.TryGetMediaPropertiesAsync()?.join()?;
    let artist = piece.Artist()?;
    let artist = if artist.is_empty() {
        piece.AlbumArtist()?
    } else {
        artist
    };
    let picture = piece.Thumbnail().and_then(|picture| read_picture(&picture));
    Ok(Piece {
        player: player_name(&player.to_string_lossy()),
        title: playing_text(&piece.Title()?.to_string_lossy()),
        artist: playing_text(&artist.to_string_lossy()),
        album: playing_text(&piece.AlbumTitle()?.to_string_lossy()),
        // Without one is common, and no reason to leave the texts out.
        art: picture.ok().flatten(),
    })
}

fn read_picture(picture: &IRandomAccessStreamReference) -> Result<Option<Arc<[u8]>>> {
    let stream = picture.OpenReadAsync()?.join()?;
    let size = stream.Size()?;
    let Some(size) = u32::try_from(size)
        .ok()
        .filter(|size| (1..=MAX_ART_BYTES).contains(&(*size as usize)))
    else {
        return Ok(None);
    };
    let reader = DataReader::CreateDataReader(&stream)?;
    let loaded = reader.LoadAsync(size)?.join()?;
    let mut bytes = vec![0; loaded.min(size) as usize];
    reader.ReadBytes(&mut bytes)?;
    Ok(album_art(bytes))
}

/// Where it is, how long it is, and when that was true.
fn timeline(session: &Session, playing: bool) -> (Duration, Duration, Instant) {
    let now = Instant::now();
    let read = || {
        let timeline = session.GetTimelineProperties()?;
        let start = timeline.StartTime()?.duration;
        let position = ticks(timeline.Position()?.duration - start);
        let length = ticks(timeline.EndTime()?.duration - start);
        let updated = timeline.LastUpdatedTime()?.universal_time;
        Result::Ok((position, length, updated))
    };
    let Ok((position, length, updated)) = read() else {
        return (Duration::ZERO, Duration::ZERO, now);
    };
    let since = age(updated, SystemTime::now()).filter(|_| playing);
    let at = since.and_then(|since| now.checked_sub(since));
    (position, length, at.unwrap_or(now))
}

/// `ticks` of 100 ns; none below zero.
fn ticks(ticks: i64) -> Duration {
    Duration::from_nanos(u64::try_from(ticks).unwrap_or(0).saturating_mul(100))
}

/// How long before `now` the program told a position at `updated`; `None`
/// when it never said when, or it cannot be.
fn age(updated: i64, now: SystemTime) -> Option<Duration> {
    let since_1970 = updated.checked_sub(TO_1970).filter(|ticks| *ticks > 0)?;
    let now = now.duration_since(UNIX_EPOCH).ok()?;
    let age = now.checked_sub(ticks(since_1970))?;
    (age < Duration::from_hours(24)).then_some(age)
}

/// A name for the program Windows knows as `id`: `Spotify.exe`,
/// `Vendor.Player_1a2b3c!App`, or a number that says nothing.
fn player_name(id: &str) -> String {
    let (package, app) = id.split_once('!').map_or(("", id), |(p, a)| (p, a));
    let app = if app.eq_ignore_ascii_case("app") {
        let name = package.split('_').next().unwrap_or(package);
        name.rsplit('.').next().unwrap_or(name)
    } else {
        app.rsplit(['\\', '/']).next().unwrap_or(app)
    };
    let end = app.len().saturating_sub(4);
    let app = match app.get(end..) {
        Some(end_of) if end_of.eq_ignore_ascii_case(".exe") => &app[..end],
        _ => app,
    };
    if app.len() >= 12 && app.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return String::new();
    }
    let mut letters = playing_text(app).chars().collect::<Vec<char>>();
    if let Some(first) = letters.first_mut() {
        first.make_ascii_uppercase();
    }
    letters.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_is_named_from_what_windows_calls_it() {
        for (id, name) in [
            ("Spotify.exe", "Spotify"),
            ("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", "Spotify"),
            ("Vendor.ZunePlayer_8wekyb3d8bbwe!App", "ZunePlayer"),
            ("chrome", "Chrome"),
            (r"C:\Programs\vlc.EXE", "Vlc"),
            ("308046B0AF4A39CB", ""),
            ("é", "é"),
            ("", ""),
        ] {
            assert_eq!(player_name(id), name, "{id}");
        }
    }

    #[test]
    fn the_age_of_a_position_is_what_the_clocks_say_or_nothing() {
        let now = UNIX_EPOCH + Duration::from_secs(1_000_000);
        let ticks_at = |seconds: i64| TO_1970 + seconds * 10_000_000;
        assert_eq!(age(ticks_at(999_997), now), Some(Duration::from_secs(3)));
        assert_eq!(age(0, now), None, "never said");
        assert_eq!(age(ticks_at(1_000_009), now), None, "in the future");
        assert_eq!(age(ticks_at(900_000), now), None, "too old to be one");
        assert_eq!(ticks(-5), Duration::ZERO);
        assert_eq!(ticks(10_000_000), Duration::from_secs(1));
    }
}

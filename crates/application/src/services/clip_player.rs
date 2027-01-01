//! Plays a recording inside Open Record (ADR-0354): the service behind
//! the Library tab's player.
//!
//! Each file opened gets a thread of its own, which owns its
//! [`VideoFileStream`] (Media Foundation's objects stay on the thread
//! that made them) and its [`ClipSound`]. The thread decodes a few
//! pictures ahead, makes each one fit the room it is shown in, and
//! publishes the one that is due:
//!
//! - while the file has a sound that is heard, the ear leads: the picture
//!   follows [`ClipSound::clock`];
//! - otherwise, and once the sound is over, the system's monotonic clock
//!   does;
//! - when decoding falls behind, the pictures late are skipped, never the
//!   sound.
//!
//! Commands reach the thread through a channel; several seeks waiting
//! together become the last one, so dragging the position does not queue
//! up work. Closing a file, or opening another, tells its thread to end
//! and does not wait for it; [`ClipPlayer::wait_closed`] does, so that the
//! file can then be deleted. Logs never carry a path.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_channel::{unbounded, Receiver, RecvTimeoutError, Sender, TryRecvError};
use tracing::{error, warn};

use crate::ports::clip_player::{
    ClipPhase, ClipPlayer, ClipSound, ClipSoundState, ClipSounds, ClipState, SoundClock,
};
use crate::ports::program::{PreviewFrame, VideoFilePicture, VideoFileReader, VideoFileStream};
use crate::services::picture_fit::fitted;

/// Pictures decoded ahead of the one shown.
const AHEAD: usize = 4;
/// How long the thread waits at most while it plays, so that the position
/// shown and the sound's clock stay fresh.
const TICK: Duration = Duration::from_millis(15);
/// How late decoding may be before pictures are skipped.
const LATE_NS: u64 = 100_000_000;
/// How long the picture waits for the listening device to start.
const DEVICE_START: Duration = Duration::from_secs(2);

/// What the listening device did not do in [`DEVICE_START`].
const DEVICE_SILENT: &str = "The listening device did not start.";

/// What the player's thread is asked.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Command {
    Play,
    Pause,
    Seek(u64),
    Volume(f32),
    Room((u32, u32)),
}

/// What the view reads.
#[derive(Default)]
struct Shown {
    state: ClipState,
    picture: Option<Arc<PreviewFrame>>,
    /// Pictures published since the player was made: a sequence number is
    /// never used twice, whatever the file.
    published: u64,
    /// The file the state is about: a thread told to end stops writing.
    session: u64,
}

/// The file open.
struct Open {
    commands: Sender<Command>,
    thread: JoinHandle<()>,
}

#[derive(Default)]
struct Held {
    open: Option<Open>,
    /// The threads told to end, not known to have.
    ending: Vec<JoinHandle<()>>,
    volume: Option<u8>,
    sessions: u64,
}

/// The player.
pub struct ClipPlayerService {
    videos: Arc<dyn VideoFileReader>,
    sounds: Option<Arc<dyn ClipSounds>>,
    shown: Arc<Mutex<Shown>>,
    held: Mutex<Held>,
}

impl std::fmt::Debug for ClipPlayerService {
    // The file open is the user's: only that there is one.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClipPlayerService")
            .field("open", &lock(&self.held).open.is_some())
            .field("sounds", &self.sounds.is_some())
            .finish_non_exhaustive()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `percent` of the loudest, as the ear judges it.
fn gain(percent: u8) -> f32 {
    let share = f32::from(percent.min(100)) / 100.0;
    share * share
}

impl ClipPlayerService {
    /// A player reading pictures with `videos` and hearing with `sounds`;
    /// without it, files play silently and the state says so.
    #[must_use]
    pub fn new(videos: Arc<dyn VideoFileReader>, sounds: Option<Arc<dyn ClipSounds>>) -> Self {
        Self {
            videos,
            sounds,
            shown: Arc::default(),
            held: Mutex::default(),
        }
    }

    /// Tell the thread of the file open to end, and show `phase` from now
    /// on. Returns the number of the file that comes next.
    fn leave(&self, held: &mut Held, phase: ClipPhase) -> u64 {
        held.ending.retain(|thread| !thread.is_finished());
        if let Some(open) = held.open.take() {
            // Its channel closes here: the thread ends at its next look.
            drop(open.commands);
            held.ending.push(open.thread);
        }
        held.sessions += 1;
        let mut shown = lock(&self.shown);
        shown.session = held.sessions;
        shown.picture = None;
        shown.state = ClipState {
            phase,
            ..ClipState::default()
        };
        held.sessions
    }

    fn send(&self, command: Command) {
        if let Some(open) = &lock(&self.held).open {
            // The thread ended after a failure: the state says it.
            let _ = open.commands.send(command);
        }
    }
}

impl ClipPlayer for ClipPlayerService {
    fn open(&self, path: &Path, room: (u32, u32)) {
        let mut held = lock(&self.held);
        let session = self.leave(&mut held, ClipPhase::Opening);
        let (commands, received) = unbounded();
        let file = File {
            path: path.to_path_buf(),
            videos: Arc::clone(&self.videos),
            sounds: self.sounds.clone(),
            screen: Screen {
                shown: Arc::clone(&self.shown),
                session,
            },
            room,
            volume: gain(held.volume.unwrap_or(100)),
        };
        let spawned = std::thread::Builder::new()
            .name("openrecord-clip".to_owned())
            .spawn(move || file.run(&received));
        match spawned {
            Ok(thread) => held.open = Some(Open { commands, thread }),
            Err(error) => {
                warn!(%error, "could not start the player's thread");
                lock(&self.shown).state.phase =
                    ClipPhase::Failed("The video could not be opened.".to_owned());
            }
        }
    }

    fn play(&self) {
        self.send(Command::Play);
    }

    fn pause(&self) {
        self.send(Command::Pause);
    }

    fn seek(&self, at: Duration) {
        {
            // Shown there at once, before the picture of that time is read.
            let state = &mut lock(&self.shown).state;
            if state.phase == ClipPhase::Ready {
                state.position = state.duration.map_or(at, |duration| at.min(duration));
                state.ended = false;
            }
        }
        self.send(Command::Seek(
            u64::try_from(at.as_nanos()).unwrap_or(u64::MAX),
        ));
    }

    fn set_volume(&self, percent: u8) {
        lock(&self.held).volume = Some(percent);
        self.send(Command::Volume(gain(percent)));
    }

    fn set_room(&self, room: (u32, u32)) {
        self.send(Command::Room(room));
    }

    fn close(&self) {
        self.leave(&mut lock(&self.held), ClipPhase::Closed);
    }

    fn wait_closed(&self) {
        let ending = std::mem::take(&mut lock(&self.held).ending);
        for thread in ending {
            if thread.join().is_err() {
                error!("the player's thread panicked");
            }
        }
    }

    fn state(&self) -> ClipState {
        lock(&self.shown).state.clone()
    }

    fn picture(&self) -> Option<Arc<PreviewFrame>> {
        lock(&self.shown).picture.clone()
    }
}

/// Where a file's thread writes what is shown, for as long as its file is
/// the one open.
struct Screen {
    shown: Arc<Mutex<Shown>>,
    session: u64,
}

impl Screen {
    fn write(&self, change: impl FnOnce(&mut Shown)) {
        let mut shown = lock(&self.shown);
        if shown.session == self.session {
            change(&mut shown);
        }
    }

    fn picture(&self, picture: Picture) {
        self.write(|shown| {
            shown.published += 1;
            shown.picture = Some(Arc::new(PreviewFrame {
                width: picture.width,
                height: picture.height,
                bgra: picture.bgra.into(),
                sequence: shown.published,
            }));
        });
    }
}

/// A file about to be played.
struct File {
    path: PathBuf,
    videos: Arc<dyn VideoFileReader>,
    sounds: Option<Arc<dyn ClipSounds>>,
    screen: Screen,
    room: (u32, u32),
    volume: f32,
}

impl File {
    /// The thread of the file, until its channel closes.
    fn run(self, commands: &Receiver<Command>) {
        let session = self.screen.session;
        let shown = Arc::clone(&self.screen.shown);
        let failed = |reason: String| {
            Screen { shown, session }.write(|shown| {
                shown.state.phase = ClipPhase::Failed(reason);
                shown.state.playing = false;
            });
        };
        match self.open() {
            Ok(mut playback) => {
                if let Err(reason) = playback.run(commands) {
                    failed(reason);
                }
            }
            Err(reason) => failed(reason),
        }
    }

    fn open(self) -> Result<Playback, String> {
        let stream = self.videos.open_for(&self.path, self.room)?;
        let info = stream.info();
        if info.width == 0 || info.height == 0 {
            return Err("This video has no picture.".to_owned());
        }
        let mut heard = if info.has_audio {
            ClipSoundState::Heard
        } else {
            ClipSoundState::Silent
        };
        let mut sound = None;
        if info.has_audio {
            let opened = self.sounds.as_ref().map_or_else(
                || Err("Open Record cannot play sound on this system yet.".to_owned()),
                |sounds| sounds.open(&self.path),
            );
            match opened {
                Ok(mut opened) => {
                    opened.set_volume(self.volume);
                    sound = Some(opened);
                }
                Err(reason) => heard = ClipSoundState::Unheard(reason),
            }
        }
        self.screen.write(|shown| {
            shown.state.phase = ClipPhase::Ready;
            shown.state.pixels = (info.width, info.height);
            shown.state.duration = info.duration_ns.map(Duration::from_nanos);
            shown.state.sound = heard;
        });
        Ok(Playback {
            stream,
            sound,
            screen: self.screen,
            room: self.room,
            duration_ns: info.duration_ns,
            ahead: VecDeque::with_capacity(AHEAD),
            at_end: false,
            end_ns: 0,
            position_ns: 0,
            lead: Lead::Still,
        })
    }
}

/// A picture made to fit, and when it shows.
struct Picture {
    at_ns: u64,
    width: u32,
    height: u32,
    bgra: Arc<Vec<u8>>,
}

/// What moves the position.
#[derive(Debug, Clone, Copy)]
enum Lead {
    /// Nothing: it is paused.
    Still,
    /// The sound, playing since this instant.
    Ear(Instant),
    /// The system's clock, from the position it had at this instant.
    Clock(Instant, u64),
}

/// A file being played, on its thread.
struct Playback {
    stream: Box<dyn VideoFileStream>,
    sound: Option<Box<dyn ClipSound>>,
    screen: Screen,
    room: (u32, u32),
    duration_ns: Option<u64>,
    /// Pictures decoded and not shown yet, in order.
    ahead: VecDeque<Picture>,
    /// Whether the last picture was decoded.
    at_end: bool,
    /// When the last picture decoded so far stops showing.
    end_ns: u64,
    position_ns: u64,
    lead: Lead,
}

impl Playback {
    fn run(&mut self, commands: &Receiver<Command>) -> Result<(), String> {
        // The first picture, before anything is asked.
        if !self.decode()? {
            return Err("This video has no picture.".to_owned());
        }
        self.show_first();
        loop {
            // Whatever waits is done first, then what is due is shown, then
            // one picture is decoded ahead: a command never waits for more
            // than one picture.
            let wait = self.wait();
            let first = match wait {
                None => match commands.recv() {
                    Ok(command) => Some(command),
                    Err(_) => return Ok(()),
                },
                Some(wait) => match commands.recv_timeout(wait) {
                    Ok(command) => Some(command),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return Ok(()),
                },
            };
            if let Some(first) = first {
                let mut waiting = vec![first];
                loop {
                    match commands.try_recv() {
                        Ok(command) => waiting.push(command),
                        Err(TryRecvError::Empty) => break,
                        Err(TryRecvError::Disconnected) => return Ok(()),
                    }
                }
                self.obey(&waiting)?;
            }
            self.advance()?;
            self.report();
        }
    }

    fn playing(&self) -> bool {
        !matches!(self.lead, Lead::Still)
    }

    /// How long nothing has to be done; `None` while paused: until the
    /// next command.
    fn wait(&self) -> Option<Duration> {
        if !self.playing() {
            return None;
        }
        if self.ahead.len() < AHEAD && !self.at_end {
            return Some(Duration::ZERO);
        }
        let next = self.ahead.front().map_or(TICK, |picture| {
            Duration::from_nanos(picture.at_ns.saturating_sub(self.position_ns))
        });
        Some(next.clamp(Duration::from_millis(1), TICK))
    }

    /// Do what was asked while the thread was busy: of several seeks, the
    /// last; of several rooms, the last.
    fn obey(&mut self, waiting: &[Command]) -> Result<(), String> {
        let mut playing = self.playing();
        let mut target = None;
        let mut fit_again = false;
        for command in waiting {
            match *command {
                Command::Play => {
                    playing = true;
                    if self.finished() && target.is_none() {
                        target = Some(0);
                    }
                }
                Command::Pause => playing = false,
                Command::Seek(at) => target = Some(at),
                Command::Volume(volume) => {
                    if let Some(sound) = &mut self.sound {
                        sound.set_volume(volume);
                    }
                }
                Command::Room(room) => {
                    if room != self.room {
                        fit_again = true;
                        self.stream.set_room(room);
                    }
                    self.room = room;
                }
            }
        }
        // Paused, the picture shown has to be read again to fit the new
        // room; playing, the next one fits it.
        if target.is_none() && fit_again && !playing {
            target = Some(self.position_ns);
        }
        let was_playing = self.playing();
        if let Some(at) = target {
            self.go_to(at)?;
        }
        if playing && (!was_playing || target.is_some()) {
            self.start();
        } else if !playing && was_playing {
            self.stop();
        }
        Ok(())
    }

    /// Whether it played to its end.
    fn finished(&self) -> bool {
        self.at_end && self.ahead.is_empty() && self.position_ns >= self.last_ns()
    }

    /// Where the file ends: its length, or the end of its last picture
    /// when it has none or its pictures go on after it.
    fn last_ns(&self) -> u64 {
        if self.at_end {
            self.duration_ns.unwrap_or(0).max(self.end_ns)
        } else {
            self.duration_ns.unwrap_or(u64::MAX)
        }
    }

    /// Show the picture of `at_ns`, and wait there.
    fn go_to(&mut self, at_ns: u64) -> Result<(), String> {
        let at_ns = at_ns.min(self.duration_ns.unwrap_or(u64::MAX));
        self.stop();
        self.stream.seek(at_ns)?;
        self.ahead.clear();
        self.at_end = false;
        self.position_ns = at_ns;
        self.decode()?;
        self.show_first();
        Ok(())
    }

    /// Show the picture a file opens on, or the one a seek gives, whatever
    /// its time: a file may start a little before its first picture.
    fn show_first(&mut self) {
        if let Some(picture) = self.ahead.pop_front() {
            self.screen.picture(picture);
        }
    }

    /// Play from the position.
    fn start(&mut self) {
        let from = self.position_ns;
        self.lead = Lead::Clock(Instant::now(), from);
        let Some(sound) = &mut self.sound else {
            return;
        };
        match sound.play(from) {
            Ok(()) => self.lead = Lead::Ear(Instant::now()),
            Err(reason) => self.unheard(reason),
        }
    }

    /// Stay on the position.
    fn stop(&mut self) {
        self.lead = Lead::Still;
        if let Some(sound) = &mut self.sound {
            sound.pause();
        }
    }

    /// The sound cannot be heard: go on without it.
    fn unheard(&mut self, reason: String) {
        warn!("a clip plays without its sound");
        self.sound = None;
        self.screen
            .write(|shown| shown.state.sound = ClipSoundState::Unheard(reason));
        if self.playing() {
            self.lead = Lead::Clock(Instant::now(), self.position_ns);
        }
    }

    /// Move the position, show what is due, decode one picture ahead and
    /// stop at the end.
    fn advance(&mut self) -> Result<(), String> {
        if !self.playing() {
            return Ok(());
        }
        self.follow();
        self.show_due();
        if self.ahead.len() < AHEAD && !self.at_end {
            if self.ahead.is_empty() && self.position_ns > self.end_ns.saturating_add(LATE_NS) {
                self.stream.skip_to(self.position_ns);
            }
            self.decode()?;
            self.show_due();
        }
        if self.finished() {
            self.position_ns = self.last_ns();
            self.stop();
        }
        Ok(())
    }

    /// The position now: what is heard, or the clock. It never goes back.
    fn follow(&mut self) {
        let now = Instant::now();
        let at = match self.lead {
            Lead::Still => return,
            Lead::Clock(since, from) => from.saturating_add(nanos(now - since)),
            Lead::Ear(since) => match self.sound.as_ref().map(|sound| sound.clock()) {
                Some(SoundClock::At(at)) => at,
                Some(SoundClock::Starting) if now - since < DEVICE_START => self.position_ns,
                Some(SoundClock::Starting) => {
                    self.unheard(DEVICE_SILENT.to_owned());
                    self.position_ns
                }
                Some(SoundClock::Over) | None => {
                    self.lead = Lead::Clock(now, self.position_ns);
                    self.position_ns
                }
            },
        };
        self.position_ns = at.max(self.position_ns).min(self.last_ns());
    }

    /// Show the last picture whose time has come, dropping those before.
    fn show_due(&mut self) {
        let mut due = None;
        while self
            .ahead
            .front()
            .is_some_and(|picture| picture.at_ns <= self.position_ns)
        {
            due = self.ahead.pop_front();
        }
        if let Some(picture) = due {
            self.screen.picture(picture);
        }
    }

    /// Decode the next picture and make it fit; `false` after the last.
    fn decode(&mut self) -> Result<bool, String> {
        let Some(picture) = self.stream.next_picture()? else {
            self.at_end = true;
            return Ok(false);
        };
        self.end_ns = picture
            .at_ns
            .saturating_add(picture.duration_ns.unwrap_or(0));
        self.ahead.push_back(fit(&picture, self.room)?);
        Ok(true)
    }

    /// Say where it is.
    fn report(&self) {
        let (playing, ended) = (self.playing(), self.finished());
        let position = Duration::from_nanos(self.position_ns);
        self.screen.write(|shown| {
            shown.state.playing = playing;
            shown.state.ended = ended;
            shown.state.position = position;
        });
    }
}

fn nanos(duration: Duration) -> u64 {
    u64::try_from(duration.as_nanos()).unwrap_or(u64::MAX)
}

/// `picture` as it is shown in `room`.
fn fit(picture: &VideoFilePicture, room: (u32, u32)) -> Result<Picture, String> {
    const UNREADABLE: &str = "A picture of this video could not be read.";
    let fitted = fitted(&picture.frame, room).ok_or_else(|| UNREADABLE.to_owned())?;
    Ok(Picture {
        at_ns: picture.at_ns,
        width: fitted.width,
        height: fitted.height,
        bgra: fitted.bgra,
    })
}

#[cfg(test)]
#[path = "clip_player_tests.rs"]
mod tests;

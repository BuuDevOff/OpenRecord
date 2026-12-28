//! The names of the running instance as files of the user's (ADR-0397).
//!
//! Each name has two files in a folder only the user may open
//! ([`Folder`]): a lock file, locked by the instance as long as it runs,
//! and a Unix socket it hears the later starts on. The system gives the
//! lock up when the process ends, however it ends, so a crash leaves
//! nothing but two files the next start takes over.
//!
//! A start that finds the lock taken connects, writes one byte ([`SHOW`]
//! or [`SHOW_SAFE`]) and reads: [`SHOWN`] when the window came forward,
//! [`ENDING`] when the instance is ending. The connection then stays open
//! until the instance is gone, which is how the start learns of it.

use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::net::Shutdown;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use openrecord_application::ports::second_start::{SecondStart, SecondStartSender, SecondStarts};
use rustix::event::{poll, PollFd, PollFlags};
use tracing::{info, warn};

use super::{Claim, Instance, Waits};

mod folder;

use folder::Folder;

/// The most instances found by name: one, and those that go on beside
/// others that hang.
const SLOTS: u32 = 4;

/// How long a start waits before it looks again at an instance that does
/// not listen: it is starting, ending or hung.
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// How long the instance waits for what a start asks: it writes at once.
const REQUEST_WAIT: Duration = Duration::from_secs(1);

/// Name of the thread that hears the second starts.
const THREAD: &str = "openrecord-second-starts";

/// A start asks for the window.
const SHOW: u8 = b's';
/// A start in safe mode asks for the window.
const SHOW_SAFE: u8 = b'S';
/// The window came forward.
const SHOWN: u8 = b'w';
/// The instance is ending.
const ENDING: u8 = b'e';

/// See [`super::claim`].
pub(super) fn claim(name: &str, safe_mode: bool, waits: Waits) -> Claim {
    let folder = match Folder::open() {
        Ok(folder) => folder,
        Err(error) => {
            warn!(kind = ?error.kind(), "no private folder for the instance name");
            return Claim::Ours(Instance::unnamed());
        }
    };
    for slot in 0..SLOTS {
        let names = Names::new(&folder, name, slot);
        match names.claim(safe_mode, waits) {
            Ok(Taken::Ours(held, sender, starts)) => {
                return Claim::Ours(Instance {
                    held: Some(held),
                    sender,
                    starts: Arc::new(starts),
                })
            }
            Ok(Taken::HandedOver) => return Claim::HandedOver,
            Ok(Taken::NoAnswer) => {
                warn!("another Open Record runs and does not answer; going on beside it");
            }
            Err(error) => {
                warn!(kind = ?error.kind(), "the instance name was refused");
                break;
            }
        }
    }
    Claim::Ours(Instance::unnamed())
}

/// What became of a claim on one name.
enum Taken {
    Ours(Held, SecondStartSender, SecondStarts),
    HandedOver,
    NoAnswer,
}

/// What the instance that runs answered.
enum Answer {
    /// It brought its window forward.
    Shown,
    /// It is gone, or was ending and is gone: its name may be free.
    Gone,
    /// Nothing, in the time it had.
    None,
}

/// The files of one name.
struct Names {
    lock: PathBuf,
    socket: PathBuf,
}

impl Names {
    fn new(folder: &Folder, name: &str, slot: u32) -> Self {
        // Short: the path of a socket has at most 103 bytes on macOS.
        let stem = format!("{:016x}.{slot}", digest(name));
        Self {
            lock: folder.file(&format!("{stem}.lock")),
            socket: folder.file(&format!("{stem}.sock")),
        }
    }

    fn claim(self, safe_mode: bool, waits: Waits) -> std::io::Result<Taken> {
        let mut unanswered = Instant::now();
        let mut ending = None;
        loop {
            if let Some(lock) = self.try_lock()? {
                return Ok(self.hold(lock, waits));
            }
            match self.ask(safe_mode, waits, &mut ending) {
                Answer::Shown => return Ok(Taken::HandedOver),
                Answer::None => return Ok(Taken::NoAnswer),
                Answer::Gone => {}
            }
            // It said it was ending, or does not listen yet or any more.
            if let Some(since) = ending {
                if Instant::elapsed(&since) >= waits.ending {
                    return Ok(Taken::NoAnswer);
                }
                unanswered = Instant::now();
            } else if unanswered.elapsed() >= waits.answer {
                return Ok(Taken::NoAnswer);
            }
            std::thread::sleep(LOOK_AGAIN);
        }
    }

    /// The lock of this name, when no other instance has it.
    fn try_lock(&self) -> std::io::Result<Option<File>> {
        loop {
            let file = OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .mode(0o600)
                .open(&self.lock)?;
            match file.try_lock() {
                Ok(()) => {}
                Err(std::fs::TryLockError::WouldBlock) => return Ok(None),
                Err(std::fs::TryLockError::Error(error)) => return Err(error),
            }
            // An instance that ends removes the file it had locked: a lock
            // on a file no longer there holds nothing.
            match std::fs::symlink_metadata(&self.lock) {
                Ok(there) if there.ino() == file.metadata()?.ino() => return Ok(Some(file)),
                Ok(_) => {}
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
    }

    /// Ask the instance that runs to bring its window forward, and wait for
    /// its answer or its end. `ending` is when one first said it is ending.
    fn ask(&self, safe_mode: bool, waits: Waits, ending: &mut Option<Instant>) -> Answer {
        let Ok(mut stream) = UnixStream::connect(&self.socket) else {
            return Answer::Gone;
        };
        let request = if safe_mode { SHOW_SAFE } else { SHOW };
        if stream.write_all(&[request]).is_err() {
            return Answer::Gone;
        }
        let mut until = Instant::now() + waits.answer;
        let mut told = false;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Answer::None;
            }
            match stream.set_read_timeout(Some(left)) {
                Ok(()) => {}
                // macOS refuses it once the other end has closed. The read
                // then waits for nothing: it gives what was said before.
                Err(error) if error.kind() == ErrorKind::InvalidInput => {}
                Err(_) => return Answer::None,
            }
            let mut answer = [0];
            match stream.read(&mut answer) {
                Ok(0) => return Answer::Gone,
                // A window that closes may still answer: this start then
                // waits for the end all the same.
                Ok(_) if answer[0] == SHOWN && !told => return Answer::Shown,
                Ok(_) => {
                    told = true;
                    let since = *ending.get_or_insert_with(|| {
                        info!("another Open Record is ending; waiting for its end");
                        Instant::now()
                    });
                    until = since + waits.ending;
                }
                Err(error) => match error.kind() {
                    ErrorKind::Interrupted | ErrorKind::WouldBlock | ErrorKind::TimedOut => {}
                    _ => return Answer::Gone,
                },
            }
        }
    }

    /// The name is this process's: hear the starts after it from now on.
    fn hold(self, lock: File, waits: Waits) -> Taken {
        let (sender, starts) = SecondStarts::channel();
        let asked = Arc::new(Asked::default());
        let hears = match self.listen(&sender, &asked, waits.starting) {
            Ok(hears) => Some(hears),
            Err(error) => {
                warn!(
                    kind = ?error.kind(),
                    "later starts are not heard: they will go on by themselves"
                );
                None
            }
        };
        let held = Held {
            names: self,
            asked,
            hears,
            lock: Some(lock),
        };
        Taken::Ours(held, sender, starts)
    }

    /// Listen on the socket, on a thread of its own.
    fn listen(
        &self,
        sender: &SecondStartSender,
        asked: &Arc<Asked>,
        starting: Duration,
    ) -> std::io::Result<Hears> {
        // What an instance that crashed left: the lock says it is gone.
        remove(&self.socket);
        let listener = UnixListener::bind(&self.socket)?;
        listener.set_nonblocking(true)?;
        let (stop, stopped) = UnixStream::pair()?;
        let (sender, asked) = (sender.clone(), Arc::clone(asked));
        let thread = std::thread::Builder::new()
            .name(THREAD.into())
            .spawn(move || hear(&listener, &stopped, &sender, &asked, starting))?;
        Ok(Hears { stop, thread })
    }
}

/// Hand each start that asks over to the window until `stopped` closes.
/// Until the window takes them, this answers for it: the window opens in
/// front by itself, unless it takes longer than `starting`.
fn hear(
    listener: &UnixListener,
    stopped: &UnixStream,
    sender: &SecondStartSender,
    asked: &Arc<Asked>,
    starting: Duration,
) {
    let began = Instant::now();
    loop {
        let mut waited = [
            PollFd::new(stopped, PollFlags::IN),
            PollFd::new(listener, PollFlags::IN),
        ];
        match poll(&mut waited, None) {
            Ok(_) => {}
            Err(rustix::io::Errno::INTR) => continue,
            Err(error) => {
                warn!(
                    code = error.raw_os_error(),
                    "later starts are no longer heard"
                );
                return;
            }
        }
        if !waited[0].revents().is_empty() {
            return;
        }
        let stream = match listener.accept() {
            Ok((stream, _)) => stream,
            Err(error) if error.kind() == ErrorKind::WouldBlock => continue,
            Err(error) => {
                warn!(kind = ?error.kind(), "a later start was not heard");
                // Out of descriptors, most likely: not in a tight loop.
                std::thread::sleep(LOOK_AGAIN);
                continue;
            }
        };
        let Some(safe_mode) = request(&stream) else {
            continue;
        };
        info!("another start of Open Record: bringing the window forward");
        let start = asked.add(stream);
        if !sender.is_taken() && began.elapsed() < starting {
            start.say(SHOWN);
        }
        sender.post(SecondStart::new(safe_mode, move || start.say(SHOWN)));
    }
}

/// Whether the start at the other end asks for safe mode; `None` when it
/// asks nothing.
fn request(mut stream: &UnixStream) -> Option<bool> {
    // macOS gives an accepted socket the mode of its listener.
    stream.set_nonblocking(false).ok()?;
    stream.set_read_timeout(Some(REQUEST_WAIT)).ok()?;
    let mut request = [0];
    stream.read_exact(&mut request).ok()?;
    match request[0] {
        SHOW => Some(false),
        SHOW_SAFE => Some(true),
        _ => None,
    }
}

/// A start that waits for its answer. Dropped without one, it asks again.
#[derive(Debug)]
struct Start(UnixStream);

impl Start {
    fn say(&self, answer: u8) {
        // A start that no longer waits is gone: nobody misses the answer.
        let _ = (&self.0).write_all(&[answer]);
    }
}

/// The starts that wait, told when the instance is ending.
#[derive(Debug, Default)]
struct Asked {
    starts: Mutex<Vec<Weak<Start>>>,
    /// Those told that it is ending, whose connection tells its end.
    waiting: Mutex<Vec<Arc<Start>>>,
    ending: AtomicBool,
}

impl Asked {
    fn add(&self, stream: UnixStream) -> Arc<Start> {
        let start = Arc::new(Start(stream));
        {
            let mut starts = self.starts.lock().unwrap_or_else(PoisonError::into_inner);
            starts.retain(|start| start.strong_count() > 0);
            starts.push(Arc::downgrade(&start));
        }
        // After it is in the list: `end` misses none.
        if self.ending.load(Ordering::SeqCst) {
            self.tell_the_end();
        }
        start
    }

    fn end(&self) {
        self.ending.store(true, Ordering::SeqCst);
        self.tell_the_end();
    }

    fn tell_the_end(&self) {
        let mut starts = self.starts.lock().unwrap_or_else(PoisonError::into_inner);
        let mut waiting = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        for start in starts.drain(..).filter_map(|start| start.upgrade()) {
            start.say(ENDING);
            waiting.push(start);
        }
    }

    /// Close the connections: the name is free.
    fn close(&self) {
        let mut waiting = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        for start in waiting.drain(..) {
            let _ = start.0.shutdown(Shutdown::Both);
        }
    }
}

/// The thread that hears the later starts, and what stops it.
#[derive(Debug)]
struct Hears {
    stop: UnixStream,
    thread: JoinHandle<()>,
}

/// The name, held until dropped.
pub(super) struct Held {
    names: Names,
    asked: Arc<Asked>,
    hears: Option<Hears>,
    /// Closed, and so unlocked, after the files are removed.
    lock: Option<File>,
}

impl std::fmt::Debug for Held {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Held").finish_non_exhaustive()
    }
}

impl Held {
    /// See [`Instance::ending`].
    pub(super) fn ending(&self) {
        self.asked.end();
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        // A start that asks while the name goes must not take this
        // instance for hung.
        self.ending();
        if let Some(Hears { stop, thread }) = self.hears.take() {
            drop(stop);
            let _ = thread.join();
        }
        // While the lock is held: they are still this instance's.
        remove(&self.names.socket);
        remove(&self.names.lock);
        drop(self.lock.take());
        self.asked.close();
    }
}

fn remove(path: &Path) {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            warn!(kind = ?error.kind(), "an instance file was not removed");
        }
        _ => {}
    }
}

/// The 64-bit FNV-1a digest of `name`.
fn digest(name: &str) -> u64 {
    name.bytes().fold(0xcbf2_9ce4_8422_2325, |digest, byte| {
        (digest ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

#[cfg(test)]
mod tests;

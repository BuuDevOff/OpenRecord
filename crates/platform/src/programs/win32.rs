//! The watch on Windows. Every Win32 call of it is here, and this is its
//! only module that may use `unsafe`; each block states why it is sound.
//!
//! Sources:
//! - `SetWinEventHook`, out-of-context hooks and their thread:
//!   <https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwineventhook>
//! - `GetWindowTextW`, which reads the title of another process's window
//!   without asking that process:
//!   <https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getwindowtextw>
//! - `CreateToolhelp32Snapshot` and `Process32NextW`:
//!   <https://learn.microsoft.com/en-us/windows/win32/toolhelp/taking-a-snapshot-and-viewing-processes>

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::mem::size_of;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use ::windows::core::BOOL;
use ::windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WPARAM};
use ::windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use ::windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use ::windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
use ::windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use ::windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, EnumWindows, GetAncestor, GetForegroundWindow, GetWindowLongW,
    GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
    MsgWaitForMultipleObjectsEx, PeekMessageW, PostThreadMessageW, CHILDID_SELF,
    EVENT_OBJECT_DESTROY, EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_SHOW, EVENT_SYSTEM_FOREGROUND,
    GA_ROOT, GWL_EXSTYLE, MSG, MWMO_INPUTAVAILABLE, OBJID_WINDOW, PM_NOREMOVE, PM_REMOVE,
    QS_ALLINPUT, WINEVENT_OUTOFCONTEXT, WM_QUIT, WM_USER, WS_EX_TOOLWINDOW,
};
use openrecord_application::ports::programs::{
    FrontWindow, ProgramsSeen, ProgramsTold, ProgramsWanted, ProgramsWatched,
};
use openrecord_domain::automation::program_key;
use tracing::warn;

use super::LIST_EVERY;

/// The least time between two lists of the processes: opening one program
/// can show many windows.
const LIST_AT_MOST: Duration = Duration::from_secs(1);

/// How long after a window came or went the processes are listed: a program
/// ends a moment after its window.
const SETTLE: Duration = Duration::from_millis(300);

/// How long no window may be in front before that is told: there is none for
/// a moment between two.
const NOTHING_IN_FRONT: Duration = Duration::from_millis(300);

/// The longest title read, in UTF-16 units.
const LONGEST_TITLE: usize = 512;

/// What the hooks told this thread.
#[derive(Debug, Clone, Copy, Default)]
struct Noted {
    front: bool,
    title: bool,
    windows: bool,
}

thread_local! {
    static NOTED: Cell<Noted> = const {
        Cell::new(Noted { front: false, title: false, windows: false })
    };
}

/// The out-of-context procedure of the hooks, called inside [`pump`].
unsafe extern "system" fn on_event(
    _hook: HWINEVENTHOOK,
    event: u32,
    window: HWND,
    object: i32,
    child: i32,
    _thread: u32,
    _time: u32,
) {
    if window.is_invalid() || object != OBJID_WINDOW.0 || child != CHILDID_SELF.cast_signed() {
        return;
    }
    let mut noted = NOTED.get();
    match event {
        EVENT_SYSTEM_FOREGROUND => noted.front = true,
        EVENT_OBJECT_NAMECHANGE => {
            // SAFETY: takes no argument.
            noted.title |= window == unsafe { GetForegroundWindow() };
        }
        // The window of a program that ends is no more: it has no root.
        EVENT_OBJECT_DESTROY => noted.windows = true,
        _ => {
            // SAFETY: accepts any handle; null for one that is gone.
            noted.windows |= unsafe { GetAncestor(window, GA_ROOT) } == window;
        }
    }
    NOTED.set(noted);
}

/// One hook, removed on drop, on the thread that made it.
struct Hook(HWINEVENTHOOK);

impl Hook {
    fn on(event: u32) -> Option<Self> {
        // SAFETY: an out-of-context hook with a procedure of this module,
        // which is never unloaded, for every process and thread.
        let hook = unsafe {
            SetWinEventHook(
                event,
                event,
                None,
                Some(on_event),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        };
        if hook.is_invalid() {
            warn!(event, "the programs are seen late: no window event");
            return None;
        }
        Some(Self(hook))
    }
}

impl Drop for Hook {
    fn drop(&mut self) {
        // SAFETY: a hook of this thread that is still set.
        let _ = unsafe { UnhookWinEvent(self.0) };
    }
}

/// Run what waits on this thread. Returns `false` once it has to end.
fn pump() -> bool {
    let mut message = MSG::default();
    loop {
        // SAFETY: `message` is a valid MSG to write to.
        if !unsafe { PeekMessageW(&raw mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
            return true;
        }
        if message.message == WM_QUIT {
            return false;
        }
        // SAFETY: a message just taken from this thread's queue.
        unsafe { DispatchMessageW(&raw const message) };
    }
}

/// Wait for a message, at most until `until`.
fn wait(until: Option<Instant>) {
    let milliseconds = until.map_or(u32::MAX, |until| {
        let left = until.saturating_duration_since(Instant::now());
        // Rounded up, so that it never comes back just before.
        u32::try_from(left.as_millis() + 1).unwrap_or(u32::MAX - 1)
    });
    // SAFETY: no handle is given; it waits for this thread's queue.
    unsafe {
        MsgWaitForMultipleObjectsEx(None, milliseconds, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
    }
}

/// The processes that run, by number, named as rules name them.
fn processes() -> Option<HashMap<u32, String>> {
    // SAFETY: no pointer; the handle is closed below.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }.ok()?;
    let mut entry = PROCESSENTRY32W {
        dwSize: u32::try_from(size_of::<PROCESSENTRY32W>()).unwrap_or(u32::MAX),
        ..PROCESSENTRY32W::default()
    };
    let mut found = HashMap::new();
    // SAFETY: a snapshot of processes and an entry whose size is set.
    let mut more = unsafe { Process32FirstW(snapshot, &raw mut entry) }.is_ok();
    while more {
        let name = &entry.szExeFile;
        let end = name
            .iter()
            .position(|unit| *unit == 0)
            .unwrap_or(name.len());
        let name = String::from_utf16_lossy(&name[..end]);
        found.insert(entry.th32ProcessID, program_key(&name));
        // SAFETY: as above.
        more = unsafe { Process32NextW(snapshot, &raw mut entry) }.is_ok();
    }
    // SAFETY: the handle made above, closed once.
    let _ = unsafe { CloseHandle(snapshot) };
    Some(found)
}

fn title_of(window: HWND) -> String {
    let mut text = [0_u16; LONGEST_TITLE];
    // SAFETY: a buffer of this function, whose length the binding gives.
    let length = unsafe { GetWindowTextW(window, &mut text) };
    String::from_utf16_lossy(&text[..usize::try_from(length).unwrap_or(0).min(text.len())])
}

fn process_of(window: HWND) -> u32 {
    let mut process = 0;
    // SAFETY: accepts any handle; `process` is written when it is a window.
    unsafe { GetWindowThreadProcessId(window, Some(&raw mut process)) };
    process
}

/// What is known of the program of a process.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Named {
    /// Its name, as rules name it.
    Is(String),
    /// It was not among the processes just listed.
    Unknown,
    /// It is not in the last list, and no list is taken before then.
    Later(Instant),
}

/// The names of the processes as last listed, and the program of the window
/// in front: a title that changes, or windows that come in front one after
/// another, do not list the processes each time (ADR-0466).
#[derive(Debug, Default)]
struct Names {
    listed: Option<Instant>,
    known: HashMap<u32, String>,
    /// The process of the window last in front, and its program.
    front: Option<(u32, String)>,
}

impl Names {
    /// Keep the processes just listed.
    fn keep(&mut self, names: HashMap<u32, String>, now: Instant) {
        self.known = names;
        self.listed = Some(now);
    }

    /// The program of `process`, whose window is in front; `came` when it
    /// may be another window than at the last call, and not only a title
    /// that changed. The processes are listed with `list` when the last
    /// list is [`LIST_AT_MOST`] old.
    fn of(
        &mut self,
        process: u32,
        came: bool,
        now: Instant,
        list: impl FnOnce() -> Option<HashMap<u32, String>>,
    ) -> Named {
        let same = self
            .front
            .as_ref()
            .filter(|(of, _)| !came && *of == process);
        if let Some((_, program)) = same {
            return Named::Is(program.clone());
        }
        let recent = self
            .listed
            .filter(|at| now.saturating_duration_since(*at) < LIST_AT_MOST);
        if recent.is_none() {
            let Some(names) = list() else {
                return Named::Unknown;
            };
            self.keep(names, now);
        }
        match (self.known.get(&process), recent) {
            (Some(program), _) => {
                self.front = Some((process, program.clone()));
                Named::Is(program.clone())
            }
            (None, Some(listed)) => Named::Later(listed + LIST_AT_MOST),
            (None, None) => Named::Unknown,
        }
    }
}

/// What is in front.
enum Front {
    Window(FrontWindow),
    /// No window, or one of a process that is not listed.
    Nothing,
    /// A window whose program is known at this time at the earliest.
    Later(Instant),
}

/// The window in front, if there is one; `came` as for [`Names::of`].
fn front(wanted: &ProgramsWanted, names: &mut Names, came: bool, now: Instant) -> Front {
    // SAFETY: takes no argument.
    let window = unsafe { GetForegroundWindow() };
    if window.is_invalid() {
        return Front::Nothing;
    }
    let program = match names.of(process_of(window), came, now, processes) {
        Named::Is(program) => program,
        Named::Unknown => return Front::Nothing,
        Named::Later(at) => return Front::Later(at),
    };
    let title = if wanted.titles {
        title_of(window)
    } else {
        String::new()
    };
    Front::Window(FrontWindow { program, title })
}

/// Whether each of `wanted` is among `processes`.
fn running(wanted: &BTreeSet<String>, processes: &HashMap<u32, String>) -> BTreeMap<String, bool> {
    let running: BTreeSet<&String> = processes.values().collect();
    let runs = |program: &String| (program.clone(), running.contains(program));
    wanted.iter().map(runs).collect()
}

/// Ends the thread of a watch.
struct Watched {
    thread: u32,
}

impl ProgramsWatched for Watched {}

impl Drop for Watched {
    fn drop(&mut self) {
        // SAFETY: a message without a pointer to a thread that has a queue;
        // refused when it is gone.
        let _ = unsafe { PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0)) };
    }
}

/// Watch what is `wanted` on a thread of its own.
pub(super) fn watch(
    wanted: ProgramsWanted,
    told: ProgramsTold,
) -> Option<Box<dyn ProgramsWatched>> {
    let (ready, started) = mpsc::sync_channel(1);
    let spawned = std::thread::Builder::new()
        .name("openrecord-programs".to_owned())
        .spawn(move || {
            let mut message = MSG::default();
            // SAFETY: `message` is valid to write to. The call gives this
            // thread its queue, so that the end posted to it is kept.
            unsafe {
                let _ = PeekMessageW(&raw mut message, None, WM_USER, WM_USER, PM_NOREMOVE);
            }
            // SAFETY: no argument, cannot fail.
            let _ = ready.send(unsafe { GetCurrentThreadId() });
            run(&wanted, &told);
        });
    if let Err(error) = spawned {
        warn!(%error, "the programs are not watched: no thread");
        return None;
    }
    let thread = started.recv().ok()?;
    Some(Box::new(Watched { thread }))
}

/// The thread of a watch.
fn run(wanted: &ProgramsWanted, told: &ProgramsTold) {
    let events = [
        (wanted.front, EVENT_SYSTEM_FOREGROUND),
        (wanted.front && wanted.titles, EVENT_OBJECT_NAMECHANGE),
        (!wanted.running.is_empty(), EVENT_OBJECT_SHOW),
        (!wanted.running.is_empty(), EVENT_OBJECT_DESTROY),
    ];
    let _hooks: Vec<Hook> = events
        .into_iter()
        .filter(|(asked, _)| *asked)
        .filter_map(|(_, event)| Hook::on(event))
        .collect();
    let mut seen: Option<ProgramsSeen> = None;
    let mut names = Names::default();
    let mut schedule = Schedule::new(!wanted.running.is_empty(), Instant::now());
    NOTED.set(Noted {
        front: wanted.front,
        ..Noted::default()
    });
    loop {
        let noted = NOTED.take();
        let now = Instant::now();
        let mut next = seen.clone().unwrap_or_default();
        if noted.windows {
            schedule.windows_changed(now);
        }
        let due = |at: Option<Instant>| at.is_some_and(|at| at <= now);
        if noted.front || noted.title || due(schedule.front_again) || due(schedule.name_again) {
            let again = schedule.front_again.take().is_some();
            let came = noted.front || again || schedule.name_again.take().is_some();
            match front(wanted, &mut names, came, now) {
                Front::Window(front) => next.front = Some(front),
                // What was in front is told until this one has a name.
                Front::Later(at) => schedule.name_again = Some(at),
                Front::Nothing if again || next.front.is_none() => next.front = None,
                Front::Nothing => schedule.front_again = Some(now + NOTHING_IN_FRONT),
            }
            // A list taken for it counts for the list of the programs.
            schedule.listed = schedule.listed.max(names.listed);
        }
        if schedule.lists_at(now) {
            if let Some(processes) = processes() {
                next.running = running(&wanted.running, &processes);
                names.keep(processes, now);
            }
        }
        if seen.as_ref() != Some(&next) {
            told(next.clone());
            seen = Some(next);
        }
        wait(schedule.next());
        if !pump() {
            return;
        }
    }
}

/// When the processes are listed, and when the window in front is looked at
/// again.
#[derive(Debug)]
struct Schedule {
    list: Option<Instant>,
    /// When they were last listed, for the programs or for the window in
    /// front.
    listed: Option<Instant>,
    front_again: Option<Instant>,
    /// When the window in front, whose program was not in the last list, is
    /// looked at again.
    name_again: Option<Instant>,
}

impl Schedule {
    fn new(lists: bool, now: Instant) -> Self {
        Self {
            list: lists.then_some(now),
            listed: None,
            front_again: None,
            name_again: None,
        }
    }

    /// A window came or went: list soon, but not too often.
    fn windows_changed(&mut self, now: Instant) {
        let least = self.listed.map_or(now, |listed| listed + LIST_AT_MOST);
        self.list = self.list.map(|at| at.min((now + SETTLE).max(least)));
    }

    /// Whether to list now; the next list is then set. A list that is due
    /// less than [`LIST_AT_MOST`] after the last one is put off until then.
    fn lists_at(&mut self, now: Instant) -> bool {
        if self.list.is_none_or(|at| at > now) {
            return false;
        }
        let least = self.listed.map_or(now, |listed| listed + LIST_AT_MOST);
        if least > now {
            self.list = Some(least);
            return false;
        }
        self.listed = Some(now);
        self.list = Some(now + LIST_EVERY);
        true
    }

    fn next(&self) -> Option<Instant> {
        let all = [self.list, self.front_again, self.name_again];
        all.into_iter().flatten().min()
    }
}

/// Add the process of a window a user would call open.
unsafe extern "system" fn add_open(window: HWND, open: LPARAM) -> BOOL {
    // SAFETY: the calls take any handle; `cloaked` is as large as asked.
    let is_open = unsafe {
        let mut cloaked = 0_u32;
        let asked = DwmGetWindowAttribute(
            window,
            DWMWA_CLOAKED,
            (&raw mut cloaked).cast(),
            u32::try_from(size_of::<u32>()).unwrap_or(4),
        );
        IsWindowVisible(window).as_bool()
            && GetWindowTextLengthW(window) > 0
            && GetWindowLongW(window, GWL_EXSTYLE).cast_unsigned() & WS_EX_TOOLWINDOW.0 == 0
            && (asked.is_err() || cloaked == 0)
    };
    if is_open {
        // SAFETY: the set `open_programs` gave, alive for the enumeration,
        // which calls this one window after another on its own thread.
        let open = unsafe { &mut *(open.0 as *mut BTreeSet<u32>) };
        open.insert(process_of(window));
    }
    true.into()
}

/// The programs with a window open, but this one.
pub(super) fn open_programs() -> Vec<String> {
    let mut open: BTreeSet<u32> = BTreeSet::new();
    // SAFETY: `open` outlives the call, which only passes it to `add_open`.
    let _ = unsafe { EnumWindows(Some(add_open), LPARAM(&raw mut open as isize)) };
    // SAFETY: no argument, cannot fail.
    open.remove(&unsafe { GetCurrentProcessId() });
    let names = processes().unwrap_or_default();
    let shown: BTreeSet<&String> = open.iter().filter_map(|id| names.get(id)).collect();
    shown.into_iter().cloned().collect()
}

#[cfg(test)]
mod tests {
    use std::os::windows::process::CommandExt as _;
    use std::sync::{Arc, Mutex};

    use super::*;

    #[test]
    fn many_windows_make_few_lists() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut schedule = Schedule::new(true, start);
        assert!(schedule.lists_at(start));
        assert_eq!(schedule.next(), Some(start + LIST_EVERY));
        for ms in 10..20 {
            schedule.windows_changed(at(ms));
        }
        assert!(!schedule.lists_at(at(999)));
        assert!(schedule.lists_at(at(1000)));
        schedule.windows_changed(at(3000));
        assert_eq!(schedule.next(), Some(at(3300)));
        let mut none = Schedule::new(false, start);
        none.windows_changed(at(1));
        assert_eq!(none.next(), None);
    }

    #[test]
    fn a_title_that_changes_often_lists_the_processes_once() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let lists = Cell::new(0_u32);
        let list = || {
            lists.set(lists.get() + 1);
            Some(HashMap::from([(7, "game".to_owned())]))
        };
        let game = Named::Is("game".to_owned());
        let mut names = Names::default();
        // It comes in front, then writes its title at each picture.
        assert_eq!(names.of(7, true, start, list), game);
        for ms in (16..10_000).step_by(16) {
            assert_eq!(names.of(7, false, at(ms), list), game);
        }
        assert_eq!(lists.get(), 1);
    }

    #[test]
    fn windows_that_come_in_front_list_the_processes_once_a_second_at_most() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let lists = Cell::new(0_u32);
        let list = || {
            lists.set(lists.get() + 1);
            Some(HashMap::from([
                (7, "game".to_owned()),
                (8, "chat".to_owned()),
            ]))
        };
        let mut names = Names::default();
        for ms in (0..3_000).step_by(50) {
            let process = 7 + u32::from(ms % 100 == 0);
            assert!(matches!(
                names.of(process, true, at(ms), list),
                Named::Is(_)
            ));
        }
        assert_eq!(lists.get(), 3);
        // A program just started is not in the last list: it is looked at
        // again once a second has passed, and is unknown if still not there.
        assert_eq!(names.of(9, true, at(2_990), list), Named::Later(at(3_000)));
        assert_eq!(lists.get(), 3);
        assert_eq!(names.of(9, true, at(3_000), list), Named::Unknown);
        assert_eq!(lists.get(), 4);
    }

    #[test]
    fn a_list_for_the_window_in_front_puts_off_the_one_of_the_programs() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut schedule = Schedule::new(true, start);
        assert!(schedule.lists_at(start));
        schedule.windows_changed(at(2_000));
        assert_eq!(schedule.next(), Some(at(2_300)));
        schedule.listed = Some(at(2_200));
        assert!(!schedule.lists_at(at(2_300)));
        assert_eq!(schedule.next(), Some(at(3_200)));
        assert!(schedule.lists_at(at(3_200)));
    }

    #[test]
    fn this_test_runs_and_another_name_does_not() {
        let mine = std::env::current_exe().unwrap();
        let mine = program_key(&mine.to_string_lossy());
        let wanted = BTreeSet::from([mine.clone(), "no-such-program-here".to_owned()]);
        let running = running(&wanted, &processes().unwrap());
        assert!(running[&mine]);
        assert!(!running["no-such-program-here"]);
    }

    #[test]
    fn a_program_that_starts_and_ends_is_seen() {
        // Named as no other program is, without a window.
        let folder = std::env::temp_dir().join(format!("or-programs-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let name = format!("or-probe-{}", std::process::id());
        let program = folder.join(format!("{name}.exe"));
        let system = std::env::var_os("SystemRoot").unwrap();
        let ping = std::path::Path::new(&system)
            .join("System32")
            .join("PING.EXE");
        std::fs::copy(ping, &program).unwrap();

        let seen: Arc<Mutex<Vec<bool>>> = Arc::default();
        let told = Arc::clone(&seen);
        let asked = name.clone();
        let watch = watch(
            ProgramsWanted {
                running: BTreeSet::from([name]),
                ..ProgramsWanted::default()
            },
            Arc::new(move |now| told.lock().unwrap().push(now.running[&asked])),
        )
        .unwrap();
        let until = |count: usize| {
            let started = Instant::now();
            while seen.lock().unwrap().len() < count {
                assert!(started.elapsed() < LIST_EVERY * 3, "not seen");
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        until(1);
        let mut child = std::process::Command::new(&program)
            .args(["-n", "60", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            // CREATE_NO_WINDOW: nothing shows on the screen of who tests.
            .creation_flags(0x0800_0000)
            .spawn()
            .unwrap();
        until(2);
        child.kill().unwrap();
        child.wait().unwrap();
        until(3);
        drop(watch);
        assert_eq!(*seen.lock().unwrap(), [false, true, false]);
        let _ = std::fs::remove_dir_all(folder);
    }
}

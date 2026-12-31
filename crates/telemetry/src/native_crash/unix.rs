//! The handlers on Linux and macOS: one for the signals that end a
//! process after a fault.
//!
//! It runs on the alternate stack of the thread, where it has one, so a
//! stack overflow is written too: the standard library gives one to the
//! threads it starts, and [`install`] to the thread that calls it. It
//! uses the system's calls a signal handler may use (`open`, `write`,
//! `clock_gettime`), a buffer made by [`install`] and the list of modules
//! read then. What may not be called from a handler (`dladdr`, for a
//! module the list does not have) comes after the file was written once.
//! Then the handler that was there before is put back and the signal
//! comes again: the standard library's message of a stack overflow and
//! the default end are as they were.
//!
//! Only the faulting address is named, not the callers: nothing walks a
//! stack safely inside a signal handler.

use std::ffi::{c_int, c_void, CStr};
use std::os::unix::ffi::OsStrExt as _;
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

use openrecord_application::services::breadcrumbs;

use super::{name_parts, render, stamp_digits, Cause, Facts, Module, Place, Text, MAX_NAME};

const SIGNALS: [(c_int, &str); 5] = [
    (libc::SIGSEGV, "SIGSEGV"),
    (libc::SIGBUS, "SIGBUS"),
    (libc::SIGILL, "SIGILL"),
    (libc::SIGFPE, "SIGFPE"),
    (libc::SIGABRT, "SIGABRT"),
];

/// The alternate stack given to the thread that installs the handlers.
const STACK_BYTES: usize = 64 * 1024;

/// What the handler works with, made by [`install`] and never freed.
struct State {
    header: String,
    /// The path of the file, NUL at its end, with twenty digits to set.
    path: Vec<u8>,
    digits_at: usize,
    text: Text<4096>,
    thread: Text<MAX_NAME>,
    /// What handled each of the [`SIGNALS`] before.
    before: [libc::sigaction; 5],
}

static ENTERED: AtomicBool = AtomicBool::new(false);
static STATE: AtomicPtr<State> = AtomicPtr::new(null_mut());
/// The modules loaded when the list was last read: a leaked `Vec<Module>`.
static MODULES: AtomicPtr<Vec<Module>> = AtomicPtr::new(null_mut());

pub(super) fn install(folder: &Path, header: String, pid: u32) -> bool {
    if !STATE.load(Ordering::SeqCst).is_null() {
        return false;
    }
    let (before, after) = name_parts(pid);
    let mut path = folder.as_os_str().as_bytes().to_vec();
    path.push(b'/');
    path.extend(before.bytes());
    let digits_at = path.len();
    path.extend([b'0'; 20]);
    path.extend(after.bytes());
    path.push(0);
    // SAFETY: `sigaction` is plain numbers; all zero is a value of it.
    let unset: libc::sigaction = unsafe { std::mem::zeroed() };
    let state = Box::leak(Box::new(State {
        header,
        path,
        digits_at,
        text: Text::new(),
        thread: Text::new(),
        before: [unset; 5],
    }));
    refresh_modules();
    // SAFETY: the stack is leaked, so it outlives the thread; the handler
    // is an `extern "C"` function that lives as long as the program, and
    // the state it reads is stored before any signal is taken.
    unsafe {
        let mut current: libc::stack_t = std::mem::zeroed();
        if libc::sigaltstack(null(), &raw mut current) == 0
            && current.ss_flags & libc::SS_DISABLE != 0
        {
            let stack = Box::leak(vec![0_u8; STACK_BYTES].into_boxed_slice());
            let own = libc::stack_t {
                ss_sp: stack.as_mut_ptr().cast(),
                ss_flags: 0,
                ss_size: STACK_BYTES,
            };
            libc::sigaltstack(&raw const own, null_mut());
        }
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = handle as *const () as usize;
        action.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK;
        libc::sigemptyset(&raw mut action.sa_mask);
        let state_at: *mut State = state;
        STATE.store(state_at, Ordering::SeqCst);
        for (at, (signal, _)) in SIGNALS.iter().enumerate() {
            libc::sigaction(*signal, &raw const action, &raw mut (*state_at).before[at]);
        }
    }
    true
}

pub(super) fn refresh_modules() {
    let modules = Box::into_raw(Box::new(loaded()));
    let old = MODULES.swap(modules, Ordering::SeqCst);
    // A handler that began reads the old list: it is then left alone.
    if !old.is_null() && !ENTERED.load(Ordering::SeqCst) {
        // SAFETY: `old` came from `Box::into_raw` above, and no handler
        // holds it: a handler sets `ENTERED` before it loads the list.
        drop(unsafe { Box::from_raw(old) });
    }
}

/// The modules the loader lists now.
#[cfg(target_os = "linux")]
fn loaded() -> Vec<Module> {
    unsafe extern "C" fn each(
        info: *mut libc::dl_phdr_info,
        _: libc::size_t,
        list: *mut c_void,
    ) -> c_int {
        // SAFETY: the loader gives a valid entry, and `list` is the
        // vector `loaded` passed.
        unsafe {
            let info = &*info;
            let list = &mut *list.cast::<Vec<Module>>();
            let mut end = 0_u64;
            for at in 0..usize::from(info.dlpi_phnum) {
                let part = &*info.dlpi_phdr.add(at);
                if part.p_type == libc::PT_LOAD {
                    end = end.max(part.p_vaddr as u64 + part.p_memsz as u64);
                }
            }
            let name = if info.dlpi_name.is_null() {
                &[][..]
            } else {
                CStr::from_ptr(info.dlpi_name).to_bytes()
            };
            let own = std::env::current_exe().ok();
            let own = own.as_deref().map(|path| path.as_os_str().as_bytes());
            // The program itself comes first, without a name.
            let name = if name.is_empty() && list.is_empty() {
                own.unwrap_or(b"(program)")
            } else {
                name
            };
            list.push(Module::new(
                info.dlpi_addr as u64,
                end,
                name.iter().copied(),
            ));
        }
        0
    }
    let mut list: Vec<Module> = Vec::new();
    // SAFETY: `each` is called with `list` before this returns.
    unsafe { libc::dl_iterate_phdr(Some(each), (&raw mut list).cast()) };
    list
}

/// Elsewhere the handler asks for the one module it needs.
#[cfg(not(target_os = "linux"))]
fn loaded() -> Vec<Module> {
    Vec::new()
}

/// The address of the instruction that faulted, from the registers the
/// system saved.
#[allow(clippy::cast_sign_loss, clippy::unnecessary_cast)]
unsafe fn faulting_instruction(saved: *mut c_void) -> u64 {
    let saved: *mut libc::ucontext_t = saved.cast();
    if saved.is_null() {
        return 0;
    }
    // SAFETY: the system gives a handler with `SA_SIGINFO` the saved
    // registers of the thread.
    unsafe {
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        return (*saved).uc_mcontext.gregs[libc::REG_RIP as usize] as u64;
        #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
        return (*saved).uc_mcontext.pc as u64;
        #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
        return (*(*saved).uc_mcontext).__ss.__rip as u64;
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        return (*(*saved).uc_mcontext).__ss.__pc as u64;
        #[allow(unreachable_code)]
        0
    }
}

fn now_ms() -> u64 {
    let mut now = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: writes the one structure given.
    unsafe { libc::clock_gettime(libc::CLOCK_REALTIME, &raw mut now) };
    let (seconds, nanos) = (
        u64::try_from(now.tv_sec).unwrap_or(0),
        u64::try_from(now.tv_nsec).unwrap_or(0),
    );
    seconds * 1000 + nanos / 1_000_000
}

unsafe extern "C" fn handle(signal: c_int, info: *mut libc::siginfo_t, saved: *mut c_void) {
    let state = STATE.load(Ordering::SeqCst);
    let known = SIGNALS.iter().position(|(known, _)| *known == signal);
    let (Some(at), false) = (known, state.is_null()) else {
        // SAFETY: back to the default end of this signal.
        unsafe { libc::signal(signal, libc::SIG_DFL) };
        return;
    };
    // SAFETY: the state is leaked; only the first handler to come writes
    // into it, and it is alone: `ENTERED` keeps the others out.
    unsafe {
        if !ENTERED.swap(true, Ordering::SeqCst) {
            write(&mut *state, signal, SIGNALS[at].1, info, saved);
        }
        // What was there before takes the signal when it comes again: at
        // once for a fault, since the instruction runs again. One that
        // was sent, or an abort, is sent again.
        libc::sigaction(signal, &raw const (*state).before[at], null_mut());
        let sent = !info.is_null() && (*info).si_code <= 0;
        if sent || signal == libc::SIGABRT {
            libc::raise(signal);
        }
    }
}

/// Write the crash log twice over, each time whole: with what the list
/// of modules knows, then with what the loader and the thread are asked.
unsafe fn write(
    state: &mut State,
    signal: c_int,
    name: &'static str,
    info: *mut libc::siginfo_t,
    saved: *mut c_void,
) {
    let unix_ms = now_ms();
    let digits = stamp_digits(unix_ms);
    state.path[state.digits_at..state.digits_at + 20].copy_from_slice(&digits);
    let modules = MODULES.load(Ordering::SeqCst);
    // SAFETY: a list once stored is not freed after `ENTERED` was set.
    let modules: &[Module] = if modules.is_null() {
        &[]
    } else {
        unsafe { &*modules }
    };
    let memory = matches!(signal, libc::SIGSEGV | libc::SIGBUS) && !info.is_null();
    // SAFETY: the system gives the fault's address with these signals.
    let access = memory.then(|| ("fault", unsafe { (*info).si_addr() } as usize as u64));
    let cause = Cause {
        family: "signal",
        code: signal.unsigned_abs(),
        name,
        access,
    };
    let doing = breadcrumbs::last();
    // SAFETY: `saved` is what the system gave the handler.
    let mut frames = [Place::find(unsafe { faulting_instruction(saved) }, modules)];
    // SAFETY: the path ends with a NUL.
    let file = unsafe {
        libc::open(
            state.path.as_ptr().cast(),
            libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC | libc::O_CLOEXEC,
            0o600 as c_int,
        )
    };
    if file < 0 {
        return;
    }
    for step in 0..2 {
        if step == 1 {
            ask_the_loader(&mut frames[0]);
            name_thread(&mut state.thread);
        }
        let facts = Facts {
            header: &state.header,
            unix_ms,
            doing,
            thread: state.thread.as_str(),
            cause,
            frames: &frames,
        };
        render(&mut state.text, &facts);
        // SAFETY: `file` is open for writing.
        unsafe { put(file, state.text.as_bytes()) };
    }
    // SAFETY: `file` is open and closed once.
    unsafe { libc::close(file) };
}

/// Replace what `file` holds with `bytes`, and have the disk take it.
unsafe fn put(file: c_int, bytes: &[u8]) {
    // SAFETY: the buffer is as long as said; the descriptor is the
    // caller's.
    unsafe {
        libc::lseek(file, 0, libc::SEEK_SET);
        let mut done = 0;
        while done < bytes.len() {
            let wrote = libc::write(file, bytes[done..].as_ptr().cast(), bytes.len() - done);
            let Ok(wrote) = usize::try_from(wrote) else {
                break;
            };
            if wrote == 0 {
                break;
            }
            done += wrote;
        }
        libc::ftruncate(file, libc::off_t::try_from(done).unwrap_or(0));
        libc::fsync(file);
    }
}

/// Name the module of `place` when the list did not have it.
fn ask_the_loader(place: &mut Place) {
    if place.is_known() || place.address() == 0 {
        return;
    }
    // SAFETY: `Dl_info` is plain pointers; `dladdr` fills it and the text
    // it points at belongs to the loader.
    unsafe {
        let mut found: libc::Dl_info = std::mem::zeroed();
        if libc::dladdr(place.address() as *const c_void, &raw mut found) == 0
            || found.dli_fname.is_null()
        {
            return;
        }
        let name = CStr::from_ptr(found.dli_fname).to_bytes();
        place.set_module(Module::new(
            found.dli_fbase as usize as u64,
            u64::MAX,
            name.iter().copied(),
        ));
    }
}

/// The name of this thread, the one that faulted, in `name`.
fn name_thread(name: &mut Text<MAX_NAME>) {
    name.clear();
    let mut given = [0_u8; 64];
    // SAFETY: the buffer is longer than the sixteen bytes Linux writes,
    // and as long as macOS is told.
    unsafe {
        #[cfg(target_os = "linux")]
        libc::prctl(libc::PR_GET_NAME, given.as_mut_ptr());
        #[cfg(target_os = "macos")]
        libc::pthread_getname_np(libc::pthread_self(), given.as_mut_ptr().cast(), given.len());
    }
    for byte in given.iter().take_while(|byte| **byte != 0).take(MAX_NAME) {
        name.push_plain(*byte);
    }
}

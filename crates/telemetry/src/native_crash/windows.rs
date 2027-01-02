//! The handlers on Windows.
//!
//! Two callbacks see the crash on the thread that crashed: the filter of
//! unhandled exceptions, and a vectored handler for the one fatal code
//! that never reaches the filter, the heap corruption. Neither writes
//! anything itself: the thread may have no stack left, or hold the lock of
//! the heap. It hands the exception to a thread that waits for this since
//! [`install`], waits for it [`WAIT_MS`] at most, and lets Windows go on.
//!
//! A fail fast (`abort`, a failed allocation of Rust, a check of the C
//! runtime) calls no handler at all: only the run file tells of it.

use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt as _;
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering};

use openrecord_application::services::breadcrumbs;
use windows_sys::Win32::Foundation::{
    CloseHandle, LocalFree, FILETIME, GENERIC_WRITE, HANDLE, HMODULE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FlushFileBuffers, SetEndOfFile, SetFilePointerEx, WriteFile, CREATE_ALWAYS,
    FILE_ATTRIBUTE_NORMAL, FILE_BEGIN, FILE_SHARE_READ,
};
use windows_sys::Win32::System::Diagnostics::Debug::{
    AddVectoredExceptionHandler, ReadProcessMemory, SetUnhandledExceptionFilter, CONTEXT,
    EXCEPTION_POINTERS, EXCEPTION_RECORD, LPTOP_LEVEL_EXCEPTION_FILTER,
};
use windows_sys::Win32::System::LibraryLoader::{
    GetModuleFileNameW, GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
    GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
};
use windows_sys::Win32::System::ProcessStatus::{
    K32EnumProcessModules, K32GetModuleInformation, MODULEINFO,
};
use windows_sys::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime;
use windows_sys::Win32::System::Threading::{
    CreateEventW, GetCurrentProcess, GetCurrentThreadId, GetThreadDescription, OpenThread,
    SetEvent, WaitForSingleObject, INFINITE, THREAD_QUERY_LIMITED_INFORMATION,
};

use super::{
    exception_name, name_parts, render, stamp_digits, Cause, Facts, Module, Place, Text,
    MAX_FRAMES, MAX_NAME,
};

/// How long the crashed thread waits for the crash log.
const WAIT_MS: u32 = 5_000;

/// The heap found itself corrupted: Windows ends the process without the
/// filter of unhandled exceptions.
const HEAP_CORRUPTION: u32 = 0xC000_0374;

const ACCESS_VIOLATION: u32 = 0xC000_0005;
const IN_PAGE_ERROR: u32 = 0xC000_0006;

/// 100 ns steps between 1601 and 1970.
const EPOCH_GAP: u64 = 116_444_736_000_000_000;

/// What the writing thread works with, made by [`install`] and never
/// freed.
struct State {
    header: String,
    /// The path of the file, NUL at its end, with twenty digits to set.
    path: Vec<u16>,
    digits_at: usize,
    text: Text<8192>,
    frames: [Place; MAX_FRAMES],
    thread: Text<MAX_NAME>,
    /// A copy of the crashed thread's registers, unwound in place.
    context: CONTEXT,
}

static ENTERED: AtomicBool = AtomicBool::new(false);
static CRASH: AtomicPtr<EXCEPTION_POINTERS> = AtomicPtr::new(null_mut());
static CRASHED_THREAD: AtomicU32 = AtomicU32::new(0);
static REQUEST: AtomicPtr<c_void> = AtomicPtr::new(null_mut());
static DONE: AtomicPtr<c_void> = AtomicPtr::new(null_mut());
static PREVIOUS: AtomicPtr<c_void> = AtomicPtr::new(null_mut());
/// The modules loaded when the list was last read: a leaked `Vec<Module>`.
static MODULES: AtomicPtr<Vec<Module>> = AtomicPtr::new(null_mut());

/// A `usize` of the system as the `u64` the crash log counts in.
fn wide(value: usize) -> u64 {
    value as u64
}

pub(super) fn install(folder: &Path, header: String, pid: u32) -> bool {
    if !REQUEST.load(Ordering::SeqCst).is_null() {
        return false;
    }
    let (before, after) = name_parts(pid);
    let mut path: Vec<u16> = folder.as_os_str().encode_wide().collect();
    path.push(u16::from(b'\\'));
    path.extend(before.encode_utf16());
    let digits_at = path.len();
    path.extend([u16::from(b'0'); 20]);
    path.extend(after.encode_utf16());
    path.push(0);
    let state = Box::new(State {
        header,
        path,
        digits_at,
        text: Text::new(),
        frames: [Place::NOWHERE; MAX_FRAMES],
        thread: Text::new(),
        // SAFETY: `CONTEXT` is plain numbers; all zero is a value of it.
        context: unsafe { std::mem::zeroed() },
    });
    // SAFETY: no attributes, no name: two events of this process alone,
    // which reset themselves when a wait ends.
    let (request, done) = unsafe {
        (
            CreateEventW(null(), 0, 0, null()),
            CreateEventW(null(), 0, 0, null()),
        )
    };
    if request.is_null() || done.is_null() {
        return false;
    }
    refresh_modules();
    let state = std::ptr::from_mut::<State>(Box::leak(state)) as usize;
    let spawned = std::thread::Builder::new()
        .name("crash log".into())
        .stack_size(256 * 1024)
        // SAFETY: the state is leaked and this thread is the only one
        // that ever touches it.
        .spawn(move || unsafe { wait_for_a_crash(&mut *(state as *mut State)) });
    if spawned.is_err() {
        return false;
    }
    REQUEST.store(request, Ordering::SeqCst);
    DONE.store(done, Ordering::SeqCst);
    // SAFETY: both callbacks are `extern "system"` functions that live as
    // long as the program; the previous filter is kept and called.
    unsafe {
        let previous = SetUnhandledExceptionFilter(Some(unhandled));
        PREVIOUS.store(
            previous.map_or(null_mut(), |filter| filter as *mut c_void),
            Ordering::SeqCst,
        );
        AddVectoredExceptionHandler(1, Some(vectored));
    }
    true
}

pub(super) fn refresh_modules() {
    let mut handles: Vec<HMODULE> = vec![null_mut(); 1024];
    let mut needed = 0_u32;
    // SAFETY: the buffer is as long as said; the pseudo handle of this
    // process needs no closing.
    let listed = unsafe {
        K32EnumProcessModules(
            GetCurrentProcess(),
            handles.as_mut_ptr(),
            u32::try_from(size_of_val(&handles[..])).unwrap_or(0),
            &raw mut needed,
        )
    };
    if listed == 0 {
        return;
    }
    handles.truncate(needed as usize / size_of::<HMODULE>());
    let modules: Vec<Module> = handles.iter().filter_map(|module| named(*module)).collect();
    let old = MODULES.swap(Box::into_raw(Box::new(modules)), Ordering::SeqCst);
    // A handler that began reads the old list: it is then left alone.
    if !old.is_null() && !ENTERED.load(Ordering::SeqCst) {
        // SAFETY: `old` came from `Box::into_raw` above, and no handler
        // holds it: a handler sets `ENTERED` before it loads the list.
        drop(unsafe { Box::from_raw(old) });
    }
}

/// The file name and the extent of the loaded module `module`. Asks the
/// loader: in a handler, only once the essentials are written.
fn named(module: HMODULE) -> Option<Module> {
    let mut info = MODULEINFO {
        lpBaseOfDll: null_mut(),
        SizeOfImage: 0,
        EntryPoint: null_mut(),
    };
    let mut path = [0_u16; 512];
    // SAFETY: both buffers are as long as said.
    let len = unsafe {
        if K32GetModuleInformation(
            GetCurrentProcess(),
            module,
            &raw mut info,
            u32::try_from(size_of::<MODULEINFO>()).unwrap_or(0),
        ) == 0
        {
            return None;
        }
        GetModuleFileNameW(module, path.as_mut_ptr(), 512)
    };
    let path = path[..len as usize]
        .iter()
        .map(|unit| u8::try_from(*unit).unwrap_or(b'?'));
    Some(Module::new(
        wide(info.lpBaseOfDll as usize),
        u64::from(info.SizeOfImage),
        path,
    ))
}

unsafe extern "system" fn unhandled(crash: *const EXCEPTION_POINTERS) -> i32 {
    hand_over(crash);
    let previous = PREVIOUS.load(Ordering::SeqCst);
    if previous.is_null() {
        // EXCEPTION_CONTINUE_SEARCH: Windows ends the process as before.
        return 0;
    }
    // SAFETY: `previous` is the filter `SetUnhandledExceptionFilter` gave
    // back, stored as a pointer.
    let previous: LPTOP_LEVEL_EXCEPTION_FILTER = unsafe { std::mem::transmute(previous) };
    // SAFETY: called as Windows would have called it.
    previous.map_or(0, |filter| unsafe { filter(crash) })
}

unsafe extern "system" fn vectored(crash: *mut EXCEPTION_POINTERS) -> i32 {
    // SAFETY: Windows gives a valid exception to a vectored handler.
    let code = unsafe { (*(*crash).ExceptionRecord).ExceptionCode };
    // Every exception of the process comes here first, those that are
    // handled further too: only the one nothing else will see is taken.
    if code.cast_unsigned() == HEAP_CORRUPTION {
        hand_over(crash);
    }
    0
}

/// Give `crash` to the writing thread and wait for it. Only the first
/// crash is written: a fault of the writing itself goes straight on.
fn hand_over(crash: *const EXCEPTION_POINTERS) {
    if ENTERED.swap(true, Ordering::SeqCst) {
        return;
    }
    let (request, done) = (REQUEST.load(Ordering::SeqCst), DONE.load(Ordering::SeqCst));
    CRASH.store(crash.cast_mut(), Ordering::SeqCst);
    // SAFETY: the events were made by `install` and are never closed.
    unsafe {
        CRASHED_THREAD.store(GetCurrentThreadId(), Ordering::SeqCst);
        SetEvent(request);
        WaitForSingleObject(done, WAIT_MS);
    }
}

/// The writing thread: sleeps until a crash is handed over.
unsafe fn wait_for_a_crash(state: &mut State) {
    let (request, done) = (REQUEST.load(Ordering::SeqCst), DONE.load(Ordering::SeqCst));
    loop {
        // SAFETY: the events are never closed.
        unsafe { WaitForSingleObject(request, INFINITE) };
        let crash = CRASH.load(Ordering::SeqCst);
        if !crash.is_null() {
            // SAFETY: the crashed thread waits in `hand_over`, so what
            // Windows gave it is still there.
            unsafe { write(state, &*crash) };
        }
        // SAFETY: as above.
        unsafe { SetEvent(done) };
    }
}

/// The clock the start of a run is read from. The other one of Windows is up
/// to 16 ms behind it: a crash right after the start was then older than its
/// own run, which was told of a second time as one that did not close.
fn now_ms() -> u64 {
    let mut time = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    // SAFETY: writes the one structure given.
    unsafe { GetSystemTimePreciseAsFileTime(&raw mut time) };
    let ticks = (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
    ticks.saturating_sub(EPOCH_GAP) / 10_000
}

fn cause_of(record: &EXCEPTION_RECORD) -> Cause {
    let code = record.ExceptionCode.cast_unsigned();
    let access = (matches!(code, ACCESS_VIOLATION | IN_PAGE_ERROR) && record.NumberParameters >= 2)
        .then(|| {
            let done = match record.ExceptionInformation[0] {
                0 => "read",
                1 => "write",
                8 => "execution",
                _ => "access",
            };
            (done, wide(record.ExceptionInformation[1]))
        });
    Cause {
        family: "exception",
        code,
        name: exception_name(code),
        access,
    }
}

/// Write the crash log of `crash` three times over, each time whole: with
/// the faulting address alone, then with the frames, then with what the
/// loader and the heap are asked for. A fault on the way leaves the file
/// of the step before.
unsafe fn write(state: &mut State, crash: &EXCEPTION_POINTERS) {
    // SAFETY: Windows gives both with an exception.
    let (record, context) = unsafe { (&*crash.ExceptionRecord, &*crash.ContextRecord) };
    let unix_ms = now_ms();
    let digits = stamp_digits(unix_ms);
    for (unit, digit) in state.path[state.digits_at..].iter_mut().zip(digits) {
        *unit = u16::from(digit);
    }
    let modules = MODULES.load(Ordering::SeqCst);
    // SAFETY: a list once stored is not freed after `ENTERED` was set.
    let modules: &[Module] = if modules.is_null() {
        &[]
    } else {
        unsafe { &*modules }
    };
    let cause = cause_of(record);
    let doing = breadcrumbs::last();
    state.frames[0] = Place::find(wide(record.ExceptionAddress as usize), modules);
    let mut count = 1;
    // SAFETY: the path ends with a NUL; no template, no attributes.
    let file = unsafe {
        CreateFileW(
            state.path.as_ptr(),
            GENERIC_WRITE,
            FILE_SHARE_READ,
            null(),
            CREATE_ALWAYS,
            FILE_ATTRIBUTE_NORMAL,
            null_mut(),
        )
    };
    if file == INVALID_HANDLE_VALUE {
        return;
    }
    for step in 0..3 {
        match step {
            0 => {}
            1 => {
                state.context = *context;
                // SAFETY: the copy is this thread's own.
                count = unsafe { unwind(&mut state.context, &mut state.frames, modules) };
            }
            _ => {
                for place in &mut state.frames[..count] {
                    ask_the_loader(place);
                }
                name_thread(&mut state.thread);
            }
        }
        let facts = Facts {
            header: &state.header,
            unix_ms,
            doing,
            step_ms: breadcrumbs::began_ms(),
            thread: state.thread.as_str(),
            cause,
            frames: &state.frames[..count],
        };
        render(&mut state.text, &facts);
        // SAFETY: `file` is open for writing.
        unsafe { put(file, state.text.as_bytes()) };
    }
    // SAFETY: `file` is open and closed once.
    unsafe { CloseHandle(file) };
}

/// Replace what `file` holds with `bytes`, and have the disk take it.
unsafe fn put(file: HANDLE, bytes: &[u8]) {
    let mut written = 0_u32;
    // SAFETY: the buffer is as long as said; the handle is the caller's.
    unsafe {
        SetFilePointerEx(file, 0, null_mut(), FILE_BEGIN);
        WriteFile(
            file,
            bytes.as_ptr(),
            u32::try_from(bytes.len()).unwrap_or(0),
            &raw mut written,
            null_mut(),
        );
        SetEndOfFile(file);
        FlushFileBuffers(file);
    }
}

/// The addresses of the frames of `context`, the faulting one first, in
/// `frames`; returns how many. Walks with the tables the system keeps for
/// its own exceptions: no symbol file, no allocation.
#[cfg(target_arch = "x86_64")]
unsafe fn unwind(
    context: &mut CONTEXT,
    frames: &mut [Place; MAX_FRAMES],
    modules: &[Module],
) -> usize {
    use windows_sys::Win32::System::Diagnostics::Debug::{
        RtlLookupFunctionEntry, RtlVirtualUnwind,
    };

    let mut count = 0;
    while count < MAX_FRAMES && context.Rip != 0 {
        frames[count] = Place::find(context.Rip, modules);
        count += 1;
        let mut base = 0_u64;
        // SAFETY: looks the address up in the loaded images' tables.
        let entry = unsafe { RtlLookupFunctionEntry(context.Rip, &raw mut base, null_mut()) };
        if entry.is_null() {
            // A function without a frame: the caller's address is on top
            // of the stack.
            let mut caller = 0_u64;
            // SAFETY: reads this process through the system, which says
            // no where a plain read would fault.
            let read = unsafe {
                ReadProcessMemory(
                    GetCurrentProcess(),
                    context.Rsp as *const c_void,
                    (&raw mut caller).cast(),
                    size_of::<u64>(),
                    null_mut(),
                )
            };
            if read == 0 {
                break;
            }
            context.Rip = caller;
            context.Rsp = context.Rsp.wrapping_add(8);
        } else {
            let (mut data, mut frame) = (null_mut(), 0_u64);
            // SAFETY: `entry` and `base` are the image's own; `context`
            // is a copy this thread owns.
            unsafe {
                RtlVirtualUnwind(
                    0,
                    base,
                    context.Rip,
                    entry,
                    context,
                    &raw mut data,
                    &raw mut frame,
                    null_mut(),
                );
            }
        }
    }
    count.max(1)
}

/// Where the tables are not walked here, the faulting address alone.
#[cfg(not(target_arch = "x86_64"))]
unsafe fn unwind(_: &mut CONTEXT, _: &mut [Place; MAX_FRAMES], _: &[Module]) -> usize {
    1
}

/// Name the module of `place` when the list did not have it.
fn ask_the_loader(place: &mut Place) {
    if place.is_known() || place.address() == 0 {
        return;
    }
    let mut module: HMODULE = null_mut();
    // SAFETY: looks an address up; the count of uses is left as it is.
    let found = unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            place.address() as *const u16,
            &raw mut module,
        )
    };
    if found != 0 {
        if let Some(module) = named(module) {
            place.set_module(module);
        }
    }
}

/// The name of the crashed thread in `name`, as far as it is plain.
fn name_thread(name: &mut Text<MAX_NAME>) {
    name.clear();
    let thread = CRASHED_THREAD.load(Ordering::SeqCst);
    // SAFETY: a handle of this process's own thread, closed below; the
    // description is the system's to allocate and ours to free.
    unsafe {
        let handle = OpenThread(THREAD_QUERY_LIMITED_INFORMATION, 0, thread);
        if handle.is_null() {
            return;
        }
        let mut described: *mut u16 = null_mut();
        if GetThreadDescription(handle, &raw mut described) >= 0 && !described.is_null() {
            let mut at = described;
            while *at != 0 && name.as_bytes().len() < MAX_NAME {
                name.push_plain(u8::try_from(*at).unwrap_or(b'?'));
                at = at.add(1);
            }
            LocalFree(described.cast());
        }
        CloseHandle(handle);
    }
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::now_ms;

    #[test]
    fn a_crash_is_never_older_than_what_came_before_it() {
        let clock = || {
            let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
            u64::try_from(since.as_millis()).unwrap()
        };
        // Longer than one step of the clock that is behind.
        let end = clock() + 40;
        while clock() < end {
            let before = clock();
            let crash = now_ms();
            assert!(crash >= before, "{crash} is before {before}");
        }
    }
}

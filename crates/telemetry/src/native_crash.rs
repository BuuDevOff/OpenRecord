//! Crash logs of what no panic hook sees (ADR-0470): an exception of
//! Windows that nothing handles, a fatal signal elsewhere.
//!
//! [`install`] prepares everything while the process is sound: the folder,
//! the path of the file with room for the time, the first lines of the
//! log, the list of loaded modules. The handler then writes
//! `crash-<unix ms>-<pid>-00.log` in the folder of the panic logs, in
//! their layout, with what a broken process can still say: the exception
//! or the signal, the module's file name and the offset of the faulting
//! address and of the first frames, the thread's name and the last
//! [`Breadcrumb`]. It formats into a buffer of its own and writes with the
//! system's calls: no allocation, no lock of this program. What needs the
//! system's loader or heap (a module loaded since the list was made, the
//! thread's name) comes last, after the file was written once without it.
//! Then the system goes on as it would have.
//!
//! The lines of the log are not copied by the handler: the next start
//! adds them from the end of the log the run kept on the disk
//! ([`crate::last_runs`]).
//!
//! The only module of this crate with `unsafe`: the handlers are the
//! system's callbacks.

use std::fmt::{self, Write as _};
use std::path::Path;

use openrecord_application::services::breadcrumbs::Breadcrumb;

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

/// The line that says a crash log was written by a handler of this module.
pub const NATIVE_KIND: &str = "native";

/// The most frames a native crash log lists.
pub const MAX_FRAMES: usize = 32;

/// The longest file name of a module and thread name kept, in bytes.
const MAX_NAME: usize = 48;

/// Write a crash log into `folder` for each native crash of this process
/// (numbered `pid`), saying it is `version`. Call it once, early. Returns
/// whether the handlers are installed.
pub fn install(folder: &Path, version: &str, pid: u32) -> bool {
    if std::fs::create_dir_all(folder).is_err() {
        return false;
    }
    let mut header = String::new();
    // Writing to a `String` cannot fail.
    let _ = writeln!(header, "Open Record crash log");
    let _ = writeln!(header, "version: {version}");
    let _ = writeln!(
        header,
        "system: {} {}",
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    #[cfg(windows)]
    return windows::install(folder, header, pid);
    #[cfg(unix)]
    return unix::install(folder, header, pid);
    #[cfg(not(any(windows, unix)))]
    {
        let _ = (header, pid);
        false
    }
}

/// Read again which modules are loaded, so that the handler names those
/// loaded since [`install`] without asking the system's loader. Allocates:
/// call it from a thread that may wait, never from a handler.
pub fn refresh_modules() {
    #[cfg(windows)]
    windows::refresh_modules();
    #[cfg(unix)]
    unix::refresh_modules();
}

/// The name of the file of a crash at `unix_ms` in the process `pid`, as
/// the handlers write it.
#[cfg(test)]
fn file_name(unix_ms: u64, pid: u32) -> String {
    format!("crash-{unix_ms:020}-{pid}-00.log")
}

/// The part of a crash log's name before the time, and after it.
fn name_parts(pid: u32) -> (&'static str, String) {
    ("crash-", format!("-{pid}-00.log"))
}

/// Text in a buffer of a fixed size: what does not fit is dropped.
pub(crate) struct Text<const N: usize> {
    bytes: [u8; N],
    len: usize,
}

impl<const N: usize> Text<N> {
    pub(crate) const fn new() -> Self {
        Self {
            bytes: [0; N],
            len: 0,
        }
    }

    pub(crate) fn clear(&mut self) {
        self.len = 0;
    }

    pub(crate) fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }

    pub(crate) fn as_str(&self) -> &str {
        // Only whole `str`s and ASCII bytes are ever pushed, and a `str`
        // that does not fit is dropped whole.
        std::str::from_utf8(self.as_bytes()).unwrap_or("")
    }

    /// Add `byte` if it is a letter, a digit or one of a few signs, `?`
    /// otherwise: a name of the system's is never trusted further.
    pub(crate) fn push_plain(&mut self, byte: u8) {
        let plain = byte.is_ascii_alphanumeric() || b" -_.:+()".contains(&byte);
        if self.len < N {
            self.bytes[self.len] = if plain { byte } else { b'?' };
            self.len += 1;
        }
    }
}

impl<const N: usize> fmt::Write for Text<N> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let end = self.len + text.len();
        if end > N {
            return Err(fmt::Error);
        }
        self.bytes[self.len..end].copy_from_slice(text.as_bytes());
        self.len = end;
        Ok(())
    }
}

/// A module loaded in this process.
#[derive(Clone, Copy)]
pub(crate) struct Module {
    base: u64,
    size: u64,
    name: [u8; MAX_NAME],
    len: u8,
}

impl Module {
    /// The module at `base`, `size` bytes long, whose file has the path
    /// `path`: only the name after the last separator is kept.
    pub(crate) fn new(base: u64, size: u64, path: impl Iterator<Item = u8> + Clone) -> Self {
        let mut name = Text::<MAX_NAME>::new();
        let mut after = path.clone();
        let mut rest = path;
        while let Some(byte) = rest.next() {
            if byte == b'/' || byte == b'\\' {
                after = rest.clone();
            }
        }
        for byte in after {
            name.push_plain(byte);
        }
        Self {
            base,
            size,
            name: name.bytes,
            #[allow(clippy::cast_possible_truncation)]
            len: name.len as u8,
        }
    }

    fn name(&self) -> &str {
        std::str::from_utf8(&self.name[..usize::from(self.len)]).unwrap_or("")
    }
}

/// Where an address is: in which module's file, and how far from its
/// start. The address itself says nothing once the process is gone.
#[derive(Clone, Copy)]
pub(crate) struct Place {
    address: u64,
    module: Option<Module>,
}

impl Place {
    pub(crate) const NOWHERE: Self = Self {
        address: 0,
        module: None,
    };

    /// `address`, in the module of `modules` that holds it.
    pub(crate) fn find(address: u64, modules: &[Module]) -> Self {
        let module = modules
            .iter()
            .find(|module| address >= module.base && address - module.base < module.size)
            .copied();
        Self { address, module }
    }

    pub(crate) fn address(&self) -> u64 {
        self.address
    }

    pub(crate) fn is_known(&self) -> bool {
        self.module.is_some()
    }

    pub(crate) fn set_module(&mut self, module: Module) {
        self.module = Some(module);
    }
}

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.module {
            Some(module) => write!(f, "{}+{:#x}", module.name(), self.address - module.base),
            None => f.write_str("(unknown module)"),
        }
    }
}

/// Why the process ends.
#[derive(Clone, Copy)]
pub(crate) struct Cause {
    /// `exception` or `signal`.
    pub(crate) family: &'static str,
    /// The exception's code or the signal's number.
    pub(crate) code: u32,
    /// Its name in plain words.
    pub(crate) name: &'static str,
    /// What was done to which address, for a fault of memory.
    pub(crate) access: Option<(&'static str, u64)>,
}

impl fmt::Display for Cause {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.family == "signal" {
            write!(f, "signal {} ({}", self.code, self.name)?;
        } else {
            write!(f, "exception {:#010x} ({}", self.code, self.name)?;
        }
        if let Some((done, address)) = self.access {
            write!(f, ", {done} at {address:#x}")?;
        }
        f.write_str(")")
    }
}

/// What a native crash log says.
pub(crate) struct Facts<'a> {
    /// The lines [`install`] prepared.
    pub(crate) header: &'a str,
    pub(crate) unix_ms: u64,
    pub(crate) doing: Breadcrumb,
    /// When that step began, in milliseconds since the Unix epoch; zero
    /// when it is not known.
    pub(crate) step_ms: u64,
    /// Empty when it has none or it is not known yet.
    pub(crate) thread: &'a str,
    pub(crate) cause: Cause,
    /// The faulting address first, then the callers.
    pub(crate) frames: &'a [Place],
}

/// The whole text of the crash log of `facts` in `out`, in the layout
/// [`KeptCrash`](crate::KeptCrash) reads. What does not fit is left out.
pub(crate) fn render<const N: usize>(out: &mut Text<N>, facts: &Facts<'_>) {
    out.clear();
    let at = facts.frames.first().copied().unwrap_or(Place::NOWHERE);
    let _ = out.write_str(facts.header);
    let _ = writeln!(out, "time (unix ms): {}", facts.unix_ms);
    let _ = writeln!(out, "kind: {NATIVE_KIND}");
    let _ = out.write_str("doing: ");
    let _ = facts.doing.write(out);
    if facts.step_ms != 0 {
        let seconds = facts.unix_ms.saturating_sub(facts.step_ms) / 1000;
        let _ = write!(out, "\n{}{seconds}", crate::crash_log::STEP_BEGAN);
    }
    let thread = if facts.thread.is_empty() {
        "(unnamed)"
    } else {
        facts.thread
    };
    let _ = writeln!(out, "\nthread: {thread}");
    let _ = writeln!(out, "location: {at}");
    let _ = writeln!(out, "message: native crash: {} in {at}", facts.cause);
    let _ = writeln!(out, "backtrace:");
    for (index, frame) in facts.frames.iter().enumerate() {
        let _ = writeln!(out, "{index}: {frame}");
    }
}

/// The twenty digits of `unix_ms`, as the name of a crash log has them.
pub(crate) fn stamp_digits(mut unix_ms: u64) -> [u8; 20] {
    let mut digits = [b'0'; 20];
    for digit in digits.iter_mut().rev() {
        *digit = b'0' + (unix_ms % 10) as u8;
        unix_ms /= 10;
    }
    digits
}

/// What Windows calls the exception `code`, in plain words. Also names
/// the codes its event log gives ([`crate::last_runs`]).
#[must_use]
pub fn exception_name(code: u32) -> &'static str {
    match code {
        0x4000_0015 => "fatal exit of the application",
        0x8000_0002 => "datatype misalignment",
        0x8000_0003 => "breakpoint",
        0xC000_0005 => "access violation",
        0xC000_0006 => "in-page error",
        0xC000_0008 => "invalid handle",
        0xC000_001D => "illegal instruction",
        0xC000_0025 => "noncontinuable exception",
        0xC000_008E => "float divide by zero",
        0xC000_0094 => "integer divide by zero",
        0xC000_0096 => "privileged instruction",
        0xC000_00FD => "stack overflow",
        0xC000_0135 => "a library was not found",
        0xC000_0374 => "heap corruption",
        0xC000_0409 => "fail fast",
        0xC000_0420 => "assertion failure",
        0xE06D_7363 => "C++ exception",
        _ => "unnamed",
    }
}

#[cfg(test)]
mod tests {
    use openrecord_application::services::breadcrumbs::Step;

    use super::*;
    use crate::crash_log::stamp_of;

    #[test]
    fn a_native_crash_log_names_files_and_offsets_only() {
        let modules = [
            Module::new(
                0x7ff6_0000_0000,
                0x10_0000,
                r"C:\Users\Jane Doe\Open Record\openrecord.exe".bytes(),
            ),
            Module::new(0x7ffa_0000_0000, 0x20_0000, "/lib/libc.so.6".bytes()),
        ];
        let frames = [
            Place::find(0x7ffa_0000_1234, &modules),
            Place::find(0x7ff6_0000_0010, &modules),
            Place::find(0x10, &modules),
        ];
        let mut text = Text::<2048>::new();
        let facts = Facts {
            header: "Open Record crash log\nversion: 9.9.9\nsystem: windows x86_64\n",
            unix_ms: 1_700_000_000_123,
            doing: Breadcrumb::of(Step::OpeningSavedSources),
            step_ms: 1_700_000_000_123 - 2_500,
            thread: "",
            cause: Cause {
                family: "exception",
                code: 0xC000_0005,
                name: exception_name(0xC000_0005),
                access: Some(("write", 0)),
            },
            frames: &frames,
        };
        render(&mut text, &facts);
        assert_eq!(
            text.as_str(),
            "Open Record crash log\nversion: 9.9.9\nsystem: windows x86_64\n\
             time (unix ms): 1700000000123\nkind: native\n\
             doing: opening-saved-sources\nstep began (s before): 2\nthread: (unnamed)\n\
             location: libc.so.6+0x1234\n\
             message: native crash: exception 0xc0000005 (access violation, write at 0x0) \
             in libc.so.6+0x1234\n\
             backtrace:\n0: libc.so.6+0x1234\n1: openrecord.exe+0x10\n2: (unknown module)\n"
        );
        assert!(!text.as_str().contains("Jane"));
    }

    #[test]
    fn a_text_that_is_full_drops_what_follows_and_names_are_plain() {
        let mut text = Text::<8>::new();
        let _ = text.write_str("12345");
        assert!(text.write_str("6789").is_err());
        let _ = text.write_str("678");
        assert_eq!(text.as_str(), "12345678");
        let odd = Module::new(0, 1, "a/b\\né<x>.dll".bytes());
        assert_eq!(odd.name(), "n???x?.dll");
        let long = Module::new(0, 1, "x".repeat(200).bytes());
        assert_eq!(long.name().len(), MAX_NAME);
    }

    #[test]
    fn the_name_of_the_file_is_one_the_folder_reads() {
        let name = file_name(1_700_000_000_123, 4242);
        assert_eq!(stamp_of(Path::new(&name)), Some(1_700_000_000_123));
        let (before, after) = name_parts(4242);
        let digits = stamp_digits(1_700_000_000_123);
        let built = format!("{before}{}{after}", std::str::from_utf8(&digits).unwrap());
        assert_eq!(built, name);
    }
}

//! The only Windows calls of the recycle bin. This module may use
//! `unsafe`; each block states why it is sound (ADR-0228, same policy as
//! ADR-0015).
//!
//! Sources: `IFileOperation`,
//! <https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nn-shobjidl_core-ifileoperation>,
//! which "can only be applied in a single-threaded apartment"; its flags,
//! <https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-ifileoperation-setoperationflags>
//! (`FOFX_RECYCLEONDELETE` since Windows 8; `FOF_WANTNUKEWARNING` warns
//! before a file is destroyed rather than recycled, partly overriding
//! `FOF_NOCONFIRMATION`); and `SHCreateItemFromParsingName`,
//! <https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-shcreateitemfromparsingname>.
//!
//! Three guards stand before a delete for good (ADR-0241): the volume is
//! checked first ([`volume`]); a progress sink ([`sink`]) refuses any
//! delete whose flags lack `TSF_DELETE_RECYCLE_IF_POSSIBLE` (whether the
//! shell clears that flag when it cannot recycle is not verified); and
//! `FOF_WANTNUKEWARNING` still asks before the shell destroys a file.
//! A delete the shell reports without a copy in the Recycle Bin is never
//! answered as a move there.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::path::PathBuf;
use std::sync::Arc;

use openrecord_application::ports::recycle_bin::RecycleError;
use tracing::{debug, warn};
use windows::core::HSTRING;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
    COINIT_DISABLE_OLE1DDE,
};
use windows::Win32::UI::Shell::{
    FileOperation, IFileOperation, IFileOperationProgressSink, IShellItem,
    SHCreateItemFromParsingName, FOFX_EARLYFAILURE, FOFX_RECYCLEONDELETE, FOF_ALLOWUNDO,
    FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING,
};

mod sink;
mod volume;

/// Move `files` to the Recycle Bin in one operation, on a thread of its
/// own: the operation needs a single-threaded apartment, which the
/// caller's thread may not be or may not be allowed to become. Refused
/// before the shell is asked when the volume of any file cannot recycle
/// them all.
pub(super) fn recycle(files: Vec<PathBuf>) -> Result<(), RecycleError> {
    let size = files
        .iter()
        .filter_map(|file| file.symlink_metadata().ok())
        .map(|metadata| metadata.len())
        .fold(0_u64, u64::saturating_add);
    for file in &files {
        let volume = volume::probe(file);
        if let Err(error) = volume::decide(&volume, size) {
            warn!(?volume, ?error, "the recycle bin cannot take the files");
            return Err(error);
        }
    }
    let worker = std::thread::Builder::new()
        .name("recycle-bin".to_owned())
        .spawn(move || recycle_in_apartment(&files));
    let Ok(worker) = worker else {
        warn!("the recycle bin thread could not start");
        return Err(RecycleError::Refused);
    };
    worker.join().unwrap_or(Err(RecycleError::Refused))
}

/// Initialise COM for this thread, perform, and undo the initialisation.
fn recycle_in_apartment(files: &[PathBuf]) -> Result<(), RecycleError> {
    // SAFETY: initialises COM for this new thread only; balanced below
    // when it succeeded.
    let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
    if com.is_err() {
        warn!(code = com.0, "COM could not start for the recycle bin");
        return Err(RecycleError::Refused);
    }
    let result = perform(files);
    // SAFETY: balances the successful CoInitializeEx above; every COM
    // object `perform` made was released when it returned.
    unsafe { CoUninitialize() };
    result
}

/// One file operation deleting every file of `files` to the Recycle Bin.
fn perform(files: &[PathBuf]) -> Result<(), RecycleError> {
    let refused = |step: &'static str| {
        move |error: windows::core::Error| {
            warn!(step, code = error.code().0, "the recycle bin refused");
            RecycleError::Refused
        }
    };
    // SAFETY: COM is initialised on this thread as a single-threaded
    // apartment; `FileOperation` is the shell's class for this interface.
    let operation: IFileOperation =
        unsafe { CoCreateInstance(&FileOperation, None, CLSCTX_ALL) }.map_err(refused("create"))?;
    // SAFETY: `operation` is a live interface of this thread; the flags
    // are documented values of `SetOperationFlags`.
    unsafe {
        operation.SetOperationFlags(
            FOF_ALLOWUNDO
                | FOFX_RECYCLEONDELETE
                | FOF_NOCONFIRMATION
                | FOF_WANTNUKEWARNING
                | FOF_SILENT
                | FOF_NOERRORUI
                | FOFX_EARLYFAILURE,
        )
    }
    .map_err(refused("flags"))?;
    let verdicts = Arc::new(sink::Verdicts::default());
    let guard = sink::guard(Arc::clone(&verdicts));
    // SAFETY: `operation` and `guard` are live interfaces of this thread;
    // the operation holds its own reference to the sink until `Unadvise`.
    let cookie = unsafe { operation.Advise(&guard) }.map_err(refused("advise"))?;
    for file in files {
        let path = HSTRING::from(file.as_path());
        // SAFETY: `path` is a NUL-terminated wide string that outlives the
        // call; no bind context is passed.
        let item: IShellItem =
            unsafe { SHCreateItemFromParsingName(&path, None) }.map_err(refused("item"))?;
        // SAFETY: `item` is a live shell item; no progress sink is passed.
        unsafe { operation.DeleteItem(&item, None::<&IFileOperationProgressSink>) }
            .map_err(refused("queue"))?;
    }
    // SAFETY: performs the operations queued above on this thread, which
    // owns `operation`.
    let performed = unsafe { operation.PerformOperations() };
    // SAFETY: as above; reads one flag of the finished operation.
    let aborted =
        unsafe { operation.GetAnyOperationsAborted() }.is_ok_and(windows::core::BOOL::as_bool);
    // SAFETY: as above; `cookie` came from `Advise` on this operation.
    // Its failure changes nothing: the operation is over.
    let _ = unsafe { operation.Unadvise(cookie) };
    let failure = performed.err().map(|error| error.code().0);
    // The first file is the one asked for: it must be gone from its place.
    let still_there = files
        .first()
        .is_some_and(|file| file.symlink_metadata().is_ok());
    let seen = Seen {
        refused: verdicts.refused(),
        destroyed: verdicts.destroyed(),
    };
    let answer = answer(failure, aborted, still_there, seen);
    let trace = verdicts.trace();
    debug!(
        code = failure,
        aborted,
        ?seen,
        ?trace,
        ?answer,
        "recycle operation"
    );
    if let Err(error) = &answer {
        warn!(
            code = failure,
            aborted,
            ?seen,
            ?trace,
            ?error,
            "the recycle bin did not take the files"
        );
    }
    answer
}

/// `HRESULT_FROM_WIN32(ERROR_CANCELLED)`: the user cancelled.
const CANCELLED: i32 = 0x8007_04C7_u32.cast_signed();
/// `COPYENGINE_E_USER_CANCELLED`: the user cancelled the shell's operation
/// (`shellapi.h`, copy engine errors).
const COPY_ENGINE_CANCELLED: i32 = 0x8027_0000_u32.cast_signed();

/// What the progress sink saw during the operation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Seen {
    /// It stopped a delete that would not have recycled.
    refused: bool,
    /// The shell reported an item deleted with no copy in the bin.
    destroyed: bool,
}

/// What an operation that ended with the HRESULT `failure` (`None` when
/// it succeeded), `aborted` as the operation reports it, the file asked
/// for `still_there` or not, and what the sink `seen`, means for the
/// caller. A delete for good is never a success, whatever else happened;
/// a delete the sink stopped is named as such. Otherwise the file is
/// trusted over the flags: a success that left it in place is refused, a
/// cancel or a "No" to the shell's question keeps it.
fn answer(
    failure: Option<i32>,
    aborted: bool,
    still_there: bool,
    seen: Seen,
) -> Result<(), RecycleError> {
    if seen.destroyed {
        return Err(RecycleError::DeletedForGood);
    }
    if seen.refused {
        // The recording went to the bin when it is gone and nothing was
        // destroyed; only a companion was stopped.
        return if still_there {
            Err(RecycleError::NotRecyclable)
        } else {
            Ok(())
        };
    }
    match failure {
        Some(CANCELLED | COPY_ENGINE_CANCELLED) => Err(RecycleError::Kept),
        Some(_) => Err(RecycleError::Refused),
        None if still_there && aborted => Err(RecycleError::Kept),
        None if still_there => Err(RecycleError::Refused),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `HRESULT_FROM_WIN32(ERROR_SHARING_VIOLATION)`: open in another
    /// program.
    const SHARING_VIOLATION: i32 = 0x8007_0020_u32.cast_signed();
    /// `E_ABORT`, what the sink answers when it stops a delete.
    const ABORTED: i32 = 0x8000_4004_u32.cast_signed();

    const QUIET: Seen = Seen {
        refused: false,
        destroyed: false,
    };
    const STOPPED: Seen = Seen {
        refused: true,
        destroyed: false,
    };
    const DESTROYED: Seen = Seen {
        refused: false,
        destroyed: true,
    };

    #[test]
    fn the_file_and_the_hresult_decide_the_answer() {
        assert_eq!(answer(None, false, false, QUIET), Ok(()));
        assert_eq!(
            answer(None, true, false, QUIET),
            Ok(()),
            "the recording went; a companion kept is no reason to say it stayed"
        );
        assert_eq!(answer(None, true, true, QUIET), Err(RecycleError::Kept));
        assert_eq!(answer(None, false, true, QUIET), Err(RecycleError::Refused));
        assert_eq!(
            answer(Some(SHARING_VIOLATION), true, true, QUIET),
            Err(RecycleError::Refused),
            "a file open elsewhere is refused even when the operation says aborted"
        );
        assert_eq!(
            answer(Some(CANCELLED), true, true, QUIET),
            Err(RecycleError::Kept)
        );
        assert_eq!(
            answer(Some(COPY_ENGINE_CANCELLED), true, true, QUIET),
            Err(RecycleError::Kept)
        );
    }

    #[test]
    fn a_delete_for_good_is_never_a_success() {
        for failure in [None, Some(ABORTED), Some(CANCELLED)] {
            for aborted in [false, true] {
                for still_there in [false, true] {
                    for refused in [false, true] {
                        let seen = Seen {
                            refused,
                            destroyed: true,
                        };
                        assert_eq!(
                            answer(failure, aborted, still_there, seen),
                            Err(RecycleError::DeletedForGood),
                            "{failure:?} {aborted} {still_there} {refused}"
                        );
                    }
                }
            }
        }
        assert_eq!(
            answer(None, false, false, DESTROYED),
            Err(RecycleError::DeletedForGood),
            "the file is gone and the shell says success, but not to the bin"
        );
    }

    #[test]
    fn a_delete_the_sink_stopped_says_so() {
        assert_eq!(
            answer(Some(ABORTED), true, true, STOPPED),
            Err(RecycleError::NotRecyclable)
        );
        assert_eq!(
            answer(Some(CANCELLED), true, true, STOPPED),
            Err(RecycleError::NotRecyclable),
            "named as stopped, not as kept by the user"
        );
        assert_eq!(
            answer(None, false, true, STOPPED),
            Err(RecycleError::NotRecyclable)
        );
        assert_eq!(
            answer(Some(ABORTED), true, false, STOPPED),
            Ok(()),
            "the recording went to the bin; only a companion was stopped"
        );
    }

    /// The live operation, never run by the suite: it moves a real file
    /// to this user's Recycle Bin. Run by hand on a file made for the
    /// check, then look in the Recycle Bin (or on the drive, for a
    /// refusal):
    /// `OPENRECORD_RECYCLE_CHECK=<file> cargo test -p openrecord-platform --lib live_recycle_of_a_file_named_by_hand -- --ignored --nocapture`.
    /// The log shows the sink's numbers: `asked`, `last_flags` (128 is
    /// `TSF_DELETE_RECYCLE_IF_POSSIBLE`) and `in_bin`.
    #[test]
    #[ignore = "moves a real file to this user's Recycle Bin"]
    fn live_recycle_of_a_file_named_by_hand() {
        let Some(file) = std::env::var_os("OPENRECORD_RECYCLE_CHECK") else {
            println!("OPENRECORD_RECYCLE_CHECK names no file: nothing done");
            return;
        };
        let _ = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::DEBUG)
            .with_test_writer()
            .try_init();
        let file = PathBuf::from(file);
        let answer = recycle(vec![file.clone()]);
        println!(
            "answer: {answer:?}; file still there: {}",
            file.symlink_metadata().is_ok()
        );
    }
}

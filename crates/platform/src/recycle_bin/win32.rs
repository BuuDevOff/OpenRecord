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

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::path::PathBuf;

use openrecord_application::ports::recycle_bin::RecycleError;
use tracing::warn;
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

/// Move `files` to the Recycle Bin in one operation, on a thread of its
/// own: the operation needs a single-threaded apartment, which the
/// caller's thread may not be or may not be allowed to become.
pub(super) fn recycle(files: Vec<PathBuf>) -> Result<(), RecycleError> {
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
    let failure = performed.err().map(|error| error.code().0);
    // The first file is the one asked for: it must be gone from its place.
    let still_there = files
        .first()
        .is_some_and(|file| file.symlink_metadata().is_ok());
    let answer = answer(failure, aborted, still_there);
    if let Err(error) = &answer {
        warn!(
            code = failure,
            aborted,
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

/// What an operation that ended with the HRESULT `failure` (`None` when
/// it succeeded), `aborted` as the operation reports it, and the file
/// asked for `still_there` or not, means for the caller. The file is
/// trusted over the flags: a success that left it in place is refused, a
/// cancel or a "No" to the shell's question keeps it.
fn answer(failure: Option<i32>, aborted: bool, still_there: bool) -> Result<(), RecycleError> {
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

    #[test]
    fn the_file_and_the_hresult_decide_the_answer() {
        assert_eq!(answer(None, false, false), Ok(()));
        assert_eq!(
            answer(None, true, false),
            Ok(()),
            "the recording went; a companion kept is no reason to say it stayed"
        );
        assert_eq!(answer(None, true, true), Err(RecycleError::Kept));
        assert_eq!(answer(None, false, true), Err(RecycleError::Refused));
        assert_eq!(
            answer(Some(SHARING_VIOLATION), true, true),
            Err(RecycleError::Refused),
            "a file open elsewhere is refused even when the operation says aborted"
        );
        assert_eq!(answer(Some(CANCELLED), true, true), Err(RecycleError::Kept));
        assert_eq!(
            answer(Some(COPY_ENGINE_CANCELLED), true, true),
            Err(RecycleError::Kept)
        );
    }
}

//! Audio sessions by process (ADR-0137): the session manager of every
//! active render endpoint lists its sessions. Activating
//! `IAudioSessionManager2` reads the audio policy only; no audio client
//! is created and no stream is opened.
//!
//! The process loopback that would capture one application is described
//! by [`crate::app_audio::ProcessLoopbackTarget`]; it is not activated
//! here.

use ::windows::core::{Interface, HRESULT, PWSTR};
use ::windows::Win32::Foundation::{CloseHandle, HANDLE, S_OK};
use ::windows::Win32::Media::Audio::{
    eRender, AudioSessionStateActive, AudioSessionStateExpired, IAudioSessionControl,
    IAudioSessionControl2, IAudioSessionManager2, IMMDevice, DEVICE_STATE_ACTIVE,
};
use ::windows::Win32::System::Com::{CoTaskMemFree, CLSCTX_ALL};
use ::windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SYNCHRONIZE,
};
use openrecord_application::ports::audio::{AudioDeviceError, AudioEndpointId};

use super::backend_error;
use super::enumerate::{create_enumerator, device_id};
use crate::app_audio::{executable_file_name, SessionRow, SessionState};

/// `AUDCLNT_S_NO_SINGLE_PROCESS` (`AUDCLNT_SUCCESS(0x00d)`): the session
/// spans several processes; the id returned is the one that created it.
const AUDCLNT_S_NO_SINGLE_PROCESS: HRESULT = HRESULT(0x0889_000D);

/// The sessions of every active render endpoint. An endpoint whose
/// sessions cannot be read is skipped. Call inside the MTA.
pub(crate) fn list() -> Result<Vec<SessionRow>, AudioDeviceError> {
    let enumerator = create_enumerator()?;
    // SAFETY: valid enumerator and state mask.
    let collection = unsafe { enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) }
        .map_err(|e| backend_error("enumerate render endpoints", &e))?;
    // SAFETY: valid collection.
    let count =
        unsafe { collection.GetCount() }.map_err(|e| backend_error("count endpoints", &e))?;
    let mut rows = Vec::new();
    for index in 0..count {
        // SAFETY: `index < count`.
        let Ok(device) = (unsafe { collection.Item(index) }) else {
            continue;
        };
        let _ = endpoint_sessions(&device, &mut rows);
    }
    Ok(rows)
}

fn endpoint_sessions(
    device: &IMMDevice,
    rows: &mut Vec<SessionRow>,
) -> Result<(), AudioDeviceError> {
    let endpoint = AudioEndpointId::new(device_id(device)?);
    // SAFETY: valid device, no activation parameters.
    let manager: IAudioSessionManager2 = unsafe { device.Activate(CLSCTX_ALL, None) }
        .map_err(|e| backend_error("activate the session manager", &e))?;
    // SAFETY: valid manager.
    let sessions = unsafe { manager.GetSessionEnumerator() }
        .map_err(|e| backend_error("enumerate sessions", &e))?;
    // SAFETY: valid session enumerator.
    let count = unsafe { sessions.GetCount() }.map_err(|e| backend_error("count sessions", &e))?;
    for index in 0..count {
        // SAFETY: `index < count`.
        let Ok(control) = (unsafe { sessions.GetSession(index) }) else {
            continue;
        };
        if let Some(row) = session_row(&endpoint, &control) {
            rows.push(row);
        }
    }
    Ok(())
}

fn session_row(endpoint: &AudioEndpointId, control: &IAudioSessionControl) -> Option<SessionRow> {
    let control2: IAudioSessionControl2 = control.cast().ok()?;
    let mut process_id = 0_u32;
    // The wrapper hides which success code was returned, so the vtable
    // is called directly to tell a multi-process session apart.
    // SAFETY: valid interface pointer and out pointer.
    let code = unsafe {
        (Interface::vtable(&control2).GetProcessId)(
            Interface::as_raw(&control2),
            &raw mut process_id,
        )
    };
    if code.is_err() {
        return None;
    }
    // `S_FALSE` is a success code too: only `S_OK` means "yes".
    // SAFETY: valid interface.
    let is_system_sounds = unsafe { control2.IsSystemSoundsSession() } == S_OK;
    // SAFETY: valid interface.
    let state = unsafe { control.GetState() }.ok()?;
    let state = if state == AudioSessionStateActive {
        SessionState::Active
    } else if state == AudioSessionStateExpired {
        SessionState::Expired
    } else {
        SessionState::Inactive
    };
    // SAFETY: valid interface; the string is freed by `take_string`.
    let display_name = unsafe { control.GetDisplayName() }
        .ok()
        .and_then(take_string)
        .unwrap_or_default();
    Some(SessionRow {
        endpoint: endpoint.clone(),
        process_id,
        spans_processes: code == AUDCLNT_S_NO_SINGLE_PROCESS,
        is_system_sounds,
        state,
        display_name,
    })
}

/// Read and free a string COM allocated for the caller.
fn take_string(raw: PWSTR) -> Option<String> {
    if raw.is_null() {
        return None;
    }
    // SAFETY: COM returned a NUL-terminated string.
    let text = unsafe { raw.to_string() }.ok();
    // SAFETY: allocated by COM for the caller, freed exactly once.
    unsafe { CoTaskMemFree(Some(raw.0.cast_const().cast())) };
    text
}

/// The executable file name of process `process_id`, folder dropped
/// (the full path names the user's folders and is never kept or logged).
pub(crate) fn executable_of(process_id: u32) -> Option<String> {
    // SAFETY: plain call; the handle is closed below.
    let process =
        unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_id) }.ok()?;
    let process = ProcessHandle(process);
    let mut buffer = vec![0_u16; 1024];
    let mut len = u32::try_from(buffer.len()).unwrap_or(u32::MAX);
    // SAFETY: valid handle; `buffer` holds `len` characters and outlives
    // the call, which writes `len` back.
    unsafe {
        QueryFullProcessImageNameW(
            process.0,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &raw mut len,
        )
    }
    .ok()?;
    let len = usize::try_from(len).ok()?.min(buffer.len());
    executable_file_name(&String::from_utf16_lossy(&buffer[..len]))
}

/// A handle that is signalled once process `process_id` exits, `None`
/// when the process cannot be opened: gone already, or protected.
pub(super) fn watch_exit(process_id: u32) -> Option<ProcessHandle> {
    // SAFETY: plain call; the handle is closed when the result is dropped.
    unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, process_id) }
        .ok()
        .map(ProcessHandle)
}

/// A process handle, closed on drop.
#[derive(Debug)]
pub(super) struct ProcessHandle(HANDLE);

impl ProcessHandle {
    /// The handle, valid while `self` lives.
    pub(super) fn raw(&self) -> HANDLE {
        self.0
    }
}

impl Drop for ProcessHandle {
    fn drop(&mut self) {
        // SAFETY: the handle came from `OpenProcess` and is closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use ::windows::Win32::Media::Audio::{
        AUDIOCLIENT_ACTIVATION_PARAMS, AUDIOCLIENT_ACTIVATION_PARAMS_0,
        AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK, AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS,
        PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE,
        PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
    };

    use ::windows::Win32::Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT};
    use ::windows::Win32::System::Threading::WaitForSingleObject;

    use super::watch_exit;
    use crate::app_audio::{LoopbackMode, ProcessLoopbackTarget};

    /// A child that waits for its input, so it ends when the test says so.
    #[test]
    fn the_exit_of_a_watched_process_is_signalled() {
        let mut child = std::process::Command::new("cmd")
            .args(["/D", "/Q", "/C", "set /p x="])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("a child process");
        let watched = watch_exit(child.id()).expect("the child can be watched");
        // SAFETY: the handle lives until the end of the test.
        let now = unsafe { WaitForSingleObject(watched.raw(), 0) };
        assert_eq!(now, WAIT_TIMEOUT);
        drop(child.stdin.take());
        // SAFETY: as above.
        let ended = unsafe { WaitForSingleObject(watched.raw(), 60_000) };
        assert_eq!(ended, WAIT_OBJECT_0);
        child.wait().expect("the child ended");
    }

    /// The plain bytes `ProcessLoopbackTarget` builds are those of the
    /// Windows structure. Memory only: nothing is activated.
    #[test]
    fn activation_params_match_the_windows_structure() {
        assert_eq!(std::mem::size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>(), 12);
        for (mode, raw) in [
            (
                LoopbackMode::IncludeProcessTree,
                PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
            ),
            (
                LoopbackMode::ExcludeProcessTree,
                PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE,
            ),
        ] {
            let params = AUDIOCLIENT_ACTIVATION_PARAMS {
                ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
                Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
                    ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                        TargetProcessId: 4242,
                        ProcessLoopbackMode: raw,
                    },
                },
            };
            // SAFETY: a plain `repr(C)` structure of three 4-byte fields,
            // read as its 12 bytes while it lives.
            let bytes: [u8; 12] = unsafe { std::mem::transmute(params) };
            let target = ProcessLoopbackTarget {
                process_id: 4242,
                mode,
            };
            assert_eq!(bytes, target.activation_params());
        }
    }
}

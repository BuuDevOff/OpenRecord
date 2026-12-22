//! Process loopback (ADR-0201): an audio client activated on the virtual
//! device `VAD\Process_Loopback` with `ActivateAudioInterfaceAsync`,
//! which mixes the render streams of one process and its children on
//! every endpoint (or of everything but them).
//!
//! The activation parameters are the `AUDIOCLIENT_ACTIVATION_PARAMS`
//! [`ProcessLoopbackTarget::activation_params`] lays out, passed as a
//! `VT_BLOB`. The activation completes on a system thread, which calls
//! the completion handler; the handler only signals an event, and the
//! device thread waits for it with a timeout before it reads the result.
//! The virtual device has no mix format, so the client is initialised in
//! the format this crate names
//! ([`process_loopback_wave_format`](crate::app_audio::process_loopback_wave_format)),
//! converted by the engine, as Microsoft's application loopback sample
//! does.
//!
//! Called on the stream's device thread, in the MTA. Nothing here runs
//! unless the caller has checked the Windows build
//! ([`process_loopback_gate`](crate::app_audio::process_loopback_gate)).
//!
//! References:
//! <https://learn.microsoft.com/en-us/windows/win32/api/mmdeviceapi/nf-mmdeviceapi-activateaudiointerfaceasync>,
//! <https://learn.microsoft.com/en-us/windows/win32/api/audioclientactivationparams/ns-audioclientactivationparams-audioclient_activation_params>,
//! <https://learn.microsoft.com/en-us/samples/microsoft/windows-classic-samples/applicationloopbackaudio-sample/>.

// `#[implement]` generates `#[inline(always)]` conversions.
#![allow(clippy::inline_always)]

use std::mem::ManuallyDrop;
use std::sync::Arc;
use std::time::Duration;

use ::windows::core::{IUnknown, Interface, HRESULT};
use ::windows::Win32::Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT};
use ::windows::Win32::Media::Audio::{
    ActivateAudioInterfaceAsync, IActivateAudioInterfaceAsyncOperation,
    IActivateAudioInterfaceCompletionHandler, IActivateAudioInterfaceCompletionHandler_Impl,
    IAudioClient, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
    AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_LOOPBACK,
    VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, WAVEFORMATEX,
};
use ::windows::Win32::System::Com::StructuredStorage::{
    PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
};
use ::windows::Win32::System::Com::BLOB;
use ::windows::Win32::System::Threading::WaitForSingleObject;
use ::windows::Win32::System::Variant::VT_BLOB;
use openrecord_application::ports::audio::AudioDeviceError;

use super::backend_error;
use super::com::OwnedEvent;
use super::stream::Initialised;
use crate::app_audio::{process_loopback_wave_format, ProcessLoopbackTarget};
use crate::format::parse_wave_format;
use crate::period::CLASSIC_BUFFER_HNS;

/// Longest wait for the activation to complete. The activation asks the
/// audio service for a client; it does not wait for sound.
const ACTIVATE_TIMEOUT_MS: u32 = 5_000;

/// The completion handler: signals `done`, and keeps the activation
/// parameters alive for as long as the operation holds the handler.
#[windows_core::implement(IActivateAudioInterfaceCompletionHandler)]
struct Completion {
    done: Arc<OwnedEvent>,
    _params: Box<[u8; 12]>,
}

impl IActivateAudioInterfaceCompletionHandler_Impl for Completion_Impl {
    fn ActivateCompleted(
        &self,
        _operation: windows_core::Ref<'_, IActivateAudioInterfaceAsyncOperation>,
    ) -> ::windows::core::Result<()> {
        self.done.set();
        Ok(())
    }
}

/// An audio client for `target`'s process loopback, activated and not
/// initialised.
fn activate(target: ProcessLoopbackTarget) -> Result<IAudioClient, AudioDeviceError> {
    let done =
        Arc::new(OwnedEvent::new().map_err(|e| backend_error("create the activation event", &e))?);
    let mut params = Box::new(target.activation_params());
    let params_ptr = params.as_mut_ptr();
    let handler: IActivateAudioInterfaceCompletionHandler = Completion {
        done: Arc::clone(&done),
        _params: params,
    }
    .into();
    let variant = PROPVARIANT {
        Anonymous: PROPVARIANT_0 {
            Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
                vt: VT_BLOB,
                wReserved1: 0,
                wReserved2: 0,
                wReserved3: 0,
                Anonymous: PROPVARIANT_0_0_0 {
                    blob: BLOB {
                        cbSize: 12,
                        // The handler owns the 12 bytes; moving the box
                        // into it did not move them.
                        pBlobData: params_ptr,
                    },
                },
            }),
        },
    };
    // SAFETY: the path is a static NUL-terminated string, the IID is
    // `IAudioClient`'s, `variant` lives until the call returns and its
    // blob lives as long as the handler, which the operation holds until
    // it completes. `PROPVARIANT` has no `Drop`: nothing frees the blob.
    let operation = unsafe {
        ActivateAudioInterfaceAsync(
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
            &IAudioClient::IID,
            Some(&raw const variant),
            &handler,
        )
    }
    .map_err(|e| backend_error("activate the process loopback", &e))?;
    // SAFETY: the event stays open while `done` lives.
    let wait = unsafe { WaitForSingleObject(done.raw(), ACTIVATE_TIMEOUT_MS) };
    if wait == WAIT_TIMEOUT {
        return Err(AudioDeviceError::Backend {
            backend: super::BACKEND_ID,
            message: "the process loopback activation did not complete".into(),
        });
    }
    if wait != WAIT_OBJECT_0 {
        return Err(AudioDeviceError::Backend {
            backend: super::BACKEND_ID,
            message: "waiting for the process loopback activation failed".into(),
        });
    }
    let mut result = HRESULT(0);
    let mut activated: Option<IUnknown> = None;
    // SAFETY: the operation completed; valid out pointers.
    unsafe { operation.GetActivateResult(&raw mut result, &raw mut activated) }
        .map_err(|e| backend_error("read the process loopback activation", &e))?;
    result
        .ok()
        .map_err(|e| backend_error("activate the process loopback", &e))?;
    activated
        .ok_or_else(|| AudioDeviceError::Backend {
            backend: super::BACKEND_ID,
            message: "the process loopback activation returned no client".into(),
        })?
        .cast()
        .map_err(|e| backend_error("read the process loopback client", &e))
}

/// A process loopback client for `target`, activated and initialised in
/// the format this crate names, event-driven.
pub(super) fn initialise(target: ProcessLoopbackTarget) -> Result<Initialised, AudioDeviceError> {
    let client = activate(target)?;
    let format = process_loopback_wave_format();
    let wave = parse_wave_format(&format).map_err(AudioDeviceError::UnsupportedFormat)?;
    // SAFETY: `format` is a complete `WAVEFORMATEX` (packed, so any
    // address is aligned for it) alive for the call; shared mode requires
    // a periodicity of 0.
    unsafe {
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK
                | AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
            CLASSIC_BUFFER_HNS,
            0,
            format.as_ptr().cast::<WAVEFORMATEX>(),
            None,
        )
    }
    .map_err(|e| backend_error("initialise the process loopback client", &e))?;
    // The virtual device may not report a period: zero then says
    // "unknown", and the engine's own wait bounds the latency.
    let mut period_hns = 0_i64;
    // SAFETY: initialised client, valid out pointer.
    let period = unsafe { client.GetDevicePeriod(Some(&raw mut period_hns), None) }
        .ok()
        .and_then(|()| u64::try_from(period_hns).ok())
        .map_or(Duration::ZERO, |hns| Duration::from_nanos(hns * 100));
    Ok(Initialised {
        client,
        wave,
        period,
    })
}

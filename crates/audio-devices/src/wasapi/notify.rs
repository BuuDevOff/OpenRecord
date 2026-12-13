//! Device notifications: an `IMMNotificationClient` registered by a
//! small thread that owns the enumerator and the client for the life of
//! the subscription.
//!
//! The callbacks run on a system thread and must not block: they turn
//! each notification into an [`AudioDeviceEvent`] and `try_send` it. A
//! full channel sets the "missed" flag so the engine rescans.

// `#[implement]` generates `#[inline(always)]` conversions.
#![allow(clippy::inline_always)]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;

use ::windows::core::PCWSTR;
use ::windows::Win32::Foundation::PROPERTYKEY;
use ::windows::Win32::Media::Audio::{
    eCapture, eCommunications, eConsole, eMultimedia, eRender, EDataFlow, ERole,
    IMMNotificationClient, IMMNotificationClient_Impl, PKEY_AudioEngine_DeviceFormat, DEVICE_STATE,
};
use crossbeam_channel::{Sender, TrySendError};
use openrecord_application::ports::audio::{
    AudioDeviceError, AudioDeviceEvent, AudioDeviceSubscription, AudioEndpointId, AudioFlow,
    DeviceRole,
};

use super::backend_error;
use super::com::ComScope;
use super::enumerate::{create_enumerator, endpoint_state};

#[windows_core::implement(IMMNotificationClient)]
struct Client {
    events: Sender<AudioDeviceEvent>,
    missed: Arc<AtomicBool>,
}

impl Client {
    fn send(&self, event: AudioDeviceEvent) {
        if let Err(TrySendError::Full(_)) = self.events.try_send(event) {
            self.missed.store(true, Ordering::Relaxed);
        }
    }
}

fn endpoint_id(id: PCWSTR) -> Option<AudioEndpointId> {
    if id.is_null() {
        return None;
    }
    // SAFETY: a non-null id from the notification is a NUL-terminated
    // string valid for the duration of the callback; it is copied out.
    unsafe { id.to_string() }.ok().map(AudioEndpointId::new)
}

fn flow(flow: EDataFlow) -> Option<AudioFlow> {
    if flow == eRender {
        Some(AudioFlow::Render)
    } else if flow == eCapture {
        Some(AudioFlow::Capture)
    } else {
        None
    }
}

fn role(role: ERole) -> Option<DeviceRole> {
    if role == eConsole {
        Some(DeviceRole::Console)
    } else if role == eMultimedia {
        Some(DeviceRole::Multimedia)
    } else if role == eCommunications {
        Some(DeviceRole::Communications)
    } else {
        None
    }
}

impl IMMNotificationClient_Impl for Client_Impl {
    fn OnDeviceStateChanged(
        &self,
        id: &PCWSTR,
        state: DEVICE_STATE,
    ) -> ::windows::core::Result<()> {
        if let Some(id) = endpoint_id(*id) {
            self.send(AudioDeviceEvent::StateChanged {
                id,
                state: endpoint_state(state),
            });
        }
        Ok(())
    }

    fn OnDeviceAdded(&self, id: &PCWSTR) -> ::windows::core::Result<()> {
        if let Some(id) = endpoint_id(*id) {
            self.send(AudioDeviceEvent::Added(id));
        }
        Ok(())
    }

    fn OnDeviceRemoved(&self, id: &PCWSTR) -> ::windows::core::Result<()> {
        if let Some(id) = endpoint_id(*id) {
            self.send(AudioDeviceEvent::Removed(id));
        }
        Ok(())
    }

    fn OnDefaultDeviceChanged(
        &self,
        data_flow: EDataFlow,
        device_role: ERole,
        id: &PCWSTR,
    ) -> ::windows::core::Result<()> {
        if let (Some(flow), Some(role)) = (flow(data_flow), role(device_role)) {
            self.send(AudioDeviceEvent::DefaultChanged {
                flow,
                role,
                id: endpoint_id(*id),
            });
        }
        Ok(())
    }

    fn OnPropertyValueChanged(
        &self,
        id: &PCWSTR,
        key: &PROPERTYKEY,
    ) -> ::windows::core::Result<()> {
        // Only the shared-mode format matters: streams on the endpoint are
        // invalidated and must be reopened.
        if *key == PKEY_AudioEngine_DeviceFormat {
            if let Some(id) = endpoint_id(*id) {
                self.send(AudioDeviceEvent::FormatChanged(id));
            }
        }
        Ok(())
    }
}

/// A registered notification client; dropping it unregisters.
#[derive(Debug)]
pub(crate) struct WasapiSubscription {
    stop: Option<Sender<()>>,
    thread: Option<JoinHandle<()>>,
    missed: Arc<AtomicBool>,
}

impl AudioDeviceSubscription for WasapiSubscription {
    fn take_missed_events(&self) -> bool {
        self.missed.swap(false, Ordering::Relaxed)
    }
}

impl Drop for WasapiSubscription {
    fn drop(&mut self) {
        // Waking the thread makes it unregister before it exits.
        drop(self.stop.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Register for device notifications delivered on `events`.
pub(crate) fn subscribe(
    events: Sender<AudioDeviceEvent>,
) -> Result<WasapiSubscription, AudioDeviceError> {
    let missed = Arc::new(AtomicBool::new(false));
    let (stop_tx, stop_rx) = crossbeam_channel::bounded::<()>(0);
    let (reply_tx, reply_rx) = crossbeam_channel::bounded(1);
    let client_missed = Arc::clone(&missed);
    let thread = std::thread::Builder::new()
        .name("openrecord-audio-notify".into())
        .spawn(move || {
            let com = match ComScope::mta() {
                Ok(com) => com,
                Err(code) => {
                    let _ = reply_tx.send(Err(AudioDeviceError::Backend {
                        backend: super::BACKEND_ID,
                        message: format!("CoInitializeEx failed: {code}"),
                    }));
                    return;
                }
            };
            let registered = create_enumerator().and_then(|enumerator| {
                let client: IMMNotificationClient = Client {
                    events,
                    missed: client_missed,
                }
                .into();
                // SAFETY: valid enumerator and client; the client stays
                // alive until it is unregistered below.
                unsafe { enumerator.RegisterEndpointNotificationCallback(&client) }
                    .map_err(|e| backend_error("register for device notifications", &e))?;
                Ok((enumerator, client))
            });
            match registered {
                Ok((enumerator, client)) => {
                    let _ = reply_tx.send(Ok(()));
                    // Wait until the subscription is dropped.
                    let _ = stop_rx.recv();
                    // SAFETY: same enumerator and client as registered.
                    let _ = unsafe { enumerator.UnregisterEndpointNotificationCallback(&client) };
                    drop(client);
                    drop(enumerator);
                }
                Err(error) => {
                    let _ = reply_tx.send(Err(error));
                }
            }
            drop(com);
        })
        .map_err(|e| AudioDeviceError::Backend {
            backend: super::BACKEND_ID,
            message: format!("cannot spawn the notification thread: {e}"),
        })?;
    let mut subscription = WasapiSubscription {
        stop: Some(stop_tx),
        thread: Some(thread),
        missed,
    };
    match reply_rx.recv() {
        Ok(Ok(())) => Ok(subscription),
        Ok(Err(error)) => Err(error),
        Err(_) => {
            subscription.stop = None;
            Err(AudioDeviceError::Backend {
                backend: super::BACKEND_ID,
                message: "the notification thread exited".into(),
            })
        }
    }
}

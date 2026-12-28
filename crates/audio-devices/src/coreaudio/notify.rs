//! Device notifications (macOS): devices that come and go, the defaults,
//! and the rate of each device.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use crossbeam_channel::{Sender, TrySendError};
use objc2_core_audio::{
    kAudioDevicePropertyNominalSampleRate, kAudioHardwarePropertyDefaultInputDevice,
    kAudioHardwarePropertyDefaultOutputDevice, kAudioHardwarePropertyDevices,
};
use openrecord_application::ports::audio::{
    AudioDeviceError, AudioDeviceEvent, AudioDeviceSubscription, AudioEndpointId, AudioFlow,
    DeviceRole,
};

use super::enumerate::{default_device, endpoints, find, uid};
use super::property::{global, Watch, SYSTEM};
use crate::mac_audio::{endpoint_id, parse_endpoint};

#[derive(Debug)]
struct Inner {
    events: Sender<AudioDeviceEvent>,
    missed: AtomicBool,
    /// The endpoints there are, each with the watch on its rate.
    known: Mutex<BTreeMap<AudioEndpointId, Option<Watch>>>,
}

impl Inner {
    fn send(&self, event: AudioDeviceEvent) {
        if let Err(TrySendError::Full(_)) = self.events.try_send(event) {
            self.missed.store(true, Ordering::Relaxed);
        }
    }

    fn default_changed(&self, flow: AudioFlow) {
        let id = default_device(flow)
            .and_then(|device| uid(device).ok())
            .map(|uid| endpoint_id(&uid, flow));
        // One default on macOS, for every role.
        for role in [
            DeviceRole::Console,
            DeviceRole::Multimedia,
            DeviceRole::Communications,
        ] {
            self.send(AudioDeviceEvent::DefaultChanged {
                flow,
                role,
                id: id.clone(),
            });
        }
    }

    /// Say which endpoints came and went since the last time.
    fn devices_changed(self: &Arc<Self>, say: bool) {
        let Ok(now) = endpoints() else {
            self.missed.store(true, Ordering::Relaxed);
            return;
        };
        let mut gone = Vec::new();
        let mut events = Vec::new();
        {
            let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
            let left: Vec<AudioEndpointId> = known
                .keys()
                .filter(|id| !now.iter().any(|endpoint| endpoint.id == **id))
                .cloned()
                .collect();
            for id in left {
                gone.push(known.remove(&id));
                events.push(AudioDeviceEvent::Removed(id));
            }
            for endpoint in now {
                if !known.contains_key(&endpoint.id) {
                    known.insert(endpoint.id.clone(), self.watch_rate(&endpoint.id));
                    events.push(AudioDeviceEvent::Added(endpoint.id));
                }
            }
        }
        // Outside the lock, which a callback on its way may want.
        drop(gone);
        if say {
            for event in events {
                self.send(event);
            }
        }
    }

    fn watch_rate(self: &Arc<Self>, id: &AudioEndpointId) -> Option<Watch> {
        let (_, flow) = parse_endpoint(id)?;
        let device = find(id, flow).ok()?;
        let inner = Arc::downgrade(self);
        let id = id.clone();
        Watch::new(
            device,
            global(kAudioDevicePropertyNominalSampleRate),
            move || {
                if let Some(inner) = Weak::upgrade(&inner) {
                    inner.send(AudioDeviceEvent::FormatChanged(id.clone()));
                }
            },
        )
        .ok()
    }
}

/// Watches the devices until dropped.
#[derive(Debug)]
pub struct Subscription {
    _watches: [Watch; 3],
    inner: Arc<Inner>,
}

impl AudioDeviceSubscription for Subscription {
    fn take_missed_events(&self) -> bool {
        self.inner.missed.swap(false, Ordering::Relaxed)
    }
}

/// Send what happens to the devices on `events`.
pub fn subscribe(events: Sender<AudioDeviceEvent>) -> Result<Subscription, AudioDeviceError> {
    let inner = Arc::new(Inner {
        events,
        missed: AtomicBool::new(false),
        known: Mutex::new(BTreeMap::new()),
    });
    let on = |selector, act: fn(&Arc<Inner>)| {
        let inner = Arc::downgrade(&inner);
        Watch::new(SYSTEM, global(selector), move || {
            if let Some(inner) = inner.upgrade() {
                act(&inner);
            }
        })
        .map_err(|status| status.during("watch the audio devices"))
    };
    // What is there now, before anything can change it.
    inner.devices_changed(false);
    let watches = [
        on(kAudioHardwarePropertyDevices, |inner| {
            inner.devices_changed(true);
        })?,
        on(kAudioHardwarePropertyDefaultOutputDevice, |inner| {
            inner.default_changed(AudioFlow::Render);
        })?,
        on(kAudioHardwarePropertyDefaultInputDevice, |inner| {
            inner.default_changed(AudioFlow::Capture);
        })?,
    ];
    // A device that came while the watches were made.
    inner.devices_changed(true);
    Ok(Subscription {
        _watches: watches,
        inner,
    })
}

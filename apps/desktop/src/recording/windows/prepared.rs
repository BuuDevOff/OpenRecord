//! What a launcher records with, kept from one start to the next
//! (ADR-0060 section 4).
//!
//! The probe runs once. A GPU reset, a driver update or an unplugged GPU
//! removes the device for good, and nothing opens on it again: the next
//! start probes again and records on a new device. A running pipeline is
//! never moved: it ends with its device, and only a start, which the user
//! asks for, replaces it. While no device can be made (the driver is still
//! being installed), the lost one is kept, so that start fails and the
//! next one tries again.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tracing::warn;

use super::Prepared;

/// The [`Prepared`] of a launcher. Clones share it: the canvases beside
/// the program record on the program's device.
#[derive(Debug, Clone, Default)]
pub(super) struct PreparedSlot(Arc<Slot>);

#[derive(Debug, Default)]
struct Slot {
    kept: Mutex<Option<Arc<Prepared>>>,
    /// Held while probing, so that two starts never probe at once and
    /// [`PreparedSlot::get`] never waits for a probe.
    probing: Mutex<()>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl PreparedSlot {
    /// What was prepared last, lost or not; never waits for a probe.
    pub(super) fn get(&self) -> Option<Arc<Prepared>> {
        lock(&self.0.kept).clone()
    }

    /// Keep `prepared` from now on.
    pub(super) fn keep(&self, prepared: Prepared) -> Arc<Prepared> {
        let prepared = Arc::new(prepared);
        *lock(&self.0.kept) = Some(Arc::clone(&prepared));
        prepared
    }

    /// What was prepared last, or what `prepare` makes the first time;
    /// waits for a probe only then.
    pub(super) fn get_or_prepare(&self, prepare: impl FnOnce() -> Prepared) -> Arc<Prepared> {
        self.get()
            .unwrap_or_else(|| self.usable(prepare, |_| false))
    }

    /// What a pipeline starts with now: as
    /// [`get_or_prepare`](Self::get_or_prepare), and prepared again when
    /// the device kept was lost since.
    pub(super) fn for_start(&self, prepare: impl FnOnce() -> Prepared) -> Arc<Prepared> {
        self.usable(prepare, is_lost)
    }

    fn usable(
        &self,
        prepare: impl FnOnce() -> Prepared,
        lost: impl FnOnce(&Prepared) -> bool,
    ) -> Arc<Prepared> {
        let _probing = lock(&self.0.probing);
        let Some(kept) = self.get() else {
            return self.keep(prepare());
        };
        if !lost(&kept) {
            return kept;
        }
        warn!("the GPU device was lost: this start makes a new one");
        let fresh = prepare();
        if fresh.device.is_none() {
            warn!("no GPU device can be made yet");
            return kept;
        }
        self.keep(fresh)
    }
}

/// Whether the device of `prepared` was removed, hung or reset.
fn is_lost(prepared: &Prepared) -> bool {
    prepared
        .device
        .as_ref()
        .is_some_and(|device| device.removed_reason().is_err())
}

#[cfg(test)]
mod tests {
    use openrecord_gpu::d3d11::{AdapterPreference, D3d11Device};

    use super::super::super::plan::VideoPath;
    use super::super::DisplayBackend;
    use super::*;

    /// As probed on a machine with NVENC, on a WARP device of its own.
    fn on_a_device() -> Prepared {
        let device = D3d11Device::create(AdapterPreference::Warp).expect("WARP ships with Windows");
        Prepared {
            path: VideoPath::NvencH264,
            device: Some(device),
            display: DisplayBackend::Duplication,
            nvenc: None,
        }
    }

    fn without_a_device() -> Prepared {
        Prepared {
            path: VideoPath::SoftwareAv1,
            device: None,
            display: DisplayBackend::Duplication,
            nvenc: None,
        }
    }

    fn never() -> Prepared {
        panic!("probed again")
    }

    #[test]
    fn a_working_device_is_probed_once() {
        let slot = PreparedSlot::default();
        assert!(slot.get().is_none());
        let first = slot.for_start(on_a_device);
        assert!(Arc::ptr_eq(&first, &slot.for_start(never)));
        assert!(Arc::ptr_eq(&first, &slot.get_or_prepare(never)));
        // The software path has no device to lose.
        let software = PreparedSlot::default();
        let first = software.for_start(without_a_device);
        assert!(Arc::ptr_eq(&first, &software.for_start(never)));
    }

    /// Direct3D 11 has no call that removes a device, so the loss is told.
    #[test]
    fn a_start_after_the_device_was_lost_has_a_new_one_shared_by_every_canvas() {
        let slot = PreparedSlot::default();
        let beside = slot.clone();
        let lost = slot.for_start(on_a_device);
        let fresh = slot.usable(on_a_device, |_| true);
        assert!(!Arc::ptr_eq(
            fresh.device.as_ref().unwrap(),
            lost.device.as_ref().unwrap()
        ));
        assert!(Arc::ptr_eq(&fresh, &beside.for_start(never)));
    }

    #[test]
    fn while_no_device_can_be_made_every_start_tries_again() {
        let slot = PreparedSlot::default();
        let lost = slot.for_start(on_a_device);
        let still = slot.usable(without_a_device, |_| true);
        assert!(Arc::ptr_eq(&still, &lost), "never the software path");
        let fresh = slot.usable(on_a_device, |_| true);
        assert!(!Arc::ptr_eq(&fresh, &lost));
        assert!(Arc::ptr_eq(&fresh, &slot.for_start(never)));
    }
}

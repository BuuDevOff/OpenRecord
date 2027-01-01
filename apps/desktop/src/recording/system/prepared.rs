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

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use openrecord_application::ports::graphics_cards::GraphicsCardId;
use openrecord_application::services::encoder_settings::encoder_choice::PassedOver;
use tracing::{error, info, warn};

use super::encoder_retry::{Asked, Refusals};
use super::Prepared;
use crate::recording::graphics::{self, AdapterPreference, Device};

/// A device what is prepared runs on. An empty one takes about 8 MiB of the
/// card's memory and is made in some 25 ms, so it is kept while an output
/// runs, or is about to, and made again for the next one (ADR-0440).
/// Clones share it, and everyone who asks while it lives gets the same one:
/// what one pipeline draws is read by the others.
#[derive(Debug, Clone)]
pub(super) struct KeptDevice(Arc<Shared>);

#[derive(Debug)]
struct Shared {
    adapter: AdapterPreference,
    /// Whether WARP serves when `adapter` makes none.
    or_warp: bool,
    now: Mutex<Now>,
}

#[derive(Debug, Default)]
struct Now {
    made: Weak<Device>,
    /// The device, while it is kept without a user.
    held: Option<Arc<Device>>,
    /// Whether the next one made is kept.
    holds: bool,
    /// Whether Direct3D 11 made none the last time.
    refused: bool,
}

/// A device on `adapter`, or WARP's where it makes none; `None` when
/// Direct3D 11 makes none at all.
pub(super) fn device_or_warp(adapter: AdapterPreference) -> Option<Arc<Device>> {
    graphics::card_device(adapter)
        .or_else(|error| {
            info!(%error, "no Direct3D 11 adapter: scenes are composed by WARP");
            Device::create(AdapterPreference::Warp)
        })
        .inspect_err(|error| error!(%error, "no Direct3D 11 device composes the scene"))
        .ok()
}

impl Default for KeptDevice {
    fn default() -> Self {
        Self::on(AdapterPreference::Default)
    }
}

/// `device`, made already on the adapter it says.
impl From<Arc<Device>> for KeptDevice {
    fn from(device: Arc<Device>) -> Self {
        let adapter = device.adapter();
        let on = if adapter.software {
            AdapterPreference::Warp
        } else {
            AdapterPreference::Adapter(adapter.luid)
        };
        Self::made(device, on)
    }
}

impl KeptDevice {
    /// A device that composes scenes on `adapter`, or on WARP (ADR-0321):
    /// not made yet, nor by a probe or a status.
    pub(super) fn on(adapter: AdapterPreference) -> Self {
        Self::new(adapter, true, Now::default())
    }

    /// `device`, made on `adapter`, and kept until it [rests](Self::rest).
    pub(super) fn made(device: Arc<Device>, adapter: AdapterPreference) -> Self {
        let now = Now {
            made: Arc::downgrade(&device),
            held: Some(device),
            holds: true,
            refused: false,
        };
        Self::new(adapter, false, now)
    }

    fn new(adapter: AdapterPreference, or_warp: bool, now: Now) -> Self {
        Self(Arc::new(Shared {
            adapter,
            or_warp,
            now: Mutex::new(now),
        }))
    }

    /// The device, made when nobody has it; `None` when Direct3D 11 makes
    /// none now.
    pub(super) fn get(&self) -> Option<Arc<Device>> {
        let mut now = lock(&self.0.now);
        let device = now.made.upgrade().or_else(|| {
            let made = if self.0.or_warp {
                device_or_warp(self.0.adapter)
            } else {
                graphics::card_device(self.0.adapter)
                    .inspect_err(|error| warn!(%error, "the encoder's card makes no device"))
                    .ok()
            };
            now.refused = made.is_none();
            now.made = made.as_ref().map_or_else(Weak::new, Arc::downgrade);
            made
        });
        if now.holds {
            now.held.clone_from(&device);
        }
        device
    }

    /// Keep the device from when it is made until it [rests](Self::rest).
    fn hold(&self) {
        let mut now = lock(&self.0.now);
        now.holds = true;
        now.held = now.made.upgrade();
    }

    /// Give back the memory the driver keeps for a pipeline, and the
    /// device with it once its last user drops it.
    fn rest(&self) {
        let mut now = lock(&self.0.now);
        now.holds = false;
        now.held = None;
        if let Some(device) = now.made.upgrade() {
            device.trim();
        }
    }

    /// Whether a scene is composed here, as far as is known without
    /// making the device.
    pub(super) fn may_compose(&self) -> bool {
        !lock(&self.0.now).refused
    }

    /// Whether the device made was removed, hung or reset.
    fn is_lost(&self) -> bool {
        let device = lock(&self.0.now).made.upgrade();
        device.is_some_and(|device| device.removed_reason().is_err())
    }
}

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
    /// Whether a start tried the encoder of what is kept.
    proven: AtomicBool,
    /// The card chosen when what is kept was prepared (ADR-0345).
    card: Mutex<Option<GraphicsCardId>>,
    /// The encoder that did not open, and what runs instead (ADR-0350).
    refusals: Mutex<Option<Refusals>>,
    users: Arc<Users>,
}

/// The pipelines that run on what a program prepared, those of the slots
/// made [beside](PreparedSlot::beside) its own included.
#[derive(Debug, Default)]
struct Users {
    /// Held by each of them.
    running: Arc<()>,
}

/// How long after the last pipeline ended its memory is given back: its
/// encoder and its captures close on threads of their own, and an output
/// often starts right after another.
const REST_AFTER: Duration = Duration::from_secs(2);

/// Held by each pipeline that runs on what a slot keeps. Once the last one
/// is dropped, the driver gives its spare memory back: about 160 MiB after
/// a 1080p recording on an NVIDIA card.
#[derive(Debug)]
pub(super) struct InUse {
    slot: PreparedSlot,
    /// Taken as it is dropped.
    running: Option<Arc<()>>,
}

impl Drop for InUse {
    fn drop(&mut self) {
        self.running = None;
        if self.slot.is_in_use() {
            return;
        }
        let slot = self.slot.clone();
        let rest = move || {
            std::thread::sleep(REST_AFTER);
            slot.rest();
        };
        let thread = std::thread::Builder::new().name("graphics-rest".to_owned());
        if let Err(error) = thread.spawn(rest) {
            warn!(%error, "the graphics driver keeps its spare memory");
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl PreparedSlot {
    /// What was prepared last, lost or not; never waits for a probe.
    pub(super) fn get(&self) -> Option<Arc<Prepared>> {
        lock(&self.0.kept).clone()
    }

    /// A slot of its own that keeps `prepared`, made on the device this one
    /// keeps: a pipeline that runs on either holds the card of both, so
    /// that an output never leaves the card of the one it joins.
    pub(super) fn beside(&self, prepared: Prepared) -> Self {
        Self(Arc::new(Slot {
            kept: Mutex::new(Some(Arc::new(prepared))),
            card: Mutex::new(self.card()),
            users: Arc::clone(&self.0.users),
            ..Slot::default()
        }))
    }

    /// Keep `prepared` from now on.
    pub(super) fn keep(&self, prepared: Prepared) -> Arc<Prepared> {
        let prepared = Arc::new(prepared);
        *lock(&self.0.kept) = Some(Arc::clone(&prepared));
        prepared
    }

    /// What is prepared next is for `card`, the one chosen.
    pub(super) fn serves(&self, card: Option<GraphicsCardId>) {
        *lock(&self.0.card) = card;
    }

    /// The card what is kept was prepared for.
    pub(super) fn card(&self) -> Option<GraphicsCardId> {
        *lock(&self.0.card)
    }

    /// Held by a pipeline while it runs on what is kept.
    pub(super) fn in_use(&self) -> InUse {
        InUse {
            slot: self.clone(),
            running: Some(Arc::clone(&self.0.users.running)),
        }
    }

    /// Whether a pipeline runs on what is kept.
    pub(super) fn is_in_use(&self) -> bool {
        Arc::strong_count(&self.0.users.running) > 1
    }

    /// Whether the next start leaves what is kept for the card `chosen`;
    /// never waits for a probe.
    pub(super) fn is_left_for(&self, chosen: Option<GraphicsCardId>) -> bool {
        self.card() != chosen && self.get().is_some() && !self.is_in_use()
    }

    /// Give back the memory the driver keeps for a pipeline, unless one
    /// runs again. Whether anything was asked to.
    fn rest(&self) -> bool {
        let _probing = lock(&self.0.probing);
        if self.is_in_use() {
            return false;
        }
        let Some(kept) = self.get() else {
            return false;
        };
        kept.rest();
        info!("nothing records: the graphics driver gave its spare memory back");
        true
    }

    /// Drop what is kept when it was prepared for another card than
    /// `chosen`, or for want of it and it `is_back`: the next look or start
    /// prepares again. Not while a pipeline runs on it: an output that
    /// joins it needs what it runs on.
    pub(super) fn leave_other_card(
        &self,
        chosen: Option<GraphicsCardId>,
        is_back: impl FnOnce() -> bool,
    ) {
        let _probing = lock(&self.0.probing);
        let Some(kept) = self.get() else {
            return;
        };
        if self.is_in_use() {
            return;
        }
        let missed = kept.passed.contains(&PassedOver::ChosenCardMissing);
        if self.card() == chosen && !(missed && is_back()) {
            return;
        }
        info!("another graphics card is used from this start on");
        self.0.proven.store(false, Ordering::Release);
        *lock(&self.0.refusals) = None;
        *lock(&self.0.kept) = None;
    }

    /// What was prepared last, or what `prepare` makes the first time;
    /// waits for a probe only then.
    pub(super) fn get_or_prepare(&self, prepare: impl FnOnce() -> Prepared) -> Arc<Prepared> {
        if let Some(kept) = self.get() {
            return kept;
        }
        let prepared = self.usable(prepare, |_| false);
        // A look alone: the device waits for a start.
        self.rest();
        prepared
    }

    /// What a pipeline starts with now: as
    /// [`get_or_prepare`](Self::get_or_prepare), and prepared again when
    /// the device kept was lost since. The first start also has `prove`
    /// try the encoder, and keeps what it gives instead when it fails.
    pub(super) fn for_start(
        &self,
        prepare: impl FnOnce() -> Prepared,
        prove: impl FnOnce(&Prepared) -> Option<Prepared>,
    ) -> Arc<Prepared> {
        self.for_ask(prepare, prove, |_| None, |_, _| None)
    }

    /// As [`for_start`](Self::for_start), but an encoder that did not open
    /// is tried again by `retry` when `ask` says that it is asked something
    /// it was not asked yet, unless a pipeline runs on what is kept
    /// (ADR-0350).
    pub(super) fn for_ask(
        &self,
        prepare: impl FnOnce() -> Prepared,
        prove: impl FnOnce(&Prepared) -> Option<Prepared>,
        ask: impl FnOnce(&Prepared) -> Option<Asked>,
        retry: impl FnOnce(&Prepared, &Asked) -> Option<Prepared>,
    ) -> Arc<Prepared> {
        let prepared = self.usable(prepare, |kept| !kept.hold() || is_lost(kept));
        let _probing = lock(&self.0.probing);
        if !self.0.proven.swap(true, Ordering::AcqRel) {
            return match prove(&prepared) {
                Some(other) => self.give_way(&prepared, ask, other),
                None => prepared,
            };
        }
        let kept = self.get().unwrap_or(prepared);
        if self.is_in_use() {
            return kept;
        }
        let mut refusals = lock(&self.0.refusals);
        let Some(refusals) = refusals.as_mut() else {
            return kept;
        };
        let Some(asked) = ask(refusals.first()) else {
            return kept;
        };
        let runs = refusals.answer(asked, retry);
        *lock(&self.0.kept) = Some(Arc::clone(&runs));
        runs.hold();
        runs
    }

    /// Keep `other` instead of `refused`, whose encoder did not open for
    /// what `ask` says.
    fn give_way(
        &self,
        refused: &Arc<Prepared>,
        ask: impl FnOnce(&Prepared) -> Option<Asked>,
        other: Prepared,
    ) -> Arc<Prepared> {
        let other = self.keep(other);
        other.hold();
        let mut refusals = lock(&self.0.refusals);
        let refusals = refusals.get_or_insert_with(|| Refusals::of(Arc::clone(refused)));
        if let Some(asked) = ask(refusals.first()) {
            refusals.note(asked, Arc::clone(&other));
        }
        other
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
        // An encoder left out because it did not open gets another trial
        // on the new device.
        let another = fresh.path != kept.path && kept.choice().after_refusal().is_none();
        // The card chosen went with its device: the automatic choice serves
        // until it is back (ADR-0345).
        let gone = fresh.passed.contains(&PassedOver::ChosenCardMissing);
        if !gone && kept.device.is_some() && (fresh.device.is_none() || another) {
            warn!("the GPU encoder in use cannot be opened again yet");
            return kept;
        }
        self.0.proven.store(false, Ordering::Release);
        *lock(&self.0.refusals) = None;
        self.keep(fresh)
    }

    /// Replace `refused`, whose encoder did not open, by what `next` gives
    /// instead, for this start and every later one that asks the same,
    /// which `ask` says. A canvas that replaced it meanwhile is followed.
    pub(super) fn replace(
        &self,
        refused: &Arc<Prepared>,
        ask: impl FnOnce(&Prepared) -> Option<Asked>,
        next: impl FnOnce(&Prepared) -> Option<Prepared>,
    ) -> Option<Arc<Prepared>> {
        let _probing = lock(&self.0.probing);
        match self.get() {
            Some(kept) if !Arc::ptr_eq(&kept, refused) => Some(kept),
            _ => next(refused).map(|other| self.give_way(refused, ask, other)),
        }
    }
}

impl Prepared {
    /// Keep the devices for an output about to start; whether that of the
    /// path is there.
    pub(super) fn hold(&self) -> bool {
        self.scene_device.hold();
        self.device.as_ref().is_none_or(|device| {
            device.hold();
            device.get().is_some()
        })
    }

    /// Give the devices back until the next output.
    fn rest(&self) {
        for device in self.device.iter().chain([&self.scene_device]) {
            device.rest();
        }
    }
}

/// Whether the device of `prepared` was removed, hung or reset.
fn is_lost(prepared: &Prepared) -> bool {
    let devices = prepared.device.iter().chain([&prepared.scene_device]);
    devices.into_iter().any(KeptDevice::is_lost)
}

#[cfg(test)]
mod tests {
    use super::super::super::plan::VideoPath;
    use openrecord_application::ports::encoding::BackendKind;

    use super::super::DisplayBackend;
    use super::*;

    /// As probed on a machine with NVENC, on a WARP device of its own.
    fn on_a_device() -> Prepared {
        let device = Device::create(AdapterPreference::Warp).expect("WARP ships with Windows");
        Prepared {
            path: VideoPath::NvencH264,
            device: Some(device.into()),
            display: DisplayBackend::IN_TESTS,
            encoder: None,
            scene_device: KeptDevice::on(AdapterPreference::Warp),
            passed: Vec::new(),
        }
    }

    /// ADR-0475 shares the device of a card; a computer with no card, or
    /// whose card makes no device (a virtual machine, a remote session),
    /// records as before: the same refusal as a device of its own gave,
    /// then WARP where the scene may be composed by it.
    #[cfg(windows)]
    #[test]
    fn a_card_that_makes_no_device_is_refused_as_before_and_warp_composes() {
        // No adapter has this identifier.
        const NOWHERE: i64 = 0x7fff_ffff_0000_0001;
        for card in [
            AdapterPreference::Adapter(NOWHERE),
            AdapterPreference::Video(NOWHERE),
        ] {
            let before = Device::create(card).map(|device| device.id());
            let now = graphics::card_device(card).map(|device| device.id());
            assert!(before.is_err(), "{card:?}");
            assert_eq!(now, before, "{card:?}");
            // Refused twice the same way: nothing was kept of the first try.
            assert_eq!(
                graphics::card_device(card).map(|device| device.id()),
                before
            );

            let composed = device_or_warp(card).expect("WARP ships with Windows");
            assert!(composed.adapter().software, "{:?}", composed.adapter());
            // WARP is nobody else's: each asker has a device of its own.
            let other = device_or_warp(card).expect("WARP ships with Windows");
            assert_ne!(composed.id(), other.id());

            // The device kept for scenes falls back the same way.
            let kept = KeptDevice::on(card).get().expect("WARP ships with Windows");
            assert!(kept.adapter().software, "{:?}", kept.adapter());
        }
    }

    fn without_a_device() -> Prepared {
        Prepared {
            path: VideoPath::SoftwareAv1,
            device: None,
            display: DisplayBackend::IN_TESTS,
            encoder: None,
            scene_device: KeptDevice::on(AdapterPreference::Warp),
            passed: Vec::new(),
        }
    }

    fn never() -> Prepared {
        panic!("probed again")
    }

    #[test]
    fn a_working_device_is_probed_once() {
        let slot = PreparedSlot::default();
        assert!(slot.get().is_none());
        let first = slot.for_start(on_a_device, |_| None);
        assert!(Arc::ptr_eq(&first, &slot.for_start(never, |_| None)));
        assert!(Arc::ptr_eq(&first, &slot.get_or_prepare(never)));
        // The software path keeps its device too, once a scene made one.
        let software = PreparedSlot::default();
        let first = software.for_start(without_a_device, |_| None);
        assert!(Arc::ptr_eq(&first, &software.for_start(never, |_| None)));
        let device = first.scene_device.get().expect("WARP ships with Windows");
        assert!(first.scene_device.may_compose());
        let again = software.for_start(never, |_| None);
        assert!(Arc::ptr_eq(&device, &again.scene_device.get().unwrap()));
    }

    #[test]
    fn memory_is_given_back_only_while_no_pipeline_runs() {
        let slot = PreparedSlot::default();
        assert!(!slot.rest(), "nothing is kept");
        let kept = slot.for_start(on_a_device, |_| None);
        let (first, second) = (slot.in_use(), slot.in_use());
        assert!(!slot.rest(), "two pipelines run");
        drop(first);
        assert!(!slot.rest(), "one still runs");
        drop(second);
        assert!(slot.rest());
        // The next start runs on what was prepared, on a device made again.
        assert!(Arc::ptr_eq(&kept, &slot.for_start(never, |_| None)));
        assert!(kept.device().is_some());
    }

    /// The device of a card is kept by outputs only: a look gives it back,
    /// and everyone who asks while it lives gets the same one.
    #[test]
    fn the_device_lives_from_a_start_to_the_end_of_its_last_user() {
        let slot = PreparedSlot::default();
        let alive = |kept: &Prepared| {
            let device = kept.device.as_ref().unwrap();
            lock(&device.0.now).made.strong_count() > 0
        };
        let kept = slot.get_or_prepare(on_a_device);
        assert!(!alive(&kept), "a look keeps none");
        slot.for_start(never, |_| None);
        assert!(alive(&kept), "a start keeps one");
        let pipeline = (slot.in_use(), kept.device().unwrap());
        assert!(!slot.rest());
        let drawn = Arc::clone(&pipeline.1);
        drop(pipeline);
        assert!(slot.rest());
        assert!(alive(&kept), "a clip being saved still has it");
        assert!(Arc::ptr_eq(&drawn, &kept.device().unwrap()));
        drop(drawn);
        assert!(!alive(&kept));
    }

    /// A card that makes no device any more is a lost one.
    #[test]
    fn a_start_whose_device_cannot_be_made_again_prepares_again() {
        let slot = PreparedSlot::default();
        let gone = || Prepared {
            device: Some(KeptDevice::made(
                Device::create(AdapterPreference::Warp).expect("WARP ships with Windows"),
                AdapterPreference::Adapter(i64::MAX),
            )),
            ..on_a_device()
        };
        let lost = slot.get_or_prepare(gone);
        let fresh = slot.for_start(on_a_device, |_| None);
        assert!(!Arc::ptr_eq(&lost, &fresh));
        assert!(fresh.device().is_some());
    }

    #[test]
    fn a_lost_software_scene_device_is_made_again() {
        let slot = PreparedSlot::default();
        let lost = slot.for_start(without_a_device, |_| None);
        let device = lost.scene_device.get().unwrap();
        let fresh = slot.usable(without_a_device, |_| true);
        assert!(!Arc::ptr_eq(&fresh, &lost));
        assert!(!Arc::ptr_eq(&device, &fresh.scene_device.get().unwrap()));
    }

    /// Direct3D 11 has no call that removes a device, so the loss is told.
    #[test]
    fn a_start_after_the_device_was_lost_has_a_new_one_shared_by_every_canvas() {
        let slot = PreparedSlot::default();
        let beside = slot.clone();
        let lost = slot.for_start(on_a_device, |_| None);
        let fresh = slot.usable(on_a_device, |_| true);
        assert!(!Arc::ptr_eq(
            &fresh.device().unwrap(),
            &lost.device().unwrap()
        ));
        assert!(Arc::ptr_eq(&fresh, &beside.for_start(never, |_| None)));
    }

    #[test]
    fn while_no_device_can_be_made_every_start_tries_again() {
        let slot = PreparedSlot::default();
        let lost = slot.for_start(on_a_device, |_| None);
        let still = slot.usable(without_a_device, |_| true);
        assert!(Arc::ptr_eq(&still, &lost), "never the software path");
        // Nor another encoder, while the driver of this one is replaced.
        let other = || Prepared {
            path: VideoPath::SystemH264 { hardware: false },
            ..on_a_device()
        };
        assert!(Arc::ptr_eq(&slot.usable(other, |_| true), &lost));
        let fresh = slot.usable(on_a_device, |_| true);
        assert!(!Arc::ptr_eq(&fresh, &lost));
        assert!(Arc::ptr_eq(&fresh, &slot.for_start(never, |_| None)));
    }

    /// A card whose encoder did not open lists it again after a lost GPU:
    /// the start takes the new device and gives that encoder another trial,
    /// whether Microsoft's encoder or rav1e replaced it (ADR-0330).
    #[test]
    fn a_device_lost_after_a_fallback_is_replaced_and_the_card_tried_again() {
        let card = || Prepared {
            path: VideoPath::SystemH264 { hardware: true },
            ..on_a_device()
        };
        let passed = vec![PassedOver::HardwareNotOpened(BackendKind::HardwareAmd)];
        let microsoft = Prepared {
            path: VideoPath::SystemH264 { hardware: false },
            passed: passed.clone(),
            ..on_a_device()
        };
        let rav1e = Prepared {
            passed,
            ..without_a_device()
        };
        for replacement in [microsoft, rav1e] {
            let slot = PreparedSlot::default();
            let lost = slot.for_start(card, |_| Some(replacement));
            let fresh = slot.usable(card, |_| true);
            assert!(!Arc::ptr_eq(&fresh, &lost));
            assert_eq!(fresh.path, card().path);
            let mut tried = false;
            slot.for_start(never, |_| {
                tried = true;
                None
            });
            assert!(tried, "the card's encoder is not used untried");
        }
    }

    /// The card chosen on the Advanced page: another choice, or a card that
    /// is back, is prepared again, and never what a pipeline runs on
    /// (ADR-0345).
    #[test]
    fn another_card_or_one_that_is_back_is_prepared_once_nothing_runs() {
        let card = GraphicsCardId {
            vendor_id: 1,
            device_id: 2,
            copy: 0,
        };
        let missing = || Prepared {
            passed: vec![PassedOver::ChosenCardMissing],
            ..on_a_device()
        };
        let slot = PreparedSlot::default();
        let on_card = || {
            slot.serves(Some(card));
            on_a_device()
        };
        let automatic = slot.for_start(on_a_device, |_| None);
        slot.leave_other_card(None, || panic!("it was not missing"));
        assert!(Arc::ptr_eq(&automatic, &slot.get().unwrap()));

        let pipeline = slot.in_use();
        slot.leave_other_card(Some(card), || true);
        assert!(Arc::ptr_eq(&automatic, &slot.get().unwrap()), "it runs");
        drop(pipeline);
        slot.leave_other_card(Some(card), || true);
        assert!(slot.get().is_none());

        // The card and its device are lost: the automatic choice serves,
        // whatever encoder it has, until the card is back.
        let chosen = slot.for_start(on_card, |_| None);
        let without = slot.usable(missing, |_| true);
        assert!(!Arc::ptr_eq(&chosen, &without));
        assert_eq!(without.passed, [PassedOver::ChosenCardMissing]);
        slot.leave_other_card(Some(card), || false);
        assert!(Arc::ptr_eq(&without, &slot.get().unwrap()), "still gone");
        slot.leave_other_card(Some(card), || true);
        assert!(slot.get().is_none(), "it is back");
    }

    /// The encoder is tried once, by the first start: an encoder that
    /// fails is replaced for every canvas, and a look at the program
    /// before then tries nothing.
    #[test]
    fn the_first_start_tries_the_encoder_and_keeps_what_replaces_it() {
        let slot = PreparedSlot::default();
        let beside = slot.clone();
        let looked = slot.get_or_prepare(on_a_device);
        assert_eq!(looked.path, VideoPath::NvencH264);
        let started = slot.for_start(never, |tried| {
            assert_eq!(tried.path, VideoPath::NvencH264);
            Some(without_a_device())
        });
        assert_eq!(started.path, VideoPath::SoftwareAv1);
        let again = beside.for_start(never, |_| panic!("tried again"));
        assert!(Arc::ptr_eq(&started, &again));
    }
}

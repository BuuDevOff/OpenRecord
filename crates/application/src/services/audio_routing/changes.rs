//! Telling views that the routing changed, and numbering gestures.
//!
//! Several views edit the same routing: the mixer's strips, the patchbay,
//! the Simple list and the routing matrix of Settings. Each shows its own
//! copy of the draft, so a view that stays open while another edits the
//! routing needs to know it should read the draft again. The service
//! keeps a **revision**, a number that grows by at least one after every
//! change of the draft, of the applied routing or of the presets, and a
//! view **watches** it ([`AudioRoutingService::watch`]): awaiting
//! [`RoutingWatch::changed`] resolves once the revision moved past what
//! the view last saw.
//!
//! Changes are coalesced: many edits while a view is busy wake it once,
//! with the latest revision, so a held key repeating thirty times a second
//! never queues thirty reads.
//!
//! The revision is bumped when the service's lock is released after the
//! state was borrowed mutably ([`Locked`]); every edit, undo, redo,
//! discard, preset or destination change goes through that lock, so
//! none is missed, including those added later. An access that borrowed
//! mutably without changing anything (an undo with nothing to undo) bumps
//! it too: a view then reads a draft equal to the one it shows, which
//! costs a read and nothing else.
//!
//! Gestures ([`EditGesture`]) are numbered by the service as well
//! ([`AudioRoutingService::new_gesture`]): two views numbering their own
//! from 1 would hand out the same number, and a drag in one view right
//! after a held key in another on the same node would be merged into one
//! undo step.

use std::future::Future;
use std::ops::{Deref, DerefMut};
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, Waker};

use super::{AudioRoutingService, EditGesture, Inner};

/// The revision and who waits for it to move. Shared with every
/// [`RoutingWatch`], so a watch does not keep the service alive.
#[derive(Debug, Default)]
pub(super) struct Changes {
    revision: AtomicU64,
    waiting: Mutex<Vec<Waker>>,
    gestures: AtomicU64,
}

impl Changes {
    fn waiting(&self) -> MutexGuard<'_, Vec<Waker>> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Move the revision on and wake every watch waiting for it.
    fn bump(&self) {
        self.revision.fetch_add(1, Ordering::SeqCst);
        let woken = std::mem::take(&mut *self.waiting());
        for waker in woken {
            waker.wake();
        }
    }

    fn revision(&self) -> u64 {
        self.revision.load(Ordering::SeqCst)
    }
}

/// The service's state, locked. Borrowing it mutably marks it changed;
/// the revision moves on once the lock is released.
pub(super) struct Locked<'a> {
    guard: Option<MutexGuard<'a, Inner>>,
    changes: &'a Changes,
    changed: bool,
}

impl<'a> Locked<'a> {
    pub(super) fn new(guard: MutexGuard<'a, Inner>, changes: &'a Changes) -> Self {
        Self {
            guard: Some(guard),
            changes,
            changed: false,
        }
    }
}

impl Deref for Locked<'_> {
    type Target = Inner;

    fn deref(&self) -> &Inner {
        // Only taken in `drop`.
        self.guard.as_ref().expect("locked until dropped")
    }
}

impl DerefMut for Locked<'_> {
    fn deref_mut(&mut self) -> &mut Inner {
        self.changed = true;
        self.guard.as_mut().expect("locked until dropped")
    }
}

impl Drop for Locked<'_> {
    fn drop(&mut self) {
        // Unlock first: a woken view reads the draft at once.
        drop(self.guard.take());
        if self.changed {
            self.changes.bump();
        }
    }
}

/// A view's watch on the routing's changes, from
/// [`AudioRoutingService::watch`].
#[derive(Debug, Clone)]
pub struct RoutingWatch {
    changes: Arc<Changes>,
    seen: u64,
}

impl RoutingWatch {
    /// The revision last seen: when the watch was made, or the one the
    /// last [`changed`](Self::changed) gave.
    #[must_use]
    pub fn seen(&self) -> u64 {
        self.seen
    }

    /// Wait until the routing changed since [`seen`](Self::seen), then
    /// give the new revision, which becomes the one seen. Changes made
    /// while nothing awaited are not lost: the next call resolves at
    /// once.
    pub fn changed(&mut self) -> Changed<'_> {
        Changed { watch: self }
    }
}

/// The future of [`RoutingWatch::changed`].
#[derive(Debug)]
pub struct Changed<'a> {
    watch: &'a mut RoutingWatch,
}

impl Future for Changed<'_> {
    type Output = u64;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<u64> {
        let watch = &mut *self.get_mut().watch;
        let changes = Arc::clone(&watch.changes);
        let ready = |watch: &mut RoutingWatch| {
            let now = changes.revision();
            (now != watch.seen).then(|| {
                watch.seen = now;
                now
            })
        };
        if let Some(now) = ready(watch) {
            return Poll::Ready(now);
        }
        {
            let mut waiting = changes.waiting();
            waiting.retain(|w| !w.will_wake(cx.waker()));
            waiting.push(cx.waker().clone());
        }
        // A change between the first look and the registration has
        // already woken everyone: look again.
        match ready(watch) {
            Some(now) => Poll::Ready(now),
            None => Poll::Pending,
        }
    }
}

impl AudioRoutingService {
    /// Watch the routing's changes from now on (see the module's
    /// documentation). Does not block: may be called on the UI thread.
    #[must_use]
    pub fn watch(&self) -> RoutingWatch {
        RoutingWatch {
            seen: self.changes.revision(),
            changes: Arc::clone(&self.changes),
        }
    }

    /// The routing's revision: it grows after every change. Does not
    /// block.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.changes.revision()
    }

    /// A gesture number no other call gave out, for edits that should
    /// make one undo step together ([`EditGesture`]). Numbers handed out
    /// here never meet those of another view, as numbers each view kept
    /// on its own would. Does not block: may be called on the UI thread.
    pub fn new_gesture(&self) -> EditGesture {
        // Starts high, away from the small numbers tests and older
        // callers give their own gestures.
        EditGesture((1 << 32) + self.changes.gestures.fetch_add(1, Ordering::Relaxed))
    }

    /// Apply the command `build` makes of the draft, as
    /// [`edit_with`](Self::edit_with) does, as part of `gesture`: edits
    /// under the same gesture, one after the other with nothing in
    /// between, make one undo step that goes back to before the first.
    /// The caller keeps one gesture for edits of the same things (the
    /// gains of the same links while a key is held), since the step's
    /// undo is the first edit's. `None` always adds a step.
    pub fn edit_with_gesture(
        &self,
        gesture: Option<EditGesture>,
        build: impl FnOnce(
            &mut openrecord_domain::audio_routing::RoutingDocument,
        ) -> Option<openrecord_domain::audio_routing::RoutingCommand>,
    ) -> Result<super::EditOutcome, super::AudioRoutingError> {
        self.edit_in(gesture.map(|g| (g, super::Gestured::Edit)), build)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicUsize;
    use std::task::Wake;

    use openrecord_domain::audio_routing::{NodeRef, RoutingCommand, Strip};

    use super::super::tests::rig;
    use super::*;

    /// A waker that counts its wakes.
    #[derive(Default)]
    struct Count(AtomicUsize);

    impl Wake for Count {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn poll(watch: &mut RoutingWatch, waker: &Arc<Count>) -> Poll<u64> {
        let waker = Waker::from(Arc::clone(waker));
        let mut cx = Context::from_waker(&waker);
        Pin::new(&mut watch.changed()).poll(&mut cx)
    }

    #[test]
    fn a_watch_wakes_once_for_many_edits_and_not_for_reads() {
        let rig = rig();
        let service = &rig.service;
        let mut watch = service.watch();
        let waker = Arc::new(Count::default());
        assert_eq!(poll(&mut watch, &waker), Poll::Pending);
        // Reads change nothing.
        let _ = (service.draft(), service.document(), service.can_undo());
        assert_eq!(waker.0.load(Ordering::SeqCst), 0);
        // Three edits: woken once, and the watch sees the last revision.
        let master = NodeRef::Bus(service.draft().master().unwrap().id);
        for gain in [0.5, 0.4, 0.3] {
            service
                .set_strip(
                    master,
                    Strip {
                        gain,
                        ..Strip::default()
                    },
                    None,
                )
                .unwrap();
        }
        assert_eq!(waker.0.load(Ordering::SeqCst), 1);
        assert_eq!(poll(&mut watch, &waker), Poll::Ready(service.revision()));
        assert_eq!(watch.seen(), service.revision());
        assert_eq!(poll(&mut watch, &waker), Poll::Pending);
    }

    #[test]
    fn every_kind_of_change_moves_the_revision_and_a_refused_one_does_not() {
        let rig = rig();
        let service = &rig.service;
        let master = NodeRef::Bus(service.draft().master().unwrap().id);
        let moved = |what: &str, change: &dyn Fn()| {
            let before = service.revision();
            change();
            assert!(service.revision() > before, "{what} moved nothing");
        };
        moved("an edit", &|| {
            service
                .set_strip(
                    master,
                    Strip {
                        muted: true,
                        ..Strip::default()
                    },
                    None,
                )
                .unwrap();
        });
        moved("an undo", &|| {
            service.undo().unwrap();
        });
        moved("a redo", &|| {
            service.redo().unwrap();
        });
        moved("a discarded draft", &|| service.discard_draft());
        moved("a saved preset", &|| {
            service.save_preset("Show").unwrap();
        });
        // A command that does not apply leaves the revision alone.
        let before = service.revision();
        let missing = NodeRef::Bus(openrecord_domain::audio_routing::BusId::from_raw(999));
        assert!(service
            .edit(&RoutingCommand::SetStrip {
                node: missing,
                strip: Strip::default(),
            })
            .is_err());
        assert_eq!(service.revision(), before);
    }

    #[test]
    fn a_change_made_before_the_await_is_not_lost() {
        let rig = rig();
        let mut watch = rig.service.watch();
        rig.service.save_preset("Early").unwrap();
        let waker = Arc::new(Count::default());
        assert_eq!(
            poll(&mut watch, &waker),
            Poll::Ready(rig.service.revision())
        );
    }

    #[test]
    fn gestures_never_repeat() {
        let rig = rig();
        let first = rig.service.new_gesture();
        let second = rig.service.new_gesture();
        assert_ne!(first, second);
        assert!(
            first.0 > u64::from(u32::MAX),
            "away from numbers kept by hand"
        );
    }

    #[test]
    fn edits_of_one_gesture_are_one_undo_step() {
        let rig = rig();
        let service = &rig.service;
        let master = service.draft().master().unwrap().id;
        let before = service.document();
        let gain_of = |service: &AudioRoutingService| {
            service
                .document()
                .bus(master)
                .map(|b| b.strip.gain)
                .unwrap()
        };
        let held = Some(service.new_gesture());
        for gain in [0.9, 0.8, 0.7] {
            service
                .edit_with_gesture(held, |_| {
                    Some(RoutingCommand::SetStrip {
                        node: NodeRef::Bus(master),
                        strip: Strip {
                            gain,
                            ..Strip::default()
                        },
                    })
                })
                .unwrap();
        }
        assert!((gain_of(service) - 0.7).abs() < f32::EPSILON);
        service.undo().unwrap();
        assert_eq!(service.document(), before, "one step for the gesture");
        assert!(!service.can_undo());
        // Without a gesture, each edit is a step.
        for gain in [0.9, 0.8] {
            service
                .edit_with_gesture(None, |_| {
                    Some(RoutingCommand::SetStrip {
                        node: NodeRef::Bus(master),
                        strip: Strip {
                            gain,
                            ..Strip::default()
                        },
                    })
                })
                .unwrap();
        }
        service.undo().unwrap();
        assert!((gain_of(service) - 0.9).abs() < f32::EPSILON);
    }
}

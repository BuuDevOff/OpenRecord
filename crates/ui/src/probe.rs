//! Render counters for the headless render-cost tests (ADR-0040).
//!
//! Each main view calls [`enter`] on the first line of its
//! `Render::render` and keeps what it returns until the render ends. With
//! the `render-probe` feature, that counts the render and, once a test has
//! installed an allocation meter ([`set_allocation_meter`]), adds the
//! allocations made between the start and the end of the render to the
//! view's totals. Without the feature, which is how the app is built,
//! [`enter`] does nothing and compiles away.
//!
//! Counters are process-wide atomics that are never reset: a test reads a
//! [`Snapshot`] before and after what it measures and takes the
//! difference. Reading and counting never allocate, so the probe does not
//! disturb the allocations it measures.

/// The views the probe counts, one counter each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum View {
    /// The root view: the title bar and the active tab.
    Shell,
    /// The Production tab.
    ProductionView,
    /// The scenes and sources rail of Production.
    ScenesRail,
    /// The preview stage of Production.
    PreviewStage,
    /// The Settings tab.
    SettingsView,
    /// The recovery notice above every tab.
    RecoveryView,
    /// The strips of Production's audio mixer.
    MixerPanel,
    /// A part of the shell or of Production kept between preview frames:
    /// the title bar, the channels, the mixer's header, the transport bar.
    KeptPart,
}

impl View {
    /// Every counted view.
    pub const ALL: [Self; 8] = [
        Self::Shell,
        Self::ProductionView,
        Self::ScenesRail,
        Self::PreviewStage,
        Self::SettingsView,
        Self::RecoveryView,
        Self::MixerPanel,
        Self::KeptPart,
    ];

    /// The view's type name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Shell => "Shell",
            Self::ProductionView => "ProductionView",
            Self::ScenesRail => "ScenesRail",
            Self::PreviewStage => "PreviewStage",
            Self::SettingsView => "SettingsView",
            Self::RecoveryView => "RecoveryView",
            Self::MixerPanel => "MixerPanel",
            Self::KeptPart => "KeptPart",
        }
    }

    /// Position in [`View::ALL`].
    #[cfg(feature = "render-probe")]
    const fn index(self) -> usize {
        self as usize
    }
}

/// A render in progress: created by [`enter`] at the top of a render and
/// dropped when the render returns.
#[must_use = "the probe measures until it is dropped at the end of the render"]
#[derive(Debug)]
pub(crate) struct Probe {
    #[cfg(feature = "render-probe")]
    view: View,
    /// What the meter read when the render started, if a meter is set.
    #[cfg(feature = "render-probe")]
    start: Option<Allocations>,
}

/// Start counting a render of `view`.
#[inline]
pub(crate) fn enter(view: View) -> Probe {
    #[cfg(feature = "render-probe")]
    {
        counting::RENDERS[view.index()].fetch_add(1, counting::ORDER);
        Probe {
            view,
            start: counting::meter().map(|meter| meter()),
        }
    }
    #[cfg(not(feature = "render-probe"))]
    {
        let _ = view;
        Probe {}
    }
}

#[cfg(feature = "render-probe")]
pub use self::counting::{set_allocation_meter, Allocations, Snapshot};

#[cfg(feature = "render-probe")]
impl Drop for Probe {
    fn drop(&mut self) {
        let (Some(start), Some(meter)) = (self.start, counting::meter()) else {
            return;
        };
        let end = meter();
        let index = self.view.index();
        counting::MEASURED[index].fetch_add(1, counting::ORDER);
        counting::ALLOCATIONS[index]
            .fetch_add(end.count.saturating_sub(start.count), counting::ORDER);
        counting::BYTES[index].fetch_add(end.bytes.saturating_sub(start.bytes), counting::ORDER);
    }
}

#[cfg(feature = "render-probe")]
mod counting {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::OnceLock;

    use super::View;

    /// The counters are read after the renders, on the same thread in
    /// GPUI's test executor; nothing is ordered through them.
    pub(super) const ORDER: Ordering = Ordering::Relaxed;

    const VIEWS: usize = View::ALL.len();

    /// Renders started, per view.
    pub(super) static RENDERS: [AtomicU64; VIEWS] = [const { AtomicU64::new(0) }; VIEWS];
    /// Renders measured by the allocation meter, per view.
    pub(super) static MEASURED: [AtomicU64; VIEWS] = [const { AtomicU64::new(0) }; VIEWS];
    /// Allocations made by the measured renders, per view.
    pub(super) static ALLOCATIONS: [AtomicU64; VIEWS] = [const { AtomicU64::new(0) }; VIEWS];
    /// Bytes those allocations asked for, per view.
    pub(super) static BYTES: [AtomicU64; VIEWS] = [const { AtomicU64::new(0) }; VIEWS];

    static METER: OnceLock<fn() -> Allocations> = OnceLock::new();

    /// Allocations counted by a meter: how many, and how many bytes they
    /// asked for.
    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
    pub struct Allocations {
        /// Allocations made.
        pub count: u64,
        /// Bytes requested by them.
        pub bytes: u64,
    }

    /// Install `meter`, which returns the allocations counted so far on
    /// the calling thread. Renders that start afterwards are measured.
    /// Only the first meter installed in a process is kept; returns
    /// `false` if one was installed already.
    pub fn set_allocation_meter(meter: fn() -> Allocations) -> bool {
        METER.set(meter).is_ok()
    }

    pub(super) fn meter() -> Option<fn() -> Allocations> {
        METER.get().copied()
    }

    /// Every counter at one moment. Two snapshots give what happened
    /// between them ([`Snapshot::since`]).
    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
    pub struct Snapshot {
        renders: [u64; VIEWS],
        measured: [u64; VIEWS],
        allocations: [u64; VIEWS],
        bytes: [u64; VIEWS],
    }

    impl Snapshot {
        /// The counters now.
        pub fn now() -> Self {
            let read = |counters: &[AtomicU64; VIEWS]| {
                std::array::from_fn(|index| counters[index].load(ORDER))
            };
            Self {
                renders: read(&RENDERS),
                measured: read(&MEASURED),
                allocations: read(&ALLOCATIONS),
                bytes: read(&BYTES),
            }
        }

        /// What was counted between `earlier` and `self`.
        #[must_use]
        pub fn since(&self, earlier: &Self) -> Self {
            let minus = |now: &[u64; VIEWS], then: &[u64; VIEWS]| {
                std::array::from_fn(|index| now[index].saturating_sub(then[index]))
            };
            Self {
                renders: minus(&self.renders, &earlier.renders),
                measured: minus(&self.measured, &earlier.measured),
                allocations: minus(&self.allocations, &earlier.allocations),
                bytes: minus(&self.bytes, &earlier.bytes),
            }
        }

        /// Renders of `view`.
        pub fn renders(&self, view: View) -> u64 {
            self.renders[view.index()]
        }

        /// Renders of `view` measured by the allocation meter.
        pub fn measured(&self, view: View) -> u64 {
            self.measured[view.index()]
        }

        /// Allocations made by the measured renders of `view`, summed.
        pub fn allocations(&self, view: View) -> Allocations {
            Allocations {
                count: self.allocations[view.index()],
                bytes: self.bytes[view.index()],
            }
        }
    }
}

#[cfg(all(test, feature = "render-probe"))]
mod tests {
    use super::*;

    #[test]
    fn views_are_listed_in_index_order_with_their_names() {
        for (index, view) in View::ALL.into_iter().enumerate() {
            assert_eq!(view.index(), index);
            assert_eq!(view.name(), format!("{view:?}"));
        }
    }

    #[test]
    fn a_render_is_counted_once_and_shows_in_a_difference() {
        let before = Snapshot::now();
        drop(enter(View::RecoveryView));
        let counted = Snapshot::now().since(&before);
        // Other tests of this binary may render meanwhile, but never
        // un-render: at least this one is counted.
        assert!(counted.renders(View::RecoveryView) >= 1);
        let now = Snapshot::now();
        assert_eq!(now.since(&now), Snapshot::default());
    }
}

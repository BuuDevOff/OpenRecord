//! The names of the scenes and which one is on air, for the plugins that
//! may read them (ADR-0462).

use std::fmt;

/// The scenes at one moment.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ScenesNow {
    /// The name of the one on air, when there is one.
    pub active: Option<String>,
    /// The names of all of them, in order.
    pub names: Vec<String>,
}

/// Tells them.
pub trait SceneNames: Send + Sync + fmt::Debug {
    /// Numbers that change whenever [`Self::now`] may: read often, so
    /// without a lock.
    fn revision(&self) -> (u64, u64);

    /// The scenes now.
    fn now(&self) -> ScenesNow;
}

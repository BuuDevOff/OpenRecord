//! Scene editing (TASK.md 5.1, ADR-0026).
//!
//! [`SceneService`] owns the user's scene collection. Every change is an
//! intent (add a scene, group items, import a file…) that builds one
//! primitive [`Edit`] or a batch of them; applying an edit returns its
//! exact inverse, which a bounded history keeps for undo.
//! Subscribers are woken through a [`SceneSubscription`], and
//! [`SceneService::flush`] saves through the
//! [`SceneCollectionRepository`](crate::ports::scenes::SceneCollectionRepository).
//!
//! See the type documentation for threading.

mod edit;
mod history;
mod import;
mod items;
mod notify;
mod service;

pub use edit::Edit;
pub use history::{CoalesceKey, CoalesceTarget, EditLabel, GestureId, HISTORY_CAPACITY};
pub use notify::{SceneEvent, SceneSubscription};
pub use service::{SaveState, SceneService};

#[cfg(test)]
mod tests;

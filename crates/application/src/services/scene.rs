//! Scene editing (TASK.md 5.1, ADR-0026).
//!
//! [`SceneService`] owns the user's scene collection. Every change is an
//! intent (add a scene, group items, import a file…) that builds one
//! primitive [`Edit`] or a batch of them; applying an edit returns its
//! exact inverse, which a bounded history keeps for undo.
//! Subscribers are woken through a [`SceneSubscription`], and
//! [`SceneService::flush`] saves through the
//! [`SceneCollectionRepository`](crate::ports::scenes::SceneCollectionRepository).
//! [`SceneCollections`] keeps several collections in a library and
//! switches the service between them (ADR-0129).
//!
//! See the type documentation for threading.

mod background;
mod by_rule;
mod canvases;
mod collections;
mod copying;
mod edit;
mod effects;
mod files;
mod history;
mod import;
mod instances;
mod items;
mod layers;
mod notify;
pub(crate) mod playback;
pub mod playlists;
mod scale_filter;
mod service;
pub mod sounds;
mod transforms;

pub use by_rule::ItemChange;
pub use canvases::{copied_ids, renamed_ids, Placed};
pub use collections::{CollectionError, OpenedCollections, SceneCollections};
pub use edit::Edit;
pub use files::sources_missing_files;
pub use history::{CoalesceKey, CoalesceTarget, EditLabel, GestureId, HISTORY_CAPACITY};
pub use notify::{SceneEvent, SceneSubscription};
pub use service::{SaveState, SceneService};

// The UI thread edits while a background executor flushes, and a
// subscription is awaited on another task than the one that made it.
const _: () = {
    const fn shared_across_threads<T: Send + Sync>() {}
    const fn sent_across_threads<T: Send>() {}
    shared_across_threads::<SceneService>();
    shared_across_threads::<SceneCollections>();
    sent_across_threads::<SceneSubscription>();
};

#[cfg(test)]
mod tests;

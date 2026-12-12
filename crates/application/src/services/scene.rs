//! Scene-management use cases.
//!
//! The service itself will land alongside the compositor and UI work in
//! `TASK.md` section 5; [`Edit`] is the primitive change it records.

mod edit;

pub use edit::Edit;

/// Placeholder service for scene use cases.
#[derive(Debug, Default)]
pub struct SceneService;

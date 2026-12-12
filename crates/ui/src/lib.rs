//! Open Record — UI layer (GPUI).
//!
//! This crate will hold the production workspace, settings, display and
//! marketplace views, together with design tokens, typography, icons,
//! four themes (Darker, Translucent Dark, Light, Translucent Light) and
//! localization.
//!
//! GPUI is not yet integrated: adding it requires an ADR (ADR-0001 covers
//! the choice, ADR-0004 will cover version pinning and integration shape).
//! See `TASK.md` section 11.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

/// Placeholder marker for the UI layer.
#[derive(Debug, Default)]
pub struct Ui;

//! Open Record — UI layer (GPUI).
//!
//! This crate owns:
//!
//! - All GPUI views (`impl Render`).
//! - Design tokens (colors, typography, spacing) that will land alongside
//!   the full workspace in `TASK.md` section 11.
//! - The main window entry point [`run`], which the composition root in
//!   `apps/desktop` calls after wiring application services.
//!
//! The event loop (`gpui_platform::application().run(...)`) is owned here
//! because it has to drive the GPUI app. The composition root remains the
//! only place where adapters are instantiated; this crate does not import
//! any adapter crate.

#![forbid(unsafe_code)]

mod window;

pub use window::run;

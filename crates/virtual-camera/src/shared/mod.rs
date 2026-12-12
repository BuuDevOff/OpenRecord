//! Protocol shared by Open Record and its camera media source (ADR-0016).
//!
//! These files are compiled twice: as `openrecord_virtual_camera::shared`
//! and, through `#[path]`, inside the `openrecord-virtual-camera-source`
//! DLL that the Windows Camera Frame Server loads. The two crates are
//! adapters and may not depend on each other (ADR-0002), so the protocol
//! lives here once and both compile the same source.
//!
//! Rules for this module, because it runs inside a system service:
//!
//! - std only, no `crate::` paths (siblings are reached with `super::`),
//!   no logging;
//! - no `unsafe`;
//! - no panics: no unwrap, expect, indexing or unchecked arithmetic.
//!   Everything read from shared memory is untrusted and validated.

#![forbid(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::unreachable,
    clippy::todo,
    clippy::unimplemented,
    clippy::arithmetic_side_effects
)]

pub mod feed;
pub mod formats;
pub mod ids;
pub mod pacing;
pub mod placeholder;
pub mod ring;
pub mod security;

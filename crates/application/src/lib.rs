//! Open Record — application layer.
//!
//! This crate contains **use cases** and **ports** (trait boundaries) that
//! the composition root wires to concrete adapters. It depends on
//! [`openrecord_domain`] and the pure media types of
//! [`openrecord_media_core`] only.
//!
//! Ports are organized into two directions:
//!
//! - **Inbound** ports (driving) describe commands the UI or other callers
//!   issue — start a recording, add a source, change a scene.
//! - **Outbound** ports (driven) describe infrastructure the application
//!   layer depends on — capture, audio, encoding, muxing, streaming,
//!   recovery, storage, platform integration.
//!
//! No port exposes platform-specific types. Where media handles cross the
//! boundary they are modelled as opaque identifiers and bounded message
//! queues; the actual GPU textures, codec contexts and audio buffers live
//! in the adapter crates.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod cancellation;
pub mod error_cause;
pub mod errors;
pub mod in_memory;
pub mod ports;
pub mod services;
pub mod stand_ins;

pub use error_cause::ErrorCause;
pub use errors::ApplicationError;

//! Open Record — domain layer.
//!
//! This crate contains the pure domain model of Open Record. It:
//!
//! - **Does not** depend on GPUI, FFmpeg, WGPU, platform SDKs, filesystem,
//!   network, time sources or any other side-effectful subsystem.
//! - **Only** defines entities, value objects, invariants, domain errors and
//!   trait boundaries (ports) that the application layer wires to adapters.
//!
//! The hexagonal boundary is enforced in CI: this crate's dependency closure
//! must stay free of platform crates. See
//! `docs/adr/0002-hexagonal-architecture.md`.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod alert;
pub mod audio;
pub mod audio_routing;
pub mod automation;
pub mod canvas;
pub mod chat;
pub mod errors;
pub mod ids;
pub mod naming;
pub mod platform;
pub mod plugin;
pub mod projector;
pub mod recording;
pub mod scene;
pub mod source;
pub mod source_recording;
pub mod stream;
pub mod studio;
pub mod version;

pub use errors::DomainError;

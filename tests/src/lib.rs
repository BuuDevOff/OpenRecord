//! Open Record — workspace-level integration tests.
//!
//! This crate hosts tests that span multiple application crates. Per-crate
//! unit tests live inside their own crates. Hardware-dependent tests are
//! gated behind feature flags to keep the default `cargo test` matrix
//! deterministic on CI runners without GPU, audio or network.

#![forbid(unsafe_code)]

pub mod bench;
pub mod fmp4;
pub mod mkv;
pub mod planes;
pub mod quality;

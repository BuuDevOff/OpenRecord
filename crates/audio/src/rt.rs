//! The real-time path (ADR-0019).
//!
//! Everything in this module runs on the mixer thread, except
//! [`sink::RingSink`] which runs on the device threads. Rules: no
//! allocation or deallocation, no blocking synchronisation, no logging,
//! no I/O, no system call that can block. Data moves through wait-free
//! single-producer single-consumer rings (`rtrb`) allocated by the
//! control thread; counters are relaxed atomics.

pub mod command;
pub mod params;
pub mod processor;
pub mod ramp;
pub mod sink;
pub mod source;
pub mod tap;

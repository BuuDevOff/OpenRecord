//! Protection of a delayed stream (ADR-0089 § 7, ADR-0224,
//! `docs/architecture/instant-delay.md` § 8, `TASK.md` 17.6).
//!
//! - [`guard`]: the leak guard between a cursor and a lane (17.6a). It
//!   keeps its own protection and lets a packet through only as a
//!   [`guard::Cleared`] value, whatever the scheduler did.
//! - [`fallback`]: the fail-closed order when the delayed data cannot be
//!   used (17.6b): valid delayed data, an allowed flashback, the
//!   emergency slate, suspending the destination. It has no way back to
//!   live.
//! - [`slate`]: the emergency slate picture and silent AAC frames,
//!   encoded with the live stream's settings when the profile is set
//!   (17.6c).
//! - [`clip`]: a second session of the running stream's encoders, which
//!   encodes the slate and the filler clips (17.6c, 17.7b).
//!
//! Pure application code: no clock, no thread, no I/O of its own. The
//! guard and the fallback order sit in front of every lane Go Live feeds
//! from the store ([`crate::services::live::delay::protected`],
//! ADR-0282); the composition root does not prepare the slate.

pub mod clip;
pub mod fallback;
pub mod guard;
pub mod slate;

#[cfg(test)]
mod fallback_tests;
#[cfg(test)]
mod guard_tests;
#[cfg(test)]
mod slate_tests;

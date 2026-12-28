//! What captures the displays on this system, for the program, the
//! previews and the pickers.

#[cfg(not(windows))]
mod portable;
#[cfg(windows)]
mod windows;

#[cfg(not(windows))]
pub(super) use portable::DisplayBackend;
#[cfg(windows)]
pub(super) use windows::DisplayBackend;

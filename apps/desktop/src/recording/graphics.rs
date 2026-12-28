//! What the pictures of the program are composed and encoded on, under one
//! set of names on every system (ADR-0382).
//!
//! [`super::system`] is written once. On Windows these names are the
//! Direct3D 11 device and its compositor, and the encoders of Media
//! Foundation. Elsewhere [`Device`] is a stand-in for what draws in CPU
//! memory, and [`SystemEncoder`] the H.264 encoder the system offers.

#[cfg(windows)]
mod direct3d;
#[cfg(not(windows))]
mod portable;

#[cfg(windows)]
pub(super) use direct3d::*;
#[cfg(not(windows))]
pub(super) use portable::*;

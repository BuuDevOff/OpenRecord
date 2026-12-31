//! Open Record — its own Windows installer (ADR-0371).
//!
//! One program, built twice. With the files of a release packed in it, it
//! is the setup people download and Open Record starts to update itself.
//! Without them it is the uninstaller, installed beside the program.
//!
//! It opens with the rights of the person who starts it. To change the
//! computer it starts itself again with administrator rights, once, and
//! that process shows nothing, does only its step ([`step`]) and ends.
//!
//! - [`arguments`]: the command lines; [`start`]: what the person's own
//!   rights do; [`step`]: what the administrator's do; [`files`] and
//!   [`pack`]: the files.
//! - [`place`] and [`access`]: the folder it installs in, and who may
//!   change it (ADR-0469).
//! - `windows`: all of it on the real Windows; `windows_place`: the folder
//!   on the disk.

#![deny(unsafe_code)]
#![deny(missing_docs)]

pub mod access;
pub mod arguments;
pub mod files;
pub mod pack;
#[cfg(any(windows, test))]
mod path_list;
pub mod place;
pub mod start;
pub mod step;

#[cfg(windows)]
pub mod windows;
#[cfg(windows)]
mod windows_place;

/// The files this build carries, packed; empty in the uninstaller.
pub static PACK: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/files.pack"));

/// The room these files take once unpacked, in bytes.
pub const NEEDS: u64 = include!(concat!(env!("OUT_DIR"), "/files.size"));

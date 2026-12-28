//! What Apple's frameworks decode on macOS (ADR-0394): H.264 and HEVC with
//! VideoToolbox, and the files nothing here reads with AVFoundation.

#![warn(clippy::undocumented_unsafe_blocks)]

pub(crate) mod files;
mod movie;
mod pixels;
mod sound;
mod time;
pub(crate) mod video_toolbox;

#[cfg(test)]
mod tests;

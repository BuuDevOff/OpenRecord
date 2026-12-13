//! Progress treemap of `TASK.md`.
//!
//! One tile per numbered section of the checklist: its area is the number
//! of checkbox items in the section (sub-items included) and its colour the
//! share of them checked. Everything here is pure; `main.rs` reads
//! `TASK.md` and writes or checks [`OUTPUT`].

mod checklist;
mod render;
mod squarify;

pub use checklist::{parse, permille};
pub use render::render;

/// Where the treemap is written, relative to the repository root.
pub const OUTPUT: &str = "docs/progress/treemap.svg";

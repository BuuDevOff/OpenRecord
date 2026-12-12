//! Open Record — audio codec adapters (ADR-0019, ADR-0022).
//!
//! This crate will implement the audio side of
//! `openrecord_application::ports::encoding` with the Windows Media
//! Foundation AAC encoder and decoder. It is a skeleton today: the
//! encoder lands with the multitrack output work of `TASK.md` §6.
//!
//! As in `openrecord-capture` and `openrecord-audio-devices`, unsafe
//! code is denied at the crate root and will be allowed only inside the
//! Windows FFI module, with a `// SAFETY:` comment on every block.

#![deny(unsafe_code)]
#![deny(missing_docs)]

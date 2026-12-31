//! Open Record — the kit for plugins written in Rust (ADR-0456).
//!
//! A plugin is a program that speaks protocol 1 on its standard input and
//! output (ADR-0215). This crate is what it needs for that, and nothing of
//! the host:
//!
//! - [`sdk`]: [`PluginSession`](sdk::PluginSession), the plugin's side of the
//!   connection, and the [`Event`](sdk::Event)s it brings;
//! - [`protocol`]: the messages, their framing, their limits and the raw
//!   bytes that follow some of them.
//!
//! The host, `openrecord-plugins`, reads and writes with these same types
//! and has them at the same paths, so both sides share one protocol. The
//! guide is `docs/guide/plugin-sdk.md`.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod protocol;
pub mod sdk;

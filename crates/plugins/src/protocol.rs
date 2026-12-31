//! Protocol 1 as the kit for plugins defines it
//! ([`openrecord_plugin_kit::protocol`], ADR-0456), and what the host alone
//! makes of it.

pub use openrecord_plugin_kit::protocol::*;

pub mod settings;

#[cfg(test)]
mod tests;

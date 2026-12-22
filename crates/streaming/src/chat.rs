//! Chat adapters (TASK.md section 10, ADR-0214): the
//! [`ChatProvider`](openrecord_application::ports::chat::ChatProvider)s of
//! platforms whose chat Open Record reads.
//!
//! Implemented: Twitch, read anonymously over IRC with TLS
//! ([`TwitchChat`]). What each platform's official API allows is listed in
//! `docs/accounts/chat-providers.md`.
//!
//! Chat text, author names, channel names and provider identifiers are
//! untrusted and personal: nothing here logs them or puts them in an
//! error.

#[cfg(test)]
mod fuzz_tests;
mod irc;
mod twitch;
mod twitch_events;

pub use twitch::{TwitchChat, TwitchChatConfig, TWITCH_IRC_HOST, TWITCH_IRC_TLS_PORT};
pub use twitch_events::TWITCH_PICTURE_HOST;

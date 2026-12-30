//! Debug-only demo switch for visual checks of the Production tab.
//!
//! `OPENRECORD_UI_DEMO` is a comma-separated list of tokens:
//!
//! - `1` or `channels`: seed four sample channels, only into an empty
//!   repository, with no ingest URL and no credentials;
//! - `chat` or `performance`: open that drawer at start (the last one
//!   listed wins, since one drawer is open at a time);
//! - `messages`: put sample messages in the chat;
//! - `mixer-collapsed`: start with the mixer collapsed.
//!
//! Unknown tokens are ignored. Release builds compile none of this: the
//! module is behind `cfg(debug_assertions)`. The seed writes through the
//! repository the composition root wired, so the desktop app keeps an
//! in-memory one whenever this variable is set (`apps/desktop`).

use openrecord_application::errors::ApplicationError;
use openrecord_application::ports::destinations::DestinationRepository;
use openrecord_application::services::chat::ChatService;
use openrecord_domain::chat::{ChatAuthor, ChatMessage, Segment, UnixMillis};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::{Destination, Protocol};

use super::surfaces::Drawer;

/// The environment variable read at start.
pub const ENV: &str = "OPENRECORD_UI_DEMO";

/// What the demo switch asks for.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct DemoFlags {
    /// Seed sample channels into an empty repository.
    pub seed_channels: bool,
    /// Drawer open at start.
    pub drawer: Option<Drawer>,
    /// Put sample messages in the chat.
    pub messages: bool,
    /// Start with the mixer collapsed.
    pub mixer_collapsed: bool,
}

/// The flags in `value`.
pub fn parse(value: &str) -> DemoFlags {
    let mut flags = DemoFlags::default();
    for token in value.split(',').map(str::trim) {
        match token {
            "1" | "channels" => flags.seed_channels = true,
            "chat" => flags.drawer = Some(Drawer::Chat),
            "performance" => flags.drawer = Some(Drawer::Performance),
            "messages" => flags.messages = true,
            "mixer-collapsed" => flags.mixer_collapsed = true,
            _ => {}
        }
    }
    flags
}

/// The flags in the environment; none when the variable is unset.
pub fn from_env() -> DemoFlags {
    std::env::var(ENV).map_or_else(|_| DemoFlags::default(), |value| parse(&value))
}

/// The sample channels: three catalog platforms with a brand mark and the
/// custom-server entry. The last name is long to exercise truncation.
pub fn sample_channels() -> Vec<Destination> {
    let channel = |id, platform: &str, channel: &str, protocol, enabled| Destination {
        id: DestinationId::from_raw(id),
        platform: PlatformId::new(platform),
        channel: channel.to_owned(),
        protocol,
        ingest_url: None,
        enabled,
    };
    vec![
        channel(1, "twitch", "studio-main", Protocol::Rtmps, true),
        channel(2, "youtube", "backup-ingest", Protocol::Rtmps, false),
        channel(3, "kick", "late-night", Protocol::Rtmps, true),
        channel(
            4,
            "custom",
            "a-very-long-channel-name-that-has-to-truncate",
            Protocol::Srt,
            false,
        ),
    ]
}

/// Seed the sample channels into `repository` if it holds none.
pub fn seed_channels(repository: &dyn DestinationRepository) -> Result<(), ApplicationError> {
    if !repository.list()?.is_empty() {
        return Ok(());
    }
    for destination in sample_channels() {
        repository.upsert(destination)?;
    }
    Ok(())
}

/// Sample messages, a minute apart but those one author writes in a row.
pub fn seed_messages(chat: &ChatService) {
    let at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| i64::try_from(since.as_millis()).unwrap_or(0));
    let text = |text: &str| Segment::Text(text.to_owned());
    let emote = |code: &str| Segment::Emote {
        code: code.to_owned(),
        image: None,
    };
    let lines = [
        ("twitch", "NovaPlays", vec![text("salut tout le monde "), emote("HeyGuys")]),
        ("twitch", "NovaPlays", vec![text("le son est nickel aujourd'hui")]),
        ("youtube", "Marc Delatour", vec![text("Quel est ton setup pour le micro ? Je cherche quelque chose qui ne prend pas trop de place sur le bureau.")]),
        ("kick", "late_night_42", vec![text("GG \u{1f525}\u{1f525}")]),
        ("twitch", "a_very_long_name_that_has_to_truncate", vec![emote("PogChamp"), text(" ce clutch")]),
        ("youtube", "Lina", vec![text("https://example.com/planning")]),
        ("youtube", "Lina", vec![text("le planning de la semaine")]),
        ("kick", "Zed", vec![text("on y va \u{1f680}")]),
    ];
    for (index, (platform, author, said)) in (0_i64..).zip(lines) {
        let sent = UnixMillis::from_millis(at - (8 - index) * 61_000);
        let platform = PlatformId::new(platform);
        chat.receive(ChatMessage::new(
            platform,
            sent,
            ChatAuthor::new(author),
            said,
        ));
    }
}

#[cfg(test)]
mod tests {
    use openrecord_application::in_memory::InMemoryDestinationRepository;

    use super::*;

    #[test]
    fn nothing_set_means_no_demo() {
        assert_eq!(parse(""), DemoFlags::default());
    }

    #[test]
    fn one_and_channels_seed_channels() {
        assert!(parse("1").seed_channels);
        assert!(parse("channels").seed_channels);
    }

    #[test]
    fn tokens_combine_and_unknown_ones_are_ignored() {
        let flags = parse("channels, chat,mixer-collapsed,bogus");
        assert_eq!(
            flags,
            DemoFlags {
                seed_channels: true,
                drawer: Some(Drawer::Chat),
                messages: false,
                mixer_collapsed: true,
            }
        );
        assert_eq!(parse("chat,performance").drawer, Some(Drawer::Performance));
        assert_eq!(parse("bogus"), DemoFlags::default());
    }

    #[test]
    fn samples_carry_no_ingest_url() {
        let samples = sample_channels();
        assert_eq!(samples.len(), 4);
        assert!(samples.iter().all(|d| d.ingest_url.is_none()));
        assert_eq!(samples.iter().filter(|d| d.enabled).count(), 2);
    }

    #[test]
    fn seeding_fills_only_an_empty_repository() {
        let empty = InMemoryDestinationRepository::default();
        seed_channels(&empty).unwrap();
        assert_eq!(empty.list().unwrap(), sample_channels());

        let mine = Destination {
            channel: "mine".into(),
            ..sample_channels().remove(0)
        };
        let used = InMemoryDestinationRepository::with(vec![mine.clone()]);
        seed_channels(&used).unwrap();
        assert_eq!(used.list().unwrap(), vec![mine]);
    }
}

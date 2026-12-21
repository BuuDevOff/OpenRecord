//! One chat message, its author and its content.

use std::fmt;

use super::limits::{
    MAX_AUTHOR_CHARS, MAX_BADGES, MAX_IMAGE_REF_BYTES, MAX_MESSAGE_CHARS, MAX_SEGMENTS,
};
use crate::platform::PlatformId;

/// Wall-clock time as milliseconds since 1970-01-01 00:00:00 UTC, as the
/// provider stamped the message. The domain never reads a clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct UnixMillis(i64);

impl UnixMillis {
    /// The time `millis` milliseconds after the Unix epoch.
    #[must_use]
    pub const fn from_millis(millis: i64) -> Self {
        Self(millis)
    }

    /// Milliseconds since the Unix epoch.
    #[must_use]
    pub const fn as_millis(self) -> i64 {
        self.0
    }
}

/// Identifier of a message in a [`ChatHistory`](super::ChatHistory),
/// increasing in arrival order and never reused by that history.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ChatMessageId(u64);

impl ChatMessageId {
    /// An identifier from its raw value.
    #[must_use]
    pub const fn from_raw(value: u64) -> Self {
        Self(value)
    }

    /// The raw value.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

impl fmt::Display for ChatMessageId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ChatMessageId({})", self.0)
    }
}

/// Reference to a picture (an avatar or an emote image) as the provider
/// gave it, usually a URL. Opaque data: the domain neither parses nor
/// fetches it; an adapter decides whether and how to load it.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct ImageRef(String);

impl ImageRef {
    /// The reference `value`, or `None` if it is empty or longer than
    /// [`MAX_IMAGE_REF_BYTES`].
    #[must_use]
    pub fn new(value: impl Into<String>) -> Option<Self> {
        let value = value.into();
        (!value.is_empty() && value.len() <= MAX_IMAGE_REF_BYTES).then_some(Self(value))
    }

    /// The reference as received.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ImageRef {
    // Untrusted and possibly long: show its size, not its content.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ImageRef({} bytes)", self.0.len())
    }
}

/// A role a provider shows next to an author's name. Providers' own
/// badges are mapped onto these; the rest are not kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum AuthorBadge {
    /// The channel's owner.
    Broadcaster,
    /// A moderator of the channel.
    Moderator,
    /// A VIP of the channel.
    Vip,
    /// A paying subscriber or channel member.
    Subscriber,
    /// An account the provider verified.
    Verified,
}

/// Who wrote a message.
#[derive(Clone, PartialEq, Eq)]
pub struct ChatAuthor {
    display_name: String,
    color: Option<u32>,
    avatar: Option<ImageRef>,
    badges: Vec<AuthorBadge>,
}

impl ChatAuthor {
    /// An author called `display_name`, cut to [`MAX_AUTHOR_CHARS`]
    /// characters, with no colour, avatar or badge.
    #[must_use]
    pub fn new(display_name: impl Into<String>) -> Self {
        let mut display_name = display_name.into();
        cut_to_chars(&mut display_name, MAX_AUTHOR_CHARS);
        Self {
            display_name,
            color: None,
            avatar: None,
            badges: Vec::new(),
        }
    }

    /// The name colour the provider chose, 0xRRGGBB. Bits above the 24
    /// colour bits are cleared.
    #[must_use]
    pub fn with_color(mut self, rgb: u32) -> Self {
        self.color = Some(rgb & 0x00FF_FFFF);
        self
    }

    /// The author's avatar.
    #[must_use]
    pub fn with_avatar(mut self, avatar: ImageRef) -> Self {
        self.avatar = Some(avatar);
        self
    }

    /// The author's badges, in the order given, without repeats, at most
    /// [`MAX_BADGES`].
    #[must_use]
    pub fn with_badges(mut self, badges: impl IntoIterator<Item = AuthorBadge>) -> Self {
        self.badges.clear();
        for badge in badges {
            if self.badges.len() == MAX_BADGES {
                break;
            }
            if !self.badges.contains(&badge) {
                self.badges.push(badge);
            }
        }
        self
    }

    /// The display name, as received (cut to the cap).
    #[must_use]
    pub fn display_name(&self) -> &str {
        &self.display_name
    }

    /// The name colour, 0xRRGGBB.
    #[must_use]
    pub fn color(&self) -> Option<u32> {
        self.color
    }

    /// The avatar.
    #[must_use]
    pub fn avatar(&self) -> Option<&ImageRef> {
        self.avatar.as_ref()
    }

    /// The badges.
    #[must_use]
    pub fn badges(&self) -> &[AuthorBadge] {
        &self.badges
    }
}

impl fmt::Debug for ChatAuthor {
    // The name is untrusted user content: keep it out of debug output,
    // which may end up in logs.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ChatAuthor")
            .field("name_chars", &self.display_name.chars().count())
            .field("badges", &self.badges)
            .finish_non_exhaustive()
    }
}

/// A piece of a message's content.
#[derive(Clone, PartialEq, Eq)]
pub enum Segment {
    /// Text, drawn as it is.
    Text(String),
    /// An emote: the code the author typed (such as `Kappa`) and, if the
    /// provider gave one, its picture. Drawn as the code when there is no
    /// picture.
    Emote {
        /// The code as typed, shown as text when no picture is loaded.
        code: String,
        /// The emote's picture.
        image: Option<ImageRef>,
    },
}

impl Segment {
    /// The segment as text: the text itself, or the emote's code.
    #[must_use]
    pub fn as_text(&self) -> &str {
        match self {
            Self::Text(text) => text,
            Self::Emote { code, .. } => code,
        }
    }

    fn text_mut(&mut self) -> &mut String {
        match self {
            Self::Text(text) => text,
            Self::Emote { code, .. } => code,
        }
    }
}

impl fmt::Debug for Segment {
    // Untrusted content: show sizes only.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text(text) => write!(f, "Text({} chars)", text.chars().count()),
            Self::Emote { code, image } => write!(
                f,
                "Emote({} chars, image: {})",
                code.chars().count(),
                image.is_some()
            ),
        }
    }
}

/// A message received from a provider, its content capped by
/// [`limits`](super::limits).
#[derive(Clone, PartialEq, Eq)]
pub struct ChatMessage {
    platform: PlatformId,
    sent_at: UnixMillis,
    author: ChatAuthor,
    segments: Vec<Segment>,
    truncated: bool,
}

impl ChatMessage {
    /// A message from `platform`, written by `author` at `sent_at`.
    ///
    /// Empty segments are dropped. Content past [`MAX_SEGMENTS`] segments
    /// or [`MAX_MESSAGE_CHARS`] characters is cut on a character boundary
    /// and [`ChatMessage::is_truncated`] is set. Nothing else is changed.
    #[must_use]
    pub fn new(
        platform: PlatformId,
        sent_at: UnixMillis,
        author: ChatAuthor,
        segments: impl IntoIterator<Item = Segment>,
    ) -> Self {
        let mut kept = Vec::new();
        let mut chars_left = MAX_MESSAGE_CHARS;
        let mut truncated = false;
        for mut segment in segments {
            if segment.as_text().is_empty() {
                continue;
            }
            if kept.len() == MAX_SEGMENTS || chars_left == 0 {
                truncated = true;
                break;
            }
            let text = segment.text_mut();
            let chars = text.chars().count();
            if chars > chars_left {
                cut_to_chars(text, chars_left);
                truncated = true;
                kept.push(segment);
                break;
            }
            chars_left -= chars;
            kept.push(segment);
        }
        Self {
            platform,
            sent_at,
            author,
            segments: kept,
            truncated,
        }
    }

    /// The platform the message came from: its badge.
    #[must_use]
    pub fn platform(&self) -> &PlatformId {
        &self.platform
    }

    /// When the provider says the message was sent.
    #[must_use]
    pub fn sent_at(&self) -> UnixMillis {
        self.sent_at
    }

    /// Who wrote it.
    #[must_use]
    pub fn author(&self) -> &ChatAuthor {
        &self.author
    }

    /// The content, in order.
    #[must_use]
    pub fn segments(&self) -> &[Segment] {
        &self.segments
    }

    /// Whether content was cut to fit the caps.
    #[must_use]
    pub fn is_truncated(&self) -> bool {
        self.truncated
    }

    /// The content as one string: text segments and emote codes, in order.
    #[must_use]
    pub fn plain_text(&self) -> String {
        self.segments.iter().map(Segment::as_text).collect()
    }
}

impl fmt::Debug for ChatMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ChatMessage")
            .field("platform", &self.platform)
            .field("sent_at", &self.sent_at)
            .field("author", &self.author)
            .field("segments", &self.segments)
            .field("truncated", &self.truncated)
            .finish()
    }
}

/// Cut `text` to its first `max_chars` characters.
fn cut_to_chars(text: &mut String, max_chars: usize) {
    if let Some((index, _)) = text.char_indices().nth(max_chars) {
        text.truncate(index);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn twitch() -> PlatformId {
        PlatformId::new("twitch")
    }

    fn text(value: &str) -> Segment {
        Segment::Text(value.to_owned())
    }

    fn message(segments: Vec<Segment>) -> ChatMessage {
        ChatMessage::new(
            twitch(),
            UnixMillis::from_millis(1_700_000_000_000),
            ChatAuthor::new("nova"),
            segments,
        )
    }

    #[test]
    fn hostile_text_is_kept_as_received() {
        let hostile = [
            "<script>alert(1)</script>",
            "{} {0} %s %n %x",
            "\u{1b}[31mred\u{1b}[0m",
            "line\nbreak\r\0nul",
            "\u{202e}txt.exe\u{2066}isolate\u{2069}",
            "[link](https://example.invalid) **bold** <b>tag</b>",
            "  leading and trailing  ",
            "zalgo t\u{336}\u{335}e\u{337}x\u{338}t",
        ];
        for value in hostile {
            let message = message(vec![text(value)]);
            assert_eq!(message.segments(), &[text(value)]);
            assert_eq!(message.plain_text(), value);
            assert!(!message.is_truncated());
        }
    }

    #[test]
    fn hostile_author_name_is_kept_as_received() {
        let name = "<b>\u{202e}mod\u{1b}[0m{0}";
        assert_eq!(ChatAuthor::new(name).display_name(), name);
    }

    #[test]
    fn emotes_are_segments_between_text() {
        let image = ImageRef::new("https://example.invalid/kappa.png");
        let message = message(vec![
            text("hello "),
            Segment::Emote {
                code: "Kappa".to_owned(),
                image: image.clone(),
            },
            text(" there"),
        ]);
        assert_eq!(message.segments().len(), 3);
        assert_eq!(message.plain_text(), "hello Kappa there");
        match &message.segments()[1] {
            Segment::Emote { code, image: got } => {
                assert_eq!(code, "Kappa");
                assert_eq!(got, &image);
            }
            Segment::Text(_) => panic!("expected an emote"),
        }
    }

    #[test]
    fn empty_segments_are_dropped() {
        let message = message(vec![
            text(""),
            text("a"),
            Segment::Emote {
                code: String::new(),
                image: None,
            },
        ]);
        assert_eq!(message.segments(), &[text("a")]);
        assert!(!message.is_truncated());
    }

    #[test]
    fn content_is_cut_at_the_character_cap_on_a_boundary() {
        // Four bytes per character: a byte cut would split one.
        let long = "\u{1f600}".repeat(MAX_MESSAGE_CHARS + 10);
        let message = message(vec![text(&long), text("dropped")]);
        assert!(message.is_truncated());
        assert_eq!(message.segments().len(), 1);
        assert_eq!(message.plain_text().chars().count(), MAX_MESSAGE_CHARS);
    }

    #[test]
    fn the_cap_counts_every_segment() {
        let half = "a".repeat(MAX_MESSAGE_CHARS / 2);
        let message = message(vec![
            text(&half),
            Segment::Emote {
                code: half.clone(),
                image: None,
            },
            text("over"),
        ]);
        assert!(message.is_truncated());
        assert_eq!(message.segments().len(), 2);
        assert_eq!(message.plain_text().chars().count(), MAX_MESSAGE_CHARS);
    }

    #[test]
    fn content_exactly_at_the_cap_is_not_truncated() {
        let message = message(vec![text(&"a".repeat(MAX_MESSAGE_CHARS))]);
        assert!(!message.is_truncated());
        assert_eq!(message.plain_text().len(), MAX_MESSAGE_CHARS);
    }

    #[test]
    fn segments_past_the_cap_are_dropped() {
        let message = message((0..MAX_SEGMENTS + 5).map(|_| text("x")).collect());
        assert!(message.is_truncated());
        assert_eq!(message.segments().len(), MAX_SEGMENTS);
    }

    #[test]
    fn author_name_is_cut_on_a_boundary() {
        let name = "\u{e9}".repeat(MAX_AUTHOR_CHARS + 1);
        let author = ChatAuthor::new(name);
        assert_eq!(author.display_name().chars().count(), MAX_AUTHOR_CHARS);
    }

    #[test]
    fn author_colour_keeps_only_colour_bits() {
        assert_eq!(
            ChatAuthor::new("a").with_color(0xFF12_3456).color(),
            Some(0x0012_3456)
        );
    }

    #[test]
    fn badges_are_deduplicated_and_capped() {
        let author = ChatAuthor::new("a").with_badges([
            AuthorBadge::Moderator,
            AuthorBadge::Moderator,
            AuthorBadge::Subscriber,
        ]);
        assert_eq!(
            author.badges(),
            &[AuthorBadge::Moderator, AuthorBadge::Subscriber]
        );
        let many = ChatAuthor::new("a").with_badges(
            [
                AuthorBadge::Broadcaster,
                AuthorBadge::Moderator,
                AuthorBadge::Vip,
                AuthorBadge::Subscriber,
                AuthorBadge::Verified,
            ]
            .into_iter()
            .cycle()
            .take(100),
        );
        assert!(many.badges().len() <= MAX_BADGES);
        assert_eq!(many.badges().len(), 5);
    }

    #[test]
    fn image_refs_are_dropped_when_empty_or_too_long() {
        assert!(ImageRef::new("").is_none());
        assert!(ImageRef::new("a".repeat(MAX_IMAGE_REF_BYTES + 1)).is_none());
        let kept = ImageRef::new("a".repeat(MAX_IMAGE_REF_BYTES)).expect("at the cap");
        assert_eq!(kept.as_str().len(), MAX_IMAGE_REF_BYTES);
        let author = ChatAuthor::new("a").with_avatar(kept.clone());
        assert_eq!(author.avatar(), Some(&kept));
    }

    #[test]
    fn debug_output_shows_no_content() {
        let message = ChatMessage::new(
            twitch(),
            UnixMillis::from_millis(0),
            ChatAuthor::new("secret-name").with_avatar(
                ImageRef::new("https://example.invalid/secret-avatar").expect("valid"),
            ),
            vec![
                text("secret-text"),
                Segment::Emote {
                    code: "secret-code".to_owned(),
                    image: None,
                },
            ],
        );
        let debug = format!("{message:?}");
        assert!(!debug.contains("secret"), "{debug}");
        assert!(debug.contains("twitch"));
    }
}

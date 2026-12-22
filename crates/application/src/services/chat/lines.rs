//! Messages as they are drawn: sanitized text (ADR-0214).

use std::fmt;

use openrecord_domain::chat::sanitize::display_text;
use openrecord_domain::chat::{
    AuthorBadge, ChatEntry, ChatMessageId, ImageRef, Segment, UnixMillis,
};
use openrecord_domain::platform::PlatformId;

/// Most characters of an author's name as drawn.
pub const DISPLAY_AUTHOR_CHARS: usize = 40;

/// Most characters of a message's content as drawn, emote codes counted.
pub const DISPLAY_MESSAGE_CHARS: usize = 500;

/// One message ready to draw: every string passed through
/// [`display_text`], so it holds no control character, no bidirectional
/// override and no stack of combining marks, and fits its cap.
#[derive(Clone, PartialEq, Eq)]
pub struct ChatLine {
    /// The message's identifier in the history.
    pub id: ChatMessageId,
    /// Its platform: the badge.
    pub platform: PlatformId,
    /// When the provider says it was sent.
    pub sent_at: UnixMillis,
    /// The author's name.
    pub author: String,
    /// The author's name colour, 0xRRGGBB.
    pub author_color: Option<u32>,
    /// The author's badges.
    pub badges: Vec<AuthorBadge>,
    /// The author's avatar, as the provider referenced it: drawn only
    /// once the user turned avatars on (ADR-0280).
    pub avatar: Option<ImageRef>,
    /// The content: text and emotes, each code sanitized; empty when
    /// deleted.
    pub segments: Vec<Segment>,
    /// Whether a moderator deleted it.
    pub deleted: bool,
    /// Whether content was cut, on receipt or to draw it.
    pub truncated: bool,
}

impl ChatLine {
    /// `entry` ready to draw.
    #[must_use]
    pub fn from_entry(entry: &ChatEntry) -> Self {
        let message = entry.message();
        let author = message.author();
        let mut segments = Vec::with_capacity(message.segments().len());
        let mut left = DISPLAY_MESSAGE_CHARS;
        let mut truncated = message.is_truncated();
        for segment in message.segments() {
            if left == 0 {
                truncated = true;
                break;
            }
            let (shown, cut) = shown_within(segment.as_text(), left);
            truncated |= cut;
            if shown.is_empty() {
                continue;
            }
            left -= shown.chars().count();
            segments.push(match segment {
                Segment::Text(_) => Segment::Text(shown),
                Segment::Emote { image, .. } => Segment::Emote {
                    code: shown,
                    image: image.clone(),
                },
            });
        }
        Self {
            id: entry.id(),
            platform: message.platform().clone(),
            sent_at: message.sent_at(),
            author: display_text(author.display_name(), DISPLAY_AUTHOR_CHARS),
            author_color: author.color(),
            badges: author.badges().to_vec(),
            avatar: author.avatar().cloned(),
            segments,
            deleted: message.is_deleted(),
            truncated,
        }
    }
}

/// `text` as drawn within `max` characters, and whether it had to be cut.
fn shown_within(text: &str, max: usize) -> (String, bool) {
    let whole = display_text(text, usize::MAX);
    if whole.chars().count() <= max {
        (whole, false)
    } else {
        (display_text(text, max), true)
    }
}

impl fmt::Debug for ChatLine {
    // Untrusted content: sizes only.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ChatLine")
            .field("id", &self.id)
            .field("platform", &self.platform)
            .field("sent_at", &self.sent_at)
            .field("author_chars", &self.author.chars().count())
            .field("segments", &self.segments)
            .field("deleted", &self.deleted)
            .field("truncated", &self.truncated)
            .finish_non_exhaustive()
    }
}

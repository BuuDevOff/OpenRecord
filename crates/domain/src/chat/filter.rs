//! Picking messages by platform and by text.

use std::collections::BTreeSet;

use super::message::ChatMessage;
use super::title::ChatTitle;
use crate::platform::PlatformId;

/// Which messages are shown.
///
/// - **Platforms.** An empty set selects every platform; otherwise only
///   messages from a platform in the set are accepted.
/// - **Text.** The query is trimmed; an empty query accepts every message.
///   Otherwise a message is accepted when its content (text and emote
///   codes, joined in order) or its author's display name contains the
///   query, compared in Unicode lower case. The query is a plain
///   substring: no pattern syntax.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChatFilter {
    platforms: BTreeSet<PlatformId>,
    query: String,
    query_lower: String,
}

impl ChatFilter {
    /// The filter showing only `platforms`; an empty set shows them all.
    #[must_use]
    pub fn with_platforms(mut self, platforms: impl IntoIterator<Item = PlatformId>) -> Self {
        self.set_platforms(platforms);
        self
    }

    /// The filter showing only messages that contain `query`.
    #[must_use]
    pub fn with_query(mut self, query: &str) -> Self {
        self.set_query(query);
        self
    }

    /// Show only `platforms`; an empty set shows them all.
    pub fn set_platforms(&mut self, platforms: impl IntoIterator<Item = PlatformId>) {
        self.platforms = platforms.into_iter().collect();
    }

    /// Show only messages that contain `query` (trimmed); an empty query
    /// shows them all.
    pub fn set_query(&mut self, query: &str) {
        query.trim().clone_into(&mut self.query);
        self.query_lower = self.query.to_lowercase();
    }

    /// The selected platforms; empty means all.
    #[must_use]
    pub fn platforms(&self) -> &BTreeSet<PlatformId> {
        &self.platforms
    }

    /// The text query, trimmed.
    #[must_use]
    pub fn query(&self) -> &str {
        &self.query
    }

    /// The chat's title for this platform selection.
    #[must_use]
    pub fn title(&self) -> ChatTitle {
        ChatTitle::for_selection(&self.platforms)
    }

    /// Whether `message` is shown.
    #[must_use]
    pub fn accepts(&self, message: &ChatMessage) -> bool {
        if !self.platforms.is_empty() && !self.platforms.contains(message.platform()) {
            return false;
        }
        if self.query_lower.is_empty() {
            return true;
        }
        message
            .plain_text()
            .to_lowercase()
            .contains(&self.query_lower)
            || message
                .author()
                .display_name()
                .to_lowercase()
                .contains(&self.query_lower)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::{ChatAuthor, Segment, UnixMillis};

    fn message(platform: &str, author: &str, segments: Vec<Segment>) -> ChatMessage {
        ChatMessage::new(
            PlatformId::new(platform),
            UnixMillis::from_millis(0),
            ChatAuthor::new(author),
            segments,
        )
    }

    fn said(platform: &str, body: &str) -> ChatMessage {
        message(platform, "someone", vec![Segment::Text(body.to_owned())])
    }

    #[test]
    fn the_default_filter_accepts_everything() {
        let filter = ChatFilter::default();
        assert!(filter.accepts(&said("twitch", "hi")));
        assert!(filter.accepts(&said("youtube", "")));
    }

    #[test]
    fn platform_selection_keeps_only_those_platforms() {
        let filter = ChatFilter::default()
            .with_platforms([PlatformId::new("twitch"), PlatformId::new("kick")]);
        assert!(filter.accepts(&said("twitch", "a")));
        assert!(filter.accepts(&said("kick", "a")));
        assert!(!filter.accepts(&said("youtube", "a")));
    }

    #[test]
    fn an_empty_platform_selection_means_all() {
        let filter = ChatFilter::default().with_platforms([]);
        assert!(filter.accepts(&said("youtube", "a")));
    }

    #[test]
    fn text_matches_ignoring_case_including_non_ascii() {
        let filter = ChatFilter::default().with_query("ÉCOLE");
        assert!(filter.accepts(&said("twitch", "à l'école ce soir")));
        assert!(!filter.accepts(&said("twitch", "ecole")));
    }

    #[test]
    fn an_empty_or_blank_query_accepts_everything() {
        assert!(ChatFilter::default()
            .with_query("   ")
            .accepts(&said("twitch", "x")));
        assert_eq!(ChatFilter::default().with_query("  gg  ").query(), "gg");
    }

    #[test]
    fn text_matches_across_segments_and_emote_codes() {
        let message = message(
            "twitch",
            "someone",
            vec![
                Segment::Text("nice ".to_owned()),
                Segment::Emote {
                    code: "PogChamp".to_owned(),
                    image: None,
                },
            ],
        );
        assert!(ChatFilter::default()
            .with_query("pogchamp")
            .accepts(&message));
        assert!(ChatFilter::default()
            .with_query("nice pog")
            .accepts(&message));
    }

    #[test]
    fn text_matches_the_author_name() {
        let message = message("twitch", "NovaPlays", vec![Segment::Text("hi".to_owned())]);
        assert!(ChatFilter::default().with_query("nova").accepts(&message));
    }

    #[test]
    fn the_query_is_a_plain_substring() {
        let filter = ChatFilter::default().with_query(".*");
        assert!(!filter.accepts(&said("twitch", "anything")));
        assert!(filter.accepts(&said("twitch", "literally .* here")));
    }

    #[test]
    fn platform_and_text_both_apply() {
        let filter = ChatFilter::default()
            .with_platforms([PlatformId::new("twitch")])
            .with_query("gg");
        assert!(filter.accepts(&said("twitch", "gg wp")));
        assert!(!filter.accepts(&said("youtube", "gg wp")));
        assert!(!filter.accepts(&said("twitch", "hello")));
    }
}

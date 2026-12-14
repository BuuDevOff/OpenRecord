//! The Settings categories, in rail order (TASK.md 11.7).

/// One Settings category: an entry of the rail and the page it opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SettingsCategory {
    /// Language and startup.
    #[default]
    General,
    /// Theme, glass and preview canvases.
    Appearance,
    /// Platform accounts the user signs in to.
    Accounts,
    /// The channels Open Record streams to.
    Destinations,
    /// Encoders, bitrate and keyframes.
    Output,
    /// Recording containers, file names, folders and splitting.
    Recording,
    /// Replay buffer, disk reserve and recovery journal.
    Recovery,
    /// Canvases, resolutions, frame rates and color.
    Video,
    /// Audio devices, tracks, routing and monitoring.
    Audio,
    /// The virtual camera's name and its component (ADR-0033).
    VirtualCamera,
    /// Keyboard shortcuts.
    Hotkeys,
    /// Threads, GPU and diagnostics.
    Advanced,
    /// Telemetry and data retention.
    Privacy,
    /// Release channel and signed updates.
    Updates,
}

impl SettingsCategory {
    /// Every category, in rail order.
    pub const ALL: [Self; 14] = [
        Self::General,
        Self::Appearance,
        Self::Accounts,
        Self::Destinations,
        Self::Output,
        Self::Recording,
        Self::Recovery,
        Self::Video,
        Self::Audio,
        Self::VirtualCamera,
        Self::Hotkeys,
        Self::Advanced,
        Self::Privacy,
        Self::Updates,
    ];

    /// The first category of the rail.
    pub const FIRST: Self = Self::ALL[0];

    /// The last category of the rail.
    pub const LAST: Self = Self::ALL[Self::ALL.len() - 1];

    /// User-facing name: the rail entry and the page title.
    pub fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Appearance => "Appearance",
            Self::Accounts => "Accounts",
            Self::Destinations => "Destinations",
            Self::Output => "Output",
            Self::Recording => "Recording",
            Self::Recovery => "Recovery",
            Self::Video => "Video",
            Self::Audio => "Audio",
            Self::VirtualCamera => "Virtual camera",
            Self::Hotkeys => "Hotkeys",
            Self::Advanced => "Advanced",
            Self::Privacy => "Privacy",
            Self::Updates => "Updates",
        }
    }

    /// What the category covers, in one line under the page title.
    pub fn summary(self) -> &'static str {
        match self {
            Self::General => "Language and startup.",
            Self::Appearance => "Theme, glass and preview canvases.",
            Self::Accounts => "Platform accounts you sign in to.",
            Self::Destinations => "Where you stream, with servers and keys.",
            Self::Output => "Encoders, bitrate and keyframes.",
            Self::Recording => "Containers, file names, folders and splitting.",
            Self::Recovery => "Replay buffer, disk reserve and recovery journal.",
            Self::Video => "Canvases, resolutions, frame rates and color.",
            Self::Audio => "Devices, tracks, routing and monitoring.",
            Self::VirtualCamera => "The webcam other apps can use, and its name.",
            Self::Hotkeys => "Global and in-app shortcuts.",
            Self::Advanced => "Threads, GPU and diagnostics.",
            Self::Privacy => "Telemetry and data retention.",
            Self::Updates => "Looking for a newer version of Open Record.",
        }
    }

    /// Stable identifier, for addressing a page from outside the view
    /// (`settings/destinations`). Never shown to the user.
    pub fn slug(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Appearance => "appearance",
            Self::Accounts => "accounts",
            Self::Destinations => "destinations",
            Self::Output => "output",
            Self::Recording => "recording",
            Self::Recovery => "recovery",
            Self::Video => "video",
            Self::Audio => "audio",
            Self::VirtualCamera => "camera",
            Self::Hotkeys => "hotkeys",
            Self::Advanced => "advanced",
            Self::Privacy => "privacy",
            Self::Updates => "updates",
        }
    }

    /// The category whose [`slug`](SettingsCategory::slug) is `slug`.
    pub fn from_slug(slug: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|category| category.slug() == slug)
    }

    /// Position in [`SettingsCategory::ALL`].
    pub fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|category| *category == self)
            .unwrap_or_default()
    }

    /// The category below this one in the rail; the last stays last.
    #[must_use]
    pub fn next(self) -> Self {
        Self::ALL
            .get(self.index() + 1)
            .copied()
            .unwrap_or(Self::LAST)
    }

    /// The category above this one in the rail; the first stays first.
    #[must_use]
    pub fn prev(self) -> Self {
        self.index()
            .checked_sub(1)
            .map_or(Self::FIRST, |index| Self::ALL[index])
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn fourteen_categories_in_rail_order() {
        let labels: Vec<&str> = SettingsCategory::ALL.iter().map(|c| c.label()).collect();
        assert_eq!(
            labels,
            [
                "General",
                "Appearance",
                "Accounts",
                "Destinations",
                "Output",
                "Recording",
                "Recovery",
                "Video",
                "Audio",
                "Virtual camera",
                "Hotkeys",
                "Advanced",
                "Privacy",
                "Updates",
            ]
        );
        assert_eq!(SettingsCategory::default(), SettingsCategory::FIRST);
        assert_eq!(SettingsCategory::FIRST, SettingsCategory::General);
        assert_eq!(SettingsCategory::LAST, SettingsCategory::Updates);
    }

    #[test]
    fn labels_and_summaries_are_unique_and_written_out() {
        let labels: HashSet<&str> = SettingsCategory::ALL.iter().map(|c| c.label()).collect();
        let summaries: HashSet<&str> = SettingsCategory::ALL.iter().map(|c| c.summary()).collect();
        assert_eq!(labels.len(), SettingsCategory::ALL.len());
        assert_eq!(summaries.len(), SettingsCategory::ALL.len());
        for category in SettingsCategory::ALL {
            let summary = category.summary();
            assert!(summary.ends_with('.'), "{summary}");
            assert!(summary.starts_with(char::is_uppercase), "{summary}");
        }
    }

    #[test]
    fn slugs_are_unique_and_round_trip() {
        let slugs: HashSet<&str> = SettingsCategory::ALL.iter().map(|c| c.slug()).collect();
        assert_eq!(slugs.len(), SettingsCategory::ALL.len());
        for category in SettingsCategory::ALL {
            let slug = category.slug();
            assert_eq!(SettingsCategory::from_slug(slug), Some(category));
            assert!(slug.chars().all(|ch| ch.is_ascii_lowercase()), "{slug}");
        }
        assert_eq!(SettingsCategory::from_slug("Destinations"), None);
        assert_eq!(SettingsCategory::from_slug(""), None);
    }

    #[test]
    fn index_matches_the_rail_position() {
        for (index, category) in SettingsCategory::ALL.into_iter().enumerate() {
            assert_eq!(category.index(), index);
        }
    }

    #[test]
    fn next_and_prev_walk_the_rail_and_stop_at_its_ends() {
        assert_eq!(
            SettingsCategory::General.next(),
            SettingsCategory::Appearance
        );
        assert_eq!(
            SettingsCategory::Accounts.prev(),
            SettingsCategory::Appearance
        );
        assert_eq!(SettingsCategory::Audio.prev(), SettingsCategory::Video);
        assert_eq!(SettingsCategory::FIRST.prev(), SettingsCategory::FIRST);
        assert_eq!(SettingsCategory::LAST.next(), SettingsCategory::LAST);
        let mut walked = vec![SettingsCategory::FIRST];
        while *walked.last().unwrap() != SettingsCategory::LAST {
            walked.push(walked.last().unwrap().next());
        }
        assert_eq!(walked, SettingsCategory::ALL);
    }
}

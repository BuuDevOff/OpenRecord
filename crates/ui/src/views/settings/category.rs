//! The Settings categories, in rail order (TASK.md 11.7), with their
//! names and summaries from the catalog (ADR-0118).

use crate::components::IconName;
use crate::locale::{text, Key, Language};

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
    /// The broadcast delay, its presets and its confirmation (ADR-0225).
    InstantDelay,
    /// Canvases, resolutions, frame rates and color.
    Video,
    /// Audio devices, tracks, routing and monitoring.
    Audio,
    /// The virtual camera's name and its component (ADR-0033).
    VirtualCamera,
    /// Keyboard shortcuts.
    Hotkeys,
    /// The rules that act by themselves (ADR-0466).
    Automation,
    /// Installed plugins, their permissions and state (ADR-0233).
    Plugins,
    /// Threads, GPU and diagnostics.
    Advanced,
    /// Telemetry and data retention.
    Privacy,
    /// Release channel and signed updates.
    Updates,
}

impl SettingsCategory {
    /// Every category, in rail order.
    pub const ALL: [Self; 17] = [
        Self::General,
        Self::Appearance,
        Self::Hotkeys,
        Self::Automation,
        Self::Accounts,
        Self::Destinations,
        Self::Output,
        Self::InstantDelay,
        Self::Video,
        Self::Audio,
        Self::Recording,
        Self::VirtualCamera,
        Self::Plugins,
        Self::Recovery,
        Self::Advanced,
        Self::Privacy,
        Self::Updates,
    ];

    /// The first category of the rail.
    pub const FIRST: Self = Self::ALL[0];

    /// The last category of the rail.
    pub const LAST: Self = Self::ALL[Self::ALL.len() - 1];

    /// User-facing name, the rail entry and the page title, in English.
    pub fn label(self) -> &'static str {
        self.label_in(Language::English)
    }

    /// What the category covers, in one line under the page title, in
    /// English.
    pub fn summary(self) -> &'static str {
        self.summary_in(Language::English)
    }

    /// User-facing name in `language`: the rail entry and the page title.
    pub fn label_in(self, language: Language) -> &'static str {
        text(self.label_key(), language)
    }

    /// What the category covers in `language`, in one line under the
    /// page title.
    pub fn summary_in(self, language: Language) -> &'static str {
        text(self.summary_key(), language)
    }

    /// The catalog key of the name.
    fn label_key(self) -> Key {
        match self {
            Self::General => Key::CategoryGeneral,
            Self::Appearance => Key::CategoryAppearance,
            Self::Accounts => Key::CategoryAccounts,
            Self::Destinations => Key::CategoryDestinations,
            Self::Output => Key::CategoryOutput,
            Self::Recording => Key::RecordingTitle,
            Self::Recovery => Key::CategoryRecovery,
            Self::InstantDelay => Key::CategoryInstantDelay,
            Self::Video => Key::CategoryVideo,
            Self::Audio => Key::CategoryAudio,
            Self::VirtualCamera => Key::CategoryVirtualCamera,
            Self::Hotkeys => Key::CategoryHotkeys,
            Self::Automation => Key::CategoryAutomation,
            Self::Plugins => Key::CategoryPlugins,
            Self::Advanced => Key::CategoryAdvanced,
            Self::Privacy => Key::CategoryPrivacy,
            Self::Updates => Key::CategoryUpdates,
        }
    }

    /// The catalog key of the summary.
    fn summary_key(self) -> Key {
        match self {
            Self::General => Key::CategoryGeneralSummary,
            Self::Appearance => Key::CategoryAppearanceSummary,
            Self::Accounts => Key::CategoryAccountsSummary,
            Self::Destinations => Key::CategoryDestinationsSummary,
            Self::Output => Key::CategoryOutputSummary,
            Self::Recording => Key::CategoryRecordingSummary,
            Self::Recovery => Key::CategoryRecoverySummary,
            Self::InstantDelay => Key::CategoryInstantDelaySummary,
            Self::Video => Key::CategoryVideoSummary,
            Self::Audio => Key::CategoryAudioSummary,
            Self::VirtualCamera => Key::CategoryVirtualCameraSummary,
            Self::Hotkeys => Key::CategoryHotkeysSummary,
            Self::Automation => Key::CategoryAutomationSummary,
            Self::Plugins => Key::CategoryPluginsSummary,
            Self::Advanced => Key::CategoryAdvancedSummary,
            Self::Privacy => Key::CategoryPrivacySummary,
            Self::Updates => Key::CategoryUpdatesSummary,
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
            Self::InstantDelay => "delay",
            Self::Video => "video",
            Self::Audio => "audio",
            Self::VirtualCamera => "camera",
            Self::Hotkeys => "hotkeys",
            Self::Automation => "automation",
            Self::Plugins => "plugins",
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

    /// Whether the rail leaves a space above it: the app, then streaming,
    /// then picture and sound, then the system.
    pub fn starts_group(self) -> bool {
        matches!(self, Self::Accounts | Self::Video | Self::Plugins)
    }

    /// Its icon in the rail.
    pub fn icon(self) -> IconName {
        match self {
            Self::General => IconName::Settings,
            Self::Appearance => IconName::Palette,
            Self::Accounts => IconName::User,
            Self::Destinations => IconName::Live,
            Self::Output => IconName::Chip,
            Self::Recording => IconName::Record,
            Self::Recovery => IconName::Lifebuoy,
            Self::InstantDelay => IconName::Clock,
            Self::Video => IconName::Monitor,
            Self::Audio => IconName::Mixer,
            Self::VirtualCamera => IconName::Camera,
            Self::Hotkeys => IconName::Keyboard,
            Self::Automation => IconName::Branch,
            Self::Plugins => IconName::Puzzle,
            Self::Advanced => IconName::Terminal,
            Self::Privacy => IconName::Shield,
            Self::Updates => IconName::Download,
        }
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
    fn seventeen_categories_in_rail_order() {
        let labels: Vec<&str> = SettingsCategory::ALL.iter().map(|c| c.label()).collect();
        assert_eq!(
            labels,
            [
                "General",
                "Appearance",
                "Hotkeys",
                "Automation",
                "Accounts",
                "Destinations",
                "Output",
                "Instant Delay",
                "Video",
                "Audio",
                "Recording",
                "Virtual camera",
                "Plugins",
                "Recovery",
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
    fn every_language_names_each_category_once() {
        for language in Language::ALL {
            let labels: HashSet<&str> = SettingsCategory::ALL
                .iter()
                .map(|c| c.label_in(language))
                .collect();
            assert_eq!(labels.len(), SettingsCategory::ALL.len(), "{language:?}");
        }
        assert_eq!(
            SettingsCategory::General.label_in(Language::French),
            "Général"
        );
        assert_eq!(
            SettingsCategory::Recording.label_in(Language::French),
            "Enregistrement"
        );
        assert_eq!(
            SettingsCategory::Updates.summary_in(Language::French),
            "La recherche d’une version plus récente d’Open Record."
        );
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
            SettingsCategory::Automation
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

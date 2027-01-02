//! Settings search (ADR-0208): an index of the pages, their sections and
//! the settings of the Appearance page, and how a query finds them.
//!
//! Each entry is found by the text the page draws for it, in the
//! language of the interface, by the words of its page and section, and
//! by keywords from the catalog (`settings.search.words.*`), which also
//! find a setting by words its label does not hold. Matching ignores case
//! and the accents of Latin letters, so "opacite" finds "Opacité". A
//! query of several words finds the entries that have every one of them,
//! each as the start of a word ("win op" finds "Window opacity").
//!
//! The index names a section or a setting by the same catalog key its
//! page draws, so a renamed label is renamed here too; a
//! headless test (`search_tests.rs`) opens every entry and checks that
//! its page marked it.

use super::appearance::{
    DISPLAY_TITLE, GLASS_TITLE, LAYOUT_TITLE, MATERIAL_TITLE, MOTION_TITLE, PREVIEW_QUALITY_TITLE,
    SCALE_TITLE, SLIDERS, SWITCHES, THEME_TITLE,
};
use super::SettingsCategory;
use crate::locale::{text, Key, Language};

/// Most results listed at once.
pub(super) const MOST_RESULTS: usize = 12;

/// Text of the index: a page's name or a catalog key, said in the
/// language of the interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Text {
    /// The name of a page.
    Page(SettingsCategory),
    /// A catalog key.
    Key(Key),
}

impl Text {
    /// The text in `language`.
    pub(super) fn said(self, language: Language) -> &'static str {
        match self {
            Self::Page(category) => category.label_in(language),
            Self::Key(key) => text(key, language),
        }
    }
}

/// What an entry of the index leads to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Kind {
    /// A whole page.
    Page,
    /// A titled section of a page.
    Section,
    /// One setting of a section.
    Setting,
}

/// One thing the search can find.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Entry {
    /// The page it is on.
    pub category: SettingsCategory,
    /// Its name, as the page draws it.
    pub label: Text,
    /// The section a setting is in; `None` for pages and sections.
    pub section: Option<Text>,
    /// Other words that find it, separated by commas.
    pub words: Option<Key>,
    /// The focus handle of a setting's control, as the page names it in
    /// its focus pool: the keyboard moves there once it is opened.
    pub focus: Option<(&'static str, u64)>,
}

impl Entry {
    /// What the entry leads to.
    pub(super) fn kind(&self) -> Kind {
        match (self.label, self.section) {
            (Text::Page(_), _) => Kind::Page,
            (_, None) => Kind::Section,
            (_, Some(_)) => Kind::Setting,
        }
    }

    /// Where it is, shown under its name: nothing for a page, the page for
    /// a section, the page and the section for a setting.
    pub(super) fn path(&self, language: Language) -> Option<String> {
        let page = self.category.label_in(language);
        match self.kind() {
            Kind::Page => None,
            Kind::Section => Some(page.to_owned()),
            Kind::Setting => self
                .section
                .map(|section| format!("{page} › {}", section.said(language))),
        }
    }
}

/// A page.
const fn page(category: SettingsCategory) -> Entry {
    Entry {
        category,
        label: Text::Page(category),
        section: None,
        words: None,
        focus: None,
    }
}

/// A section of `category` titled `label`.
const fn section(category: SettingsCategory, label: Text, words: Option<Key>) -> Entry {
    Entry {
        category,
        label,
        section: None,
        words,
        focus: None,
    }
}

/// A setting of `category` named `label`, in its section `section`,
/// whose control has the focus handle `focus`.
const fn setting(
    category: SettingsCategory,
    section: Text,
    label: Text,
    words: Key,
    focus: (&'static str, u64),
) -> Entry {
    Entry {
        category,
        label,
        section: Some(section),
        words: Some(words),
        focus: Some(focus),
    }
}

/// A setting of the Appearance page, in its section `section`, whose
/// control has the focus handle `focus`.
const fn appearance(section: Key, label: Key, words: Key, focus: (&'static str, u64)) -> Entry {
    setting(
        SettingsCategory::Appearance,
        Text::Key(section),
        Text::Key(label),
        words,
        focus,
    )
}

use SettingsCategory as C;

/// Everything the search finds, pages first, then each page's sections
/// and settings in page order.
pub(super) const ENTRIES: &[Entry] = &[
    page(C::General),
    page(C::Appearance),
    page(C::Accounts),
    page(C::Destinations),
    page(C::Output),
    page(C::Recording),
    page(C::Recovery),
    page(C::InstantDelay),
    page(C::Video),
    page(C::Audio),
    page(C::VirtualCamera),
    page(C::Hotkeys),
    page(C::Plugins),
    Entry {
        words: Some(Key::SearchWordsAutomation),
        ..page(C::Automation)
    },
    page(C::Advanced),
    page(C::Privacy),
    page(C::Updates),
    // General.
    section(C::General, Text::Key(Key::LanguageSection), None),
    section(C::General, Text::Key(Key::GeneralAtStartup), None),
    section(C::General, Text::Key(Key::WelcomeName), None),
    section(
        C::General,
        Text::Key(Key::GeneralNotifications),
        Some(Key::SearchWordsNotifications),
    ),
    setting(
        C::General,
        Text::Key(Key::GeneralNotifications),
        Text::Key(Key::GeneralSystemNotices),
        Key::SearchWordsNotifications,
        ("system-notices-switch", 0),
    ),
    // Appearance.
    section(
        C::Appearance,
        Text::Key(THEME_TITLE),
        Some(Key::SearchWordsTheme),
    ),
    section(
        C::Appearance,
        Text::Key(GLASS_TITLE),
        Some(Key::SearchWordsGlass),
    ),
    appearance(
        GLASS_TITLE,
        SLIDERS[0].title,
        Key::SearchWordsOpacity,
        ("appearance-slider", 0),
    ),
    appearance(
        GLASS_TITLE,
        SLIDERS[1].title,
        Key::SearchWordsBlur,
        ("appearance-slider", 1),
    ),
    appearance(
        GLASS_TITLE,
        MATERIAL_TITLE,
        Key::SearchWordsMaterial,
        ("appearance-material", 0),
    ),
    appearance(
        GLASS_TITLE,
        SLIDERS[2].title,
        Key::SearchWordsLight,
        ("appearance-slider", 2),
    ),
    appearance(
        GLASS_TITLE,
        SLIDERS[3].title,
        Key::SearchWordsGlow,
        ("appearance-slider", 3),
    ),
    appearance(
        GLASS_TITLE,
        SWITCHES[0].title,
        Key::SearchWordsOpaque,
        ("appearance-switch", 0),
    ),
    appearance(
        GLASS_TITLE,
        SWITCHES[1].title,
        Key::SearchWordsOpaqueCanvases,
        ("appearance-switch", 1),
    ),
    appearance(
        GLASS_TITLE,
        SWITCHES[2].title,
        Key::SearchWordsPointer,
        ("appearance-switch", 2),
    ),
    section(
        C::Appearance,
        Text::Key(DISPLAY_TITLE),
        Some(Key::SearchWordsDisplay),
    ),
    appearance(
        DISPLAY_TITLE,
        SCALE_TITLE,
        Key::SearchWordsScale,
        ("appearance-scale", 0),
    ),
    appearance(
        DISPLAY_TITLE,
        MOTION_TITLE,
        Key::SearchWordsMotion,
        ("appearance-motion", 0),
    ),
    appearance(
        DISPLAY_TITLE,
        PREVIEW_QUALITY_TITLE,
        Key::SearchWordsPreviewQuality,
        ("appearance-preview-quality", 0),
    ),
    appearance(
        DISPLAY_TITLE,
        LAYOUT_TITLE,
        Key::SearchWordsLayout,
        ("appearance-layout", 0),
    ),
    // Accounts.
    section(C::Accounts, Text::Key(Key::AccountsPlatforms), None),
    // Destinations.
    section(
        C::Destinations,
        Text::Key(Key::UploadSection),
        Some(Key::SearchWordsUpload),
    ),
    section(C::Destinations, Text::Key(Key::DestYours), None),
    // Output.
    section(
        C::Output,
        Text::Key(Key::OutputEncoderSection),
        Some(Key::SearchWordsEncoder),
    ),
    // Recording.
    section(C::Recording, Text::Key(Key::FolderSection), None),
    section(C::Recording, Text::Key(Key::NamesSection), None),
    section(
        C::Recording,
        Text::Key(super::recording::SELECTION_TITLE),
        Some(Key::SearchWordsSelection),
    ),
    section(C::Recording, Text::Key(Key::OutputSection), None),
    section(C::Recording, Text::Key(Key::SplitSection), None),
    section(
        C::Recording,
        Text::Key(Key::ClipsSection),
        Some(Key::SearchWordsClips),
    ),
    section(C::Recording, Text::Key(Key::SpaceSection), None),
    // Instant Delay.
    section(
        C::InstantDelay,
        Text::Key(Key::DelaySection),
        Some(Key::SearchWordsInstantDelay),
    ),
    section(C::InstantDelay, Text::Key(Key::DelayPresetsSection), None),
    section(C::InstantDelay, Text::Key(Key::DelayDropSection), None),
    section(C::InstantDelay, Text::Key(Key::DelayPlanSection), None),
    section(C::InstantDelay, Text::Key(Key::DelayStorageSection), None),
    setting(
        C::InstantDelay,
        Text::Key(Key::DelayStorageSection),
        Text::Key(Key::DelayPerformance),
        Key::SearchWordsDelayPerformance,
        ("delay-performance", 0),
    ),
    section(C::InstantDelay, Text::Key(Key::DelayEffectsSection), None),
    section(C::InstantDelay, Text::Key(Key::DelayLiveSection), None),
    // Video.
    section(C::Video, Text::Key(Key::VideoCanvases), None),
    // Audio.
    section(C::Audio, Text::Key(Key::AudioRecordedTracks), None),
    section(C::Audio, Text::Key(Key::AudioStreamMix), None),
    section(C::Audio, Text::Key(Key::AudioChannelsTitle), None),
    section(
        C::Audio,
        Text::Key(Key::AudioSourcesTitle),
        Some(Key::SearchWordsSources),
    ),
    section(C::Audio, Text::Key(Key::AudioRoutingTitle), None),
    section(C::Audio, Text::Key(Key::AudioOutputsTitle), None),
    section(C::Audio, Text::Key(Key::MonitorDeviceTitle), None),
    // Virtual camera.
    section(C::VirtualCamera, Text::Key(Key::CameraNameSection), None),
    section(C::VirtualCamera, Text::Key(Key::CameraComponent), None),
    // Hotkeys: the first switch that lets a shortcut work in the
    // background (ADR-0248).
    setting(
        C::Hotkeys,
        Text::Key(Key::ShellTabProduction),
        Text::Key(super::hotkeys::IN_BACKGROUND),
        Key::SearchWordsBackground,
        ("hotkey-background", super::hotkeys::FIRST_BACKGROUND_ROW),
    ),
    // Recovery.
    section(
        C::Recovery,
        Text::Key(Key::RecoverySettingsScanSection),
        None,
    ),
    section(
        C::Recovery,
        Text::Key(Key::CopiesSection),
        Some(Key::SearchWordsCopies),
    ),
    section(
        C::Recovery,
        Text::Key(Key::ReserveSection),
        Some(Key::SearchWordsReserve),
    ),
    // Plugins.
    section(
        C::Plugins,
        Text::Key(Key::PluginsInstalled),
        Some(Key::SearchWordsPlugins),
    ),
    // Advanced.
    section(
        C::Advanced,
        Text::Key(Key::SystemTitle),
        Some(Key::SearchWordsSystem),
    ),
    section(
        C::Advanced,
        Text::Key(Key::OtherTitle),
        Some(Key::SearchWordsOther),
    ),
    section(C::Advanced, Text::Key(Key::ProcessingSection), None),
    section(C::Advanced, Text::Key(Key::AdaptiveSection), None),
    // Privacy.
    section(C::Privacy, Text::Key(Key::PrivacySending), None),
    section(
        C::Privacy,
        Text::Key(Key::CrashSection),
        Some(Key::SearchWordsCrash),
    ),
    section(
        C::Privacy,
        Text::Key(Key::KeepSection),
        Some(Key::SearchWordsKeep),
    ),
];

/// `text` in lower case, with the accents of Latin letters taken off and
/// ligatures written out, for matching.
pub(super) fn fold(text: &str) -> String {
    let mut folded = String::with_capacity(text.len());
    for ch in text.chars().flat_map(char::to_lowercase) {
        match ch {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' => folded.push('a'),
            'ç' | 'ć' | 'č' => folded.push('c'),
            'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ę' | 'ě' => folded.push('e'),
            'ì' | 'í' | 'î' | 'ï' | 'ī' => folded.push('i'),
            'ñ' | 'ń' | 'ň' => folded.push('n'),
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' => folded.push('o'),
            'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' => folded.push('u'),
            'ý' | 'ÿ' => folded.push('y'),
            'œ' => folded.push_str("oe"),
            'æ' => folded.push_str("ae"),
            'ß' => folded.push_str("ss"),
            'ё' => folded.push('е'),
            _ => folded.push(ch),
        }
    }
    folded
}

/// The words of folded text: its runs of letters and digits.
fn words(folded: &str) -> impl Iterator<Item = &str> {
    folded
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| !word.is_empty())
}

/// Whether every word of `query` starts a word of one of `texts`.
fn starts_words(query: &[&str], texts: &[&str]) -> bool {
    query.iter().all(|wanted| {
        texts
            .iter()
            .any(|text| words(text).any(|word| word.starts_with(wanted)))
    })
}

/// How well `entry` matches the folded `query` and its `wanted` words in
/// `language`: 0 when its name starts with the query, 1 when every word
/// starts a word of its name, 2 when every word starts a word of its
/// name, page, section or keywords, 3 when every word of three letters or
/// more is inside them. `None` when it does not match.
fn rank(entry: &Entry, query: &str, wanted: &[&str], language: Language) -> Option<u8> {
    let name = fold(entry.label.said(language));
    if name.starts_with(query) {
        return Some(0);
    }
    if starts_words(wanted, &[&name]) {
        return Some(1);
    }
    let mut around = vec![fold(entry.category.label_in(language))];
    if entry.kind() == Kind::Page {
        around.push(fold(entry.category.summary_in(language)));
    }
    if let Some(section) = entry.section {
        around.push(fold(section.said(language)));
    }
    if let Some(words) = entry.words {
        around.push(fold(text(words, language)));
    }
    let mut all: Vec<&str> = vec![&name];
    all.extend(around.iter().map(String::as_str));
    if starts_words(wanted, &all) {
        return Some(2);
    }
    let inside = wanted
        .iter()
        .all(|wanted| wanted.chars().count() >= 3 && all.iter().any(|text| text.contains(wanted)));
    inside.then_some(3)
}

/// The entries `query` finds in `language`, best first, at most
/// [`MOST_RESULTS`]: by how well they match, then pages before sections
/// before settings, then in index order. An empty query finds nothing.
pub(super) fn find(query: &str, language: Language) -> Vec<&'static Entry> {
    let folded = fold(query.trim());
    let wanted: Vec<&str> = words(&folded).collect();
    if wanted.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<(u8, Kind, usize, &'static Entry)> = ENTRIES
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| {
            rank(entry, &folded, &wanted, language).map(|rank| (rank, entry.kind(), index, entry))
        })
        .collect();
    found.sort_by_key(|&(rank, kind, index, _)| (rank, kind, index));
    found
        .into_iter()
        .take(MOST_RESULTS)
        .map(|(.., entry)| entry)
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    fn names(query: &str, language: Language) -> Vec<&'static str> {
        find(query, language)
            .into_iter()
            .map(|entry| entry.label.said(language))
            .collect()
    }

    #[test]
    fn folding_ignores_case_accents_and_ligatures() {
        assert_eq!(fold("Opacité"), "opacite");
        assert_eq!(fold("ÉCHAP"), "echap");
        assert_eq!(fold("Cœur"), "coeur");
        assert_eq!(fold("Größe"), "grosse");
        assert_eq!(fold("l’aperçu"), "l’apercu");
        let folded = fold("l’aperçu, d’une");
        assert_eq!(
            words(&folded).collect::<Vec<_>>(),
            ["l", "apercu", "d", "une"]
        );
    }

    #[test]
    fn an_empty_or_blank_query_finds_nothing() {
        for query in ["", "   ", "…", "--"] {
            assert!(find(query, Language::English).is_empty(), "{query:?}");
        }
    }

    #[test]
    fn a_page_is_found_by_its_name_and_comes_first() {
        let found = find("audio", Language::English);
        assert_eq!(found[0].kind(), Kind::Page);
        assert_eq!(found[0].category, SettingsCategory::Audio);
        let found = find("enregistrement", Language::French);
        assert_eq!(found[0].category, SettingsCategory::Recording);
        assert_eq!(found[0].kind(), Kind::Page);
    }

    #[test]
    fn a_setting_is_found_by_the_start_of_each_word() {
        assert_eq!(names("win op", Language::English), ["Window opacity"]);
        assert_eq!(names("Window", Language::English)[0], "Window opacity");
        let blur = names("blur", Language::English);
        // The name starting with the query first, then the one with the
        // word inside.
        assert_eq!(blur[..2], ["Blur material", "Background blur"]);
    }

    #[test]
    fn keywords_find_what_the_label_does_not_say() {
        let found = find("transparency", Language::English);
        assert!(found
            .iter()
            .any(|entry| entry.label == Text::Key(SLIDERS[0].title)));
        let found = find("animation", Language::English);
        assert!(found
            .iter()
            .any(|entry| entry.label == Text::Key(MOTION_TITLE)));
    }

    #[test]
    fn a_french_query_finds_the_appearance_settings_by_their_keywords() {
        for (query, label) in [
            ("opacite", SLIDERS[0].title),
            ("opacité", SLIDERS[0].title),
            ("flou", SLIDERS[1].title),
            ("echelle", SCALE_TITLE),
            ("disposition", LAYOUT_TITLE),
        ] {
            let found = find(query, Language::French);
            assert!(
                found.iter().any(|entry| entry.label == Text::Key(label)),
                "{query}: {:?}",
                names(query, Language::French)
            );
        }
        // The French keywords are not English ones.
        assert_eq!(names("opacite", Language::English), Vec::<&str>::new());
    }

    #[test]
    fn a_section_is_found_in_the_language_of_the_interface() {
        let found = find("langue", Language::French);
        assert!(found
            .iter()
            .any(|entry| entry.label == Text::Key(Key::LanguageSection)));
        let found = find("language", Language::English);
        assert!(found
            .iter()
            .any(|entry| entry.label == Text::Key(Key::LanguageSection)));
    }

    #[test]
    fn a_word_inside_another_is_found_last() {
        // "acity" starts no word, but is inside "opacity".
        let found = find("acity", Language::English);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].label, Text::Key(SLIDERS[0].title));
        // Two letters inside a word are not enough.
        assert_eq!(names("ty", Language::English), Vec::<&str>::new());
    }

    #[test]
    fn nothing_matches_a_word_no_entry_has() {
        assert_eq!(names("zzz", Language::English), Vec::<&str>::new());
        assert_eq!(names("window zzz", Language::English), Vec::<&str>::new());
    }

    #[test]
    fn results_are_capped() {
        // Every entry's page name or summary has an "e".
        let found = find("e", Language::English);
        assert!(found.len() <= MOST_RESULTS);
    }

    #[test]
    fn every_entry_is_listed_once_with_a_path_that_fits_its_kind() {
        let mut seen = HashSet::new();
        for language in Language::ALL {
            for entry in ENTRIES {
                let name = entry.label.said(language);
                assert!(!name.is_empty(), "{entry:?}");
                assert!(
                    seen.insert((language, entry.category, name)),
                    "{name} twice on {:?}",
                    entry.category
                );
                match entry.kind() {
                    Kind::Page => assert_eq!(entry.path(language), None),
                    Kind::Section => assert_eq!(
                        entry.path(language).as_deref(),
                        Some(entry.category.label_in(language))
                    ),
                    Kind::Setting => {
                        let path = entry.path(language).expect("a setting has a path");
                        assert!(path.starts_with(entry.category.label_in(language)));
                        assert!(entry.focus.is_some(), "{name}");
                    }
                }
            }
        }
        // Every page is in the index.
        for category in SettingsCategory::ALL {
            let is_page = |entry: &&Entry| entry.category == category && entry.kind() == Kind::Page;
            assert!(ENTRIES.iter().any(|entry| is_page(&entry)), "{category:?}");
        }
    }

    #[test]
    fn the_system_notifications_and_background_switches_are_found() {
        let notices = Text::Key(Key::GeneralSystemNotices);
        let background = Text::Key(super::super::hotkeys::IN_BACKGROUND);
        for (query, language, label) in [
            ("system notif", Language::English, notices),
            ("toasts", Language::English, notices),
            ("notifications syst", Language::French, notices),
            ("global", Language::English, background),
            ("in background", Language::English, background),
            ("arriere-plan", Language::French, background),
            ("raccourcis globaux", Language::French, background),
        ] {
            let found = find(query, language);
            let entry = found
                .iter()
                .find(|entry| entry.label == label)
                .unwrap_or_else(|| panic!("{query}: {:?}", names(query, language)));
            assert_eq!(entry.kind(), Kind::Setting, "{query}");
        }
        assert_eq!(background.said(Language::French), "En arrière-plan");
    }

    #[test]
    fn keywords_are_written_in_each_language() {
        for entry in ENTRIES {
            if let Some(words) = entry.words {
                assert_ne!(
                    text(words, Language::English),
                    text(words, Language::French),
                    "{words:?}"
                );
            }
        }
    }
}

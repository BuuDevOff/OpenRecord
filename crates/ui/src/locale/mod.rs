//! Localization (ADR-0118): the languages the interface speaks, which one
//! it speaks now, and the catalog of its translated strings.
//!
//! The language in use is a GPUI global, [`Locale`]. It follows the
//! system's preferred display languages ([`SystemLanguages`]) unless the
//! user picked one in Settings > General. Without the global, as in most
//! headless tests, the interface speaks English, so no test depends on
//! the language of the machine it runs on.
//!
//! Strings are looked up by [`Key`] with [`text`], which returns a
//! `&'static str` and allocates nothing, so drawing a translated string
//! costs what drawing a literal did. What the services say through their
//! ports is English, for the log; `service.rs` and `reason.rs` say it in
//! the language of the interface where it is shown (ADR-0294).

#[cfg(test)]
pub(crate) mod asked;
mod catalog;
#[cfg(test)]
mod coverage_tests;
pub mod emoji;
mod english;
mod english_adaptive;
mod english_audio;
mod english_automation;
mod english_backup;
mod english_browser;
mod english_card_effects;
mod english_causes;
mod english_chat;
mod english_controls;
mod english_delay;
mod english_delay_control;
mod english_destinations;
mod english_effects;
mod english_hotkeys;
mod english_import_report;
mod english_indicators;
mod english_inputs;
mod english_inspect;
mod english_inspector;
mod english_keys;
mod english_layers;
mod english_library;
mod english_marketplace;
mod english_motion;
mod english_notices;
mod english_other_programs;
mod english_output;
mod english_panels;
mod english_platforms;
mod english_plugin_actions;
mod english_plugins;
mod english_processing;
mod english_production;
mod english_projectors;
mod english_rail;
mod english_recovery;
mod english_refusals;
mod english_scenes;
mod english_search;
mod english_service;
mod english_setting_controls;
mod english_settings;
mod english_setup;
mod english_shell;
mod english_software_encoding;
mod english_source_recordings;
mod english_startup;
mod english_stats;
mod english_studio;
mod english_transform;
mod english_transports;
mod english_upkeep;
mod english_upload;
mod english_welcome;
mod english_widgets;
mod french;
mod french_adaptive;
mod french_audio;
mod french_automation;
mod french_backup;
mod french_browser;
mod french_card_effects;
mod french_causes;
mod french_chat;
mod french_controls;
mod french_delay;
mod french_delay_control;
mod french_destinations;
mod french_effects;
mod french_hotkeys;
mod french_import_report;
mod french_indicators;
mod french_inputs;
mod french_inspect;
mod french_inspector;
mod french_keys;
mod french_layers;
mod french_library;
mod french_marketplace;
mod french_motion;
mod french_notices;
mod french_other_programs;
mod french_output;
mod french_panels;
mod french_platforms;
mod french_plugin_actions;
mod french_plugins;
mod french_processing;
mod french_production;
mod french_projectors;
mod french_rail;
mod french_recovery;
mod french_refusals;
mod french_scenes;
mod french_search;
mod french_service;
mod french_setting_controls;
mod french_settings;
mod french_setup;
mod french_shell;
mod french_software_encoding;
mod french_source_recordings;
mod french_startup;
mod french_stats;
mod french_studio;
mod french_transform;
mod french_transports;
mod french_upkeep;
mod french_upload;
mod french_welcome;
mod french_widgets;
mod german;
mod german_adaptive;
mod german_audio;
mod german_automation;
mod german_backup;
mod german_browser;
mod german_card_effects;
mod german_causes;
mod german_chat;
mod german_controls;
mod german_delay;
mod german_delay_control;
mod german_destinations;
mod german_effects;
mod german_hotkeys;
mod german_import_report;
mod german_indicators;
mod german_inputs;
mod german_inspect;
mod german_inspector;
mod german_keys;
mod german_layers;
mod german_library;
mod german_marketplace;
mod german_motion;
mod german_notices;
mod german_other_programs;
mod german_output;
mod german_panels;
mod german_platforms;
mod german_plugin_actions;
mod german_plugins;
mod german_processing;
mod german_production;
mod german_projectors;
mod german_rail;
mod german_recovery;
mod german_refusals;
mod german_scenes;
mod german_search;
mod german_service;
mod german_setting_controls;
mod german_settings;
mod german_setup;
mod german_shell;
mod german_software_encoding;
mod german_source_recordings;
mod german_startup;
mod german_stats;
mod german_studio;
mod german_transform;
mod german_transports;
mod german_upkeep;
mod german_upload;
mod german_welcome;
mod german_widgets;
mod key_names;
mod plural;
mod portuguese;
mod portuguese_adaptive;
mod portuguese_audio;
mod portuguese_automation;
mod portuguese_backup;
mod portuguese_browser;
mod portuguese_card_effects;
mod portuguese_causes;
mod portuguese_chat;
mod portuguese_controls;
mod portuguese_delay;
mod portuguese_delay_control;
mod portuguese_destinations;
mod portuguese_effects;
mod portuguese_hotkeys;
mod portuguese_import_report;
mod portuguese_indicators;
mod portuguese_inputs;
mod portuguese_inspect;
mod portuguese_inspector;
mod portuguese_keys;
mod portuguese_layers;
mod portuguese_library;
mod portuguese_marketplace;
mod portuguese_motion;
mod portuguese_notices;
mod portuguese_other_programs;
mod portuguese_output;
mod portuguese_panels;
mod portuguese_platforms;
mod portuguese_plugin_actions;
mod portuguese_plugins;
mod portuguese_processing;
mod portuguese_production;
mod portuguese_projectors;
mod portuguese_rail;
mod portuguese_recovery;
mod portuguese_refusals;
mod portuguese_scenes;
mod portuguese_search;
mod portuguese_service;
mod portuguese_setting_controls;
mod portuguese_settings;
mod portuguese_setup;
mod portuguese_shell;
mod portuguese_software_encoding;
mod portuguese_source_recordings;
mod portuguese_startup;
mod portuguese_stats;
mod portuguese_studio;
mod portuguese_transform;
mod portuguese_transports;
mod portuguese_upkeep;
mod portuguese_upload;
mod portuguese_welcome;
mod portuguese_widgets;
mod reason;
mod russian;
mod russian_adaptive;
mod russian_audio;
mod russian_automation;
mod russian_backup;
mod russian_browser;
mod russian_card_effects;
mod russian_causes;
mod russian_chat;
mod russian_controls;
mod russian_delay;
mod russian_delay_control;
mod russian_destinations;
mod russian_effects;
mod russian_hotkeys;
mod russian_import_report;
mod russian_indicators;
mod russian_inputs;
mod russian_inspect;
mod russian_inspector;
mod russian_keys;
mod russian_layers;
mod russian_library;
mod russian_marketplace;
mod russian_motion;
mod russian_notices;
mod russian_other_programs;
mod russian_output;
mod russian_panels;
mod russian_platforms;
mod russian_plugin_actions;
mod russian_plugins;
mod russian_processing;
mod russian_production;
mod russian_projectors;
mod russian_rail;
mod russian_recovery;
mod russian_refusals;
mod russian_scenes;
mod russian_search;
mod russian_service;
mod russian_setting_controls;
mod russian_settings;
mod russian_setup;
mod russian_shell;
mod russian_software_encoding;
mod russian_source_recordings;
mod russian_startup;
mod russian_stats;
mod russian_studio;
mod russian_transform;
mod russian_transports;
mod russian_upkeep;
mod russian_upload;
mod russian_welcome;
mod russian_widgets;
mod sentence;
mod service;
#[cfg(test)]
mod service_tests;
mod spanish;
mod spanish_adaptive;
mod spanish_audio;
mod spanish_automation;
mod spanish_backup;
mod spanish_browser;
mod spanish_card_effects;
mod spanish_causes;
mod spanish_chat;
mod spanish_controls;
mod spanish_delay;
mod spanish_delay_control;
mod spanish_destinations;
mod spanish_effects;
mod spanish_hotkeys;
mod spanish_import_report;
mod spanish_indicators;
mod spanish_inputs;
mod spanish_inspect;
mod spanish_inspector;
mod spanish_keys;
mod spanish_layers;
mod spanish_library;
mod spanish_marketplace;
mod spanish_motion;
mod spanish_notices;
mod spanish_other_programs;
mod spanish_output;
mod spanish_panels;
mod spanish_platforms;
mod spanish_plugin_actions;
mod spanish_plugins;
mod spanish_processing;
mod spanish_production;
mod spanish_projectors;
mod spanish_rail;
mod spanish_recovery;
mod spanish_refusals;
mod spanish_scenes;
mod spanish_search;
mod spanish_service;
mod spanish_setting_controls;
mod spanish_settings;
mod spanish_setup;
mod spanish_shell;
mod spanish_software_encoding;
mod spanish_source_recordings;
mod spanish_startup;
mod spanish_stats;
mod spanish_studio;
mod spanish_transform;
mod spanish_transports;
mod spanish_upkeep;
mod spanish_upload;
mod spanish_welcome;
mod spanish_widgets;
mod stream_advice;
#[cfg(test)]
mod wording_tests;

use std::cell::Cell;

use gpui::{App, Global};
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::ports::system_languages::SystemLanguages;

pub(crate) use catalog::{fill, text, Key};
pub(crate) use key_names::{shortcut_label, shortcut_label_in};
pub(crate) use reason::{service_words, Reason};
pub(crate) use sentence::Sentence;
pub(crate) use stream_advice::stream_advice;

/// `said`, a sentence a service or an adapter hands to the interface in
/// English, in the language of the code `language` ("fr"), or `None` when
/// the catalog has no words for it. The composition root's tests hold the
/// reasons it wires to this.
#[must_use]
pub fn service_sentence(said: &str, language: &str) -> Option<String> {
    service::translated(said, Language::from_tag(language)?)
}

/// What the capture of Linux calls a source the user chooses, or chose, in
/// the desktop's dialog, in the language of the moment; `None` for every
/// other name, which stays as it is.
pub(crate) fn system_name(name: &str) -> Option<String> {
    ["Choose a ", "Chosen screen ", "Chosen window "]
        .iter()
        .any(|start| name.starts_with(start))
        .then(|| service::translated(name, current()))?
}

/// The text of `key` in the language of the moment ([`current`]).
pub(crate) fn say(key: Key) -> &'static str {
    text(key, current())
}

/// The text of `key` in the language of the moment, its slots filled as
/// [`fill`] does.
pub(crate) fn say_with(key: Key, slots: &[(&str, &str)]) -> String {
    fill(key, current(), slots)
}

/// A language the interface is translated into.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Language {
    /// English, the language the interface is written in and falls back
    /// to.
    #[default]
    English,
    /// French.
    French,
    /// Portuguese, as Brazil writes it.
    Portuguese,
    /// Spanish, in words Spain and Latin America share.
    Spanish,
    /// German.
    German,
    /// Russian.
    Russian,
}

impl Language {
    /// Every language, in the order Settings offers them.
    pub const ALL: [Self; 6] = [
        Self::English,
        Self::French,
        Self::Portuguese,
        Self::Spanish,
        Self::German,
        Self::Russian,
    ];

    /// The language's name in itself, as a language menu shows it.
    pub fn native_name(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::French => "Français",
            Self::Portuguese => "Português (Brasil)",
            Self::Spanish => "Español",
            Self::German => "Deutsch",
            Self::Russian => "Русский",
        }
    }

    /// The language's primary BCP 47 subtag.
    pub fn code(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::French => "fr",
            Self::Portuguese => "pt",
            Self::Spanish => "es",
            Self::German => "de",
            Self::Russian => "ru",
        }
    }

    /// How words follow a number in the language.
    const fn plural_rule(self) -> plural::PluralRule {
        match self {
            Self::English | Self::Portuguese | Self::Spanish | Self::German => {
                plural::PluralRule::OneOrMore
            }
            Self::French => plural::PluralRule::UnderTwo,
            Self::Russian => plural::PluralRule::Slavic,
        }
    }

    /// What the language writes before the decimals of a number.
    pub(crate) const fn decimal_mark(self) -> char {
        match self {
            Self::English => '.',
            Self::French | Self::Portuguese | Self::Spanish | Self::German | Self::Russian => ',',
        }
    }

    /// `written`, a number with a point before its decimals, its unit
    /// after it if it has one, as the language writes them: "1.5 ms" is
    /// "1,5 ms" in French and "1,5 мс" in Russian.
    pub(crate) fn number(self, written: String) -> String {
        match self {
            Self::English => written,
            Self::French | Self::Portuguese | Self::Spanish | Self::German => {
                service::decimal_comma(&written)
            }
            Self::Russian => cyrillic_units(&service::decimal_comma(&written)),
        }
    }

    /// The language a locale `tag` asks for, if the interface has it.
    /// Reads BCP 47 tags (`fr-FR`, `fr-Latn-CA`) and POSIX locale names
    /// (`fr_FR.UTF-8`, `fr_BE@euro`) by their language subtag, in any
    /// case. `C` and `POSIX` name no language. The region is not read: a
    /// system in the Portuguese of Portugal gets the one of Brazil, which
    /// its reader follows better than English.
    pub fn from_tag(tag: &str) -> Option<Self> {
        let primary = tag
            .trim()
            .split(['-', '_', '.', '@'])
            .next()
            .unwrap_or_default();
        Self::ALL
            .into_iter()
            .find(|language| primary.eq_ignore_ascii_case(language.code()))
    }

    /// The first language of `tags`, most preferred first, that the
    /// interface has.
    pub fn first_supported<I, S>(tags: I) -> Option<Self>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        tags.into_iter()
            .find_map(|tag| Self::from_tag(tag.as_ref()))
    }
}

/// The user's choice of language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LanguageChoice {
    /// Follow the system's preferred display languages.
    #[default]
    System,
    /// This language, whatever the system prefers.
    Fixed(Language),
}

impl LanguageChoice {
    /// Every choice, in the order Settings offers them.
    pub const ALL: [Self; 7] = [
        Self::System,
        Self::Fixed(Language::English),
        Self::Fixed(Language::French),
        Self::Fixed(Language::Portuguese),
        Self::Fixed(Language::Spanish),
        Self::Fixed(Language::German),
        Self::Fixed(Language::Russian),
    ];
}

/// What the system said about its display languages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SystemLanguage {
    /// It named none, or could not be asked.
    #[default]
    Unread,
    /// It named only languages the interface does not have.
    Unsupported,
    /// The first of its languages the interface has.
    Supported(Language),
}

/// The language the interface speaks, as a GPUI global.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Locale {
    /// What the user chose.
    choice: LanguageChoice,
    /// What the system said.
    system: SystemLanguage,
}

impl Global for Locale {}

impl Locale {
    /// Following the system, which prefers `tags`, most preferred first.
    pub fn from_system_tags<I, S>(tags: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut named = false;
        let found = Language::first_supported(tags.into_iter().inspect(|_| named = true));
        let system = match (found, named) {
            (Some(language), _) => SystemLanguage::Supported(language),
            (None, true) => SystemLanguage::Unsupported,
            (None, false) => SystemLanguage::Unread,
        };
        Self {
            choice: LanguageChoice::System,
            system,
        }
    }

    /// Following the languages `system` reports.
    pub fn from_system(system: &dyn SystemLanguages) -> Self {
        Self::from_system_tags(system.preferred())
    }

    /// The language the interface speaks: the user's choice, or else the
    /// system's, or else English.
    pub fn language(self) -> Language {
        match self.choice {
            LanguageChoice::Fixed(language) => language,
            LanguageChoice::System => match self.system {
                SystemLanguage::Supported(language) => language,
                SystemLanguage::Unread | SystemLanguage::Unsupported => Language::English,
            },
        }
    }

    /// What the user chose.
    pub fn choice(self) -> LanguageChoice {
        self.choice
    }

    /// What the system said about its languages.
    pub fn system(self) -> SystemLanguage {
        self.system
    }

    /// The same, with `choice` made.
    #[must_use]
    pub fn with_choice(self, choice: LanguageChoice) -> Self {
        Self { choice, ..self }
    }
}

thread_local! {
    /// The language [`init`] and [`choose`] last set on this thread, for
    /// [`current`].
    static CURRENT: Cell<Language> = const { Cell::new(Language::English) };
}

/// The language [`init`] or [`choose`] last set on this thread, English
/// before either ran (ADR-0158). It is for text a view makes off the draw
/// path where no `App` is at hand, such as the stream's summary, worked
/// out when a sample changes it: that text is made again at the next
/// sample, so it follows a change of language within one. Code that has
/// an `App` reads [`language`]. A test thread starts in English, whatever
/// another test chose.
pub fn current() -> Language {
    CURRENT.with(Cell::get)
}

/// The name of `platform` in `language`: its own, or the word for a plugin
/// (ADR-0452).
pub(crate) fn platform_name(
    platform: &openrecord_domain::platform::PlatformInfo,
    language: Language,
) -> &'static str {
    if platform.is_plugin() {
        text(Key::DestPluginName, language)
    } else {
        platform.name
    }
}

/// Set the [`Locale`] global and what [`current`] reads.
fn set(locale: Locale, cx: &mut App) {
    CURRENT.with(|current| current.set(locale.language()));
    // The sentences the alert widgets draw on the canvases (ADR-0305).
    if let Some(services) = cx.try_global::<crate::services::UiServices>() {
        let phrases = crate::views::alert_phrases(locale.language());
        services.alerts.set_phrases(phrases);
    }
    cx.set_global(locale);
}

/// The language the interface speaks now: English until a [`Locale`] is
/// set.
pub fn language(cx: &App) -> Language {
    cx.try_global::<Locale>()
        .map_or_else(Language::default, |locale| locale.language())
}

/// How `choice` is kept with the preferences (ADR-0249): a language by
/// its code, System as nothing.
pub fn stored_tag(choice: LanguageChoice) -> Option<&'static str> {
    match choice {
        LanguageChoice::System => None,
        LanguageChoice::Fixed(language) => Some(language.code()),
    }
}

/// The choice `preferences` keep. System when none was kept, when they
/// cannot be read, and for a language this build does not have, so a
/// newer build's choice never leaves the interface without words.
pub fn saved_choice(preferences: &dyn PreferencesStore) -> LanguageChoice {
    preferences
        .interface_language()
        .ok()
        .flatten()
        .and_then(|tag| Language::from_tag(&tag))
        .map_or(LanguageChoice::System, LanguageChoice::Fixed)
}

/// Set the [`Locale`] from the system's languages and the choice kept
/// with the preferences, both read through the services, unless one is
/// set already. The shell calls it once, as the window opens. Reading
/// the kept choice is a read of what the store holds in memory.
pub fn init(cx: &mut App) {
    if cx.has_global::<Locale>() {
        return;
    }
    let locale =
        cx.try_global::<crate::services::UiServices>()
            .map_or_else(Locale::default, |services| {
                Locale::from_system(&*services.system_languages)
                    .with_choice(saved_choice(&*services.preferences))
            });
    set(locale, cx);
}

/// Make `choice` and redraw every window in the language it gives.
pub fn choose(choice: LanguageChoice, cx: &mut App) {
    let locale = cx
        .try_global::<Locale>()
        .copied()
        .unwrap_or_default()
        .with_choice(choice);
    set(locale, cx);
    cx.refresh_windows();
}

/// `written` with its unit symbols in the letters Russian writes them in.
fn cyrillic_units(written: &str) -> String {
    written
        .split(' ')
        .map(|word| match word {
            "h" => "ч",
            "min" => "мин",
            "s" => "с",
            "ms" => "мс",
            "dB" => "дБ",
            "Hz" => "Гц",
            "kHz" => "кГц",
            "byte" | "bytes" => "Б",
            "KB" => "КБ",
            "MB" => "МБ",
            "GB" => "ГБ",
            "TB" => "ТБ",
            other => other,
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// `written`, a number and the symbol of its unit as English writes them,
/// in the language of the moment: "-6.0 dB" is "-6,0 dB" in French.
pub(crate) fn measured(written: String) -> String {
    current().number(written)
}

/// Whether `text` starts as a sentence does in every language: with a
/// capital or a number, after an opening mark if it has one.
#[cfg(test)]
pub(crate) fn starts_a_sentence(text: &str) -> bool {
    text.trim_start_matches(['¿', '¡', '«', '\u{a0}', '„', '“', '"'])
        .starts_with(|c: char| c.is_uppercase() || c.is_numeric() || c == '{')
}

/// The name of a canvas as `language` says it: the two the app names itself
/// have a word of the catalog, one the user named keeps its name.
pub(crate) fn canvas_name(name: &str, language: Language) -> &str {
    match name {
        "PC" => text(Key::SelectionPc, language),
        "Mobile" => text(Key::SelectionMobile, language),
        other => other,
    }
}

/// `value` with three decimals, as `language` writes them: "12.345", or
/// "12,345" where the decimals come after a comma.
pub fn thousandths(value: f64, language: Language) -> String {
    language.number(format!("{value:.3}"))
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::system_languages::FixedLanguages;

    use super::*;

    #[test]
    fn a_tag_names_its_language_by_its_first_subtag() {
        for tag in [
            "fr",
            "fr-FR",
            "fr-CA",
            "FR-be",
            "fr-Latn-CH",
            "fr_FR.UTF-8",
            "fr_BE@euro",
            " fr_CA ",
        ] {
            assert_eq!(Language::from_tag(tag), Some(Language::French), "{tag}");
        }
        for tag in [
            "pt",
            "pt-BR",
            "pt_BR.UTF-8",
            "PT-br",
            "pt-PT",
            "pt_PT.UTF-8",
        ] {
            assert_eq!(Language::from_tag(tag), Some(Language::Portuguese), "{tag}");
        }
        for (language, tags) in [
            (Language::Spanish, ["es", "es-ES", "es-MX", "es_AR.UTF-8"]),
            (Language::German, ["de", "de-DE", "de-AT", "de_CH.UTF-8"]),
            (Language::Russian, ["ru", "ru-RU", "ru-KZ", "ru_RU.UTF-8"]),
        ] {
            for tag in tags {
                assert_eq!(Language::from_tag(tag), Some(language), "{tag}");
            }
        }
        for tag in ["en", "en-US", "en_GB.UTF-8", "EN"] {
            assert_eq!(Language::from_tag(tag), Some(Language::English), "{tag}");
        }
        for tag in [
            "",
            "C",
            "POSIX",
            "nl-NL",
            "fra",
            "frisian",
            "it_IT.UTF-8",
            "-fr",
        ] {
            assert_eq!(Language::from_tag(tag), None, "{tag}");
        }
    }

    #[test]
    fn a_number_and_its_unit_are_written_as_the_language_does() {
        let said = |language: Language| language.number("-1.5 dB".to_owned());
        assert_eq!(said(Language::English), "-1.5 dB");
        for language in [
            Language::French,
            Language::Portuguese,
            Language::Spanish,
            Language::German,
        ] {
            assert_eq!(said(language), "-1,5 dB", "{language:?}");
        }
        assert_eq!(said(Language::Russian), "-1,5 дБ");
        assert_eq!(
            Language::Russian.number("2 min 05 s".to_owned()),
            "2 мин 05 с"
        );
    }

    #[test]
    fn the_first_language_the_interface_has_wins() {
        assert_eq!(
            Language::first_supported(["nl-NL", "fr-CH", "en-US"]),
            Some(Language::French)
        );
        assert_eq!(
            Language::first_supported(["en-GB", "fr-FR"]),
            Some(Language::English)
        );
        assert_eq!(Language::first_supported(["nl", "ja-JP"]), None);
        assert_eq!(Language::first_supported(Vec::<String>::new()), None);
    }

    #[test]
    fn the_choice_wins_over_the_system_and_english_is_the_fallback() {
        let french_system = Locale::from_system(&FixedLanguages::new(["fr-FR"]));
        assert_eq!(french_system.choice(), LanguageChoice::System);
        assert_eq!(
            french_system.system(),
            SystemLanguage::Supported(Language::French)
        );
        assert_eq!(french_system.language(), Language::French);
        let english = french_system.with_choice(LanguageChoice::Fixed(Language::English));
        assert_eq!(english.language(), Language::English);
        assert_eq!(
            english.system(),
            SystemLanguage::Supported(Language::French)
        );
        assert_eq!(
            english.with_choice(LanguageChoice::System).language(),
            Language::French
        );

        let unknown = Locale::from_system(&FixedLanguages::new(["nl-NL"]));
        assert_eq!(unknown.system(), SystemLanguage::Unsupported);
        assert_eq!(unknown.language(), Language::English);
        let unread = Locale::from_system(&FixedLanguages::none());
        assert_eq!(unread.system(), SystemLanguage::Unread);
        assert_eq!(unread.language(), Language::English);
        assert_eq!(
            unknown
                .with_choice(LanguageChoice::Fixed(Language::French))
                .language(),
            Language::French
        );
    }

    #[test]
    fn a_choice_is_kept_by_its_code_and_an_unknown_one_follows_the_system() {
        use openrecord_application::in_memory::InMemoryPreferencesStore;

        let store = InMemoryPreferencesStore::default();
        assert_eq!(saved_choice(&store), LanguageChoice::System);
        for choice in LanguageChoice::ALL {
            store
                .save_interface_language(stored_tag(choice))
                .expect("a valid tag");
            assert_eq!(saved_choice(&store), choice);
        }
        assert_eq!(stored_tag(LanguageChoice::System), None);
        assert_eq!(
            stored_tag(LanguageChoice::Fixed(Language::French)),
            Some("fr")
        );
        store.save_interface_language(Some("nl")).expect("valid");
        assert_eq!(saved_choice(&store), LanguageChoice::System);
    }

    #[test]
    fn every_language_is_offered_once_with_its_own_name() {
        assert_eq!(LanguageChoice::ALL.len(), Language::ALL.len() + 1);
        for language in Language::ALL {
            assert_eq!(Language::from_tag(language.code()), Some(language));
            assert!(LanguageChoice::ALL.contains(&LanguageChoice::Fixed(language)));
        }
        assert_eq!(Language::French.native_name(), "Français");
    }

    #[test]
    fn the_interface_speaks_english_until_a_locale_is_set() {
        let app = gpui::TestAppContext::single();
        app.update(|cx| {
            assert_eq!(language(cx), Language::English);
            cx.set_global(crate::services::UiServices {
                system_languages: std::sync::Arc::new(FixedLanguages::new(["fr-FR"])),
                ..crate::services::UiServices::in_memory()
            });
            init(cx);
            assert_eq!(language(cx), Language::French);
            choose(LanguageChoice::Fixed(Language::English), cx);
            assert_eq!(language(cx), Language::English);
            // A second init keeps the choice.
            init(cx);
            assert_eq!(language(cx), Language::English);
            assert_eq!(current(), Language::English);
            choose(LanguageChoice::System, cx);
            assert_eq!(language(cx), Language::French);
            assert_eq!(current(), Language::French);
            // Leave the thread in English for whatever runs on it next.
            choose(LanguageChoice::Fixed(Language::English), cx);
            assert_eq!(current(), Language::English);
        });
        // Another thread, such as another test's, is not touched.
        let other = std::thread::spawn(current).join().expect("the thread ends");
        assert_eq!(other, Language::English);
    }
}

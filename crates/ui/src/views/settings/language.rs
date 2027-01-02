//! The Language section, at the top of the General page (ADR-0118):
//! which language the interface speaks, System (the computer's display
//! language) or one picked here, and what System gives on this computer.
//!
//! The choice applies at once, to every window, and is saved with the
//! preferences on the background executor (ADR-0249); `locale::init`
//! restores it at the next start. A save that fails says why under the
//! choice; the language still applies for the session. A choice made
//! while a save runs is saved once that one returns, so the last choice
//! is the one kept.

use crate::views::settings::page::{row, section_title, settings_panel};
use std::rc::Rc;
use std::sync::Arc;

use gpui::{prelude::*, Context, Div, SharedString};

use super::page::error_note;
use super::SettingsView;
use crate::components::{choice, OnChange};
use crate::locale::{self, fill, text, Key, Language, LanguageChoice, Locale, SystemLanguage};
use crate::services::UiServices;
use crate::theme::Palette;
/// The save of the language choice.
#[derive(Debug, Default)]
pub(super) struct LanguageSave {
    /// A save runs.
    saving: bool,
    /// Why the last save failed, in the store's words.
    pub(super) error: Option<String>,
}

impl LanguageSave {
    /// Why the choice could not be saved, in a sentence of `language`.
    pub(super) fn error_text(&self, language: Language) -> Option<String> {
        self.error
            .as_ref()
            .map(|reason| fill(Key::LanguageNotSaved, language, &[("reason", reason)]))
    }
}

/// How `choice` is offered to a reader of `language`: System in that
/// language, a language by its own name, as language menus do.
pub(super) fn choice_label(choice: LanguageChoice, language: Language) -> &'static str {
    match choice {
        LanguageChoice::System => text(Key::LanguageSystem, language),
        LanguageChoice::Fixed(fixed) => fixed.native_name(),
    }
}

/// What System gives on this computer, said in `language`.
pub(super) fn system_line(system: SystemLanguage, language: Language) -> String {
    match system {
        SystemLanguage::Supported(found) => fill(
            Key::LanguageFollowsSystem,
            language,
            &[("language", found.native_name())],
        ),
        SystemLanguage::Unsupported => text(Key::LanguageSystemUnsupported, language).to_owned(),
        SystemLanguage::Unread => text(Key::LanguageSystemUnread, language).to_owned(),
    }
}

impl SettingsView {
    /// Save the language the interface speaks now, on the background
    /// executor; again once it returns if the choice changed meanwhile.
    pub(super) fn save_language(&mut self, cx: &mut Context<'_, Self>) {
        if self.language_save.saving {
            return;
        }
        let Some(store) = cx
            .try_global::<UiServices>()
            .map(|services| Arc::clone(&services.preferences))
        else {
            return;
        };
        let choice = cx
            .try_global::<Locale>()
            .copied()
            .unwrap_or_default()
            .choice();
        self.language_save.saving = true;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { store.save_interface_language(locale::stored_tag(choice)) })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.language_save.saving = false;
                view.language_save.error = result.as_ref().err().map(ToString::to_string);
                let now = cx
                    .try_global::<Locale>()
                    .copied()
                    .unwrap_or_default()
                    .choice();
                if result.is_ok() && now != choice {
                    view.save_language(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The Language section.
    pub(super) fn language_section(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let locale = cx.try_global::<Locale>().copied().unwrap_or_default();
        let language = locale.language();
        let labels: Vec<SharedString> = LanguageChoice::ALL
            .iter()
            .map(|choice| SharedString::new_static(choice_label(*choice, language)))
            .collect();
        let selected = LanguageChoice::ALL
            .iter()
            .position(|choice| *choice == locale.choice())
            .unwrap_or_default();
        let this = cx.weak_entity();
        let on_select: OnChange<usize> = Rc::new(move |index: usize, _, cx| {
            if let Some(choice) = LanguageChoice::ALL.get(index) {
                locale::choose(*choice, cx);
                let _ = this.update(cx, Self::save_language);
            }
        });
        let focus = self.focus.get("general-language", 0, cx);
        let ringed = self.visible_focus.as_ref() == Some(&focus);
        let title = text(Key::LanguageTitle, language);
        let choices = choice(
            "language", &labels, selected, &focus, ringed, palette, &on_select,
        )
        .aria_label(title);
        let section = settings_panel(palette)
            .child(section_title(
                text(Key::LanguageSection, language),
                None,
                palette,
            ))
            .child(row(
                title,
                system_line(locale.system(), language),
                Some(choices.into_any_element()),
                palette,
            ));
        match self.language_save.error_text(language) {
            Some(error) => section.child(error_note("language-error", error, palette)),
            None => section,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EN: Language = Language::English;
    const FR: Language = Language::French;

    #[test]
    fn system_is_translated_and_languages_keep_their_own_names() {
        let labels = |language| {
            LanguageChoice::ALL
                .iter()
                .map(|choice| choice_label(*choice, language))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            labels(EN),
            [
                "System",
                "English",
                "Français",
                "Português (Brasil)",
                "Español",
                "Deutsch",
                "Русский"
            ]
        );
        assert_eq!(
            labels(FR),
            [
                "Système",
                "English",
                "Français",
                "Português (Brasil)",
                "Español",
                "Deutsch",
                "Русский"
            ]
        );
    }

    #[test]
    fn the_section_says_what_system_gives_here() {
        assert_eq!(
            system_line(SystemLanguage::Supported(Language::French), EN),
            "System follows the display language of this computer: Français."
        );
        assert_eq!(
            system_line(SystemLanguage::Supported(Language::English), FR),
            "Système suit la langue d’affichage de cet ordinateur\u{a0}: English."
        );
        assert!(system_line(SystemLanguage::Unsupported, EN).ends_with("System uses English."));
        assert!(system_line(SystemLanguage::Unread, EN).contains("could not read"));
        assert!(system_line(SystemLanguage::Unread, FR).contains("n’a pas pu lire"));
    }

    #[test]
    fn a_failed_save_is_said_in_the_language_of_the_frame() {
        let save = LanguageSave {
            saving: false,
            error: Some("disk full".to_owned()),
        };
        assert_eq!(
            save.error_text(EN).as_deref(),
            Some("Could not save the language: disk full.")
        );
        assert_eq!(
            save.error_text(FR).as_deref(),
            Some("Impossible d’enregistrer la langue\u{a0}: le disque est plein.")
        );
        assert_eq!(LanguageSave::default().error_text(EN), None);
    }
}

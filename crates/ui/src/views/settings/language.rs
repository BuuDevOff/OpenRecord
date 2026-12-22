//! The Language section, at the foot of the Appearance page (ADR-0118):
//! which language the interface speaks, System (the computer's display
//! language) or one picked here, and what System gives on this computer.
//! It moves to the General page once that page has its own view.
//!
//! The choice applies at once, to every window. It is kept in memory: the
//! preferences port has no field for it yet, so it resets when Open
//! Record closes.

use std::rc::Rc;

use gpui::{div, prelude::*, Context, Div, FontWeight, SharedString};

use super::page::note;
use super::SettingsView;
use crate::components::{glass_panel, section_header, segmented, OnChange};
use crate::locale::{self, fill, text, Key, Language, LanguageChoice, Locale, SystemLanguage};
use crate::theme::Palette;
use crate::tokens::px;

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
        let on_select: OnChange<usize> = Rc::new(|index: usize, _, cx| {
            if let Some(choice) = LanguageChoice::ALL.get(index) {
                locale::choose(*choice, cx);
            }
        });
        let focus = self.focus.get("appearance-language", 0, cx);
        let ringed = self.visible_focus.as_ref() == Some(&focus);
        let title = text(Key::LanguageTitle, language);
        let choices = segmented(
            "language", &labels, selected, &focus, ringed, palette, &on_select,
        )
        .aria_label(title);
        glass_panel(palette)
            .child(section_header(
                text(Key::LanguageSection, language),
                None,
                palette,
            ))
            .child(div().font_weight(FontWeight::MEDIUM).child(title))
            .child(choices)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(note(system_line(locale.system(), language), palette))
                    .child(note(text(Key::LanguageScope, language), palette))
                    .child(note(text(Key::LanguageMemory, language), palette)),
            )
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
        assert_eq!(labels(EN), ["System", "English", "Français"]);
        assert_eq!(labels(FR), ["Système", "English", "Français"]);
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
}

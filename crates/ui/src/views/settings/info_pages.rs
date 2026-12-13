//! The pages of the categories that have no settings yet. Each says what
//! is true of this build and what will come, and shows no control that
//! would do nothing. Every statement was checked against the code; keep
//! them true when the features land.

use gpui::{div, prelude::*, Div};

use super::page::{column, fact_list, page_header};
use super::SettingsCategory;
use crate::theme::Palette;

/// What a page says.
#[derive(Debug, Clone, Copy)]
struct InfoPage {
    /// What is true in this build.
    now: &'static [&'static str],
    /// What the category will hold.
    later: &'static [&'static str],
}

/// The editing keys of text fields, as `components/text_input/keys.rs`
/// maps them on Windows and Linux.
const TEXT_KEYS: &str = "Text fields: Ctrl+arrows move by word; Ctrl+A, C, X and V select, copy, \
     cut and paste; Enter confirms, Escape cancels.";
/// The same on macOS.
const TEXT_KEYS_MAC: &str = "Text fields: Option+arrows move by word; Command+A, C, X and V \
     select, copy, cut and paste; Return confirms, Escape cancels.";
/// The slider keys, as `components/slider.rs` maps them.
const SLIDER_KEYS: &str =
    "Sliders: arrows move by 1 %, Page Up and Page Down by 10 %, Home and End to the ends.";
/// The keys of the Settings tab.
const SETTINGS_KEYS: &str =
    "Settings: Up and Down change page in the list; Tab and Shift+Tab move between controls.";

/// The page of `category`, if it is one of the informational pages.
fn info(category: SettingsCategory) -> Option<InfoPage> {
    let page = match category {
        SettingsCategory::Accounts
        | SettingsCategory::Destinations
        | SettingsCategory::Appearance => return None,
        SettingsCategory::General => InfoPage {
            now: &[
                "English only for now.",
                "Theme and glass are under Appearance.",
            ],
            later: &["Language and startup."],
        },
        SettingsCategory::Output => InfoPage {
            now: &["Encoder settings are not in the app yet."],
            later: &["Encoders, rate control, bitrate and keyframes."],
        },
        SettingsCategory::Recording => InfoPage {
            now: &["Recording from the app is not available yet."],
            later: &["Containers, file names, folders and splitting."],
        },
        SettingsCategory::Recovery => InfoPage {
            now: &["No recovery options yet."],
            later: &["Replay buffer, disk reserve and recovery journal."],
        },
        SettingsCategory::Video => InfoPage {
            now: &["Video settings are not in the app yet."],
            later: &["Canvases, resolutions, frame rates and colour."],
        },
        SettingsCategory::Audio => InfoPage {
            now: &["No audio capture or mixing yet."],
            later: &["Devices, tracks, routing and monitoring."],
        },
        SettingsCategory::Hotkeys => InfoPage {
            now: if cfg!(target_os = "macos") {
                &[
                    "Production: Command+Shift+C chat, Command+Shift+P performance, \
                     Command+Shift+M mixer; Escape closes a panel.",
                    TEXT_KEYS_MAC,
                    "Stream keys are never copied or cut.",
                    SLIDER_KEYS,
                    SETTINGS_KEYS,
                ]
            } else {
                &[
                    "Production: Ctrl+Shift+C chat, Ctrl+Shift+P performance, Ctrl+Shift+M \
                     mixer; Escape closes a panel.",
                    TEXT_KEYS,
                    "Stream keys are never copied or cut.",
                    SLIDER_KEYS,
                    SETTINGS_KEYS,
                ]
            },
            later: &["Global hotkeys and custom shortcuts."],
        },
        SettingsCategory::Advanced => InfoPage {
            now: &[
                "Logs go to standard output; RUST_LOG sets their level.",
                "A Windows release build has no console, so its logs are not shown.",
            ],
            later: &["Threads, GPU and diagnostics."],
        },
        SettingsCategory::Privacy => InfoPage {
            now: &[
                "Collects no telemetry and opens no network connection of its own.",
                "Stream keys stay hidden until you press Show and are never copied.",
            ],
            later: &["Opt-in crash reports and data retention."],
        },
        SettingsCategory::Updates => InfoPage {
            now: &["This build does not check for updates."],
            later: &["Release channels and signed updates."],
        },
    };
    Some(page)
}
/// What the pages say about where data is kept, following the adapters
/// the composition root wired.
#[derive(Debug, Clone, Copy)]
pub(super) struct StorageNotes {
    /// Where destinations and stream keys are kept (Privacy page).
    pub destinations: &'static str,
    /// What happens to the appearance settings (General page).
    pub appearance: &'static str,
}

/// What is true now on the page of `category`: its fixed facts, plus
/// where data is kept on the General and Privacy pages.
fn facts_now(category: SettingsCategory, notes: StorageNotes) -> Vec<&'static str> {
    let mut now = info(category).map_or_else(Vec::new, |page| page.now.to_vec());
    match category {
        SettingsCategory::General => now.push(notes.appearance),
        SettingsCategory::Privacy => now.insert(1, notes.destinations),
        _ => {}
    }
    now
}

/// The page of `category`: its title, then what is true now and what
/// will come. Empty for the pages that have their own view.
pub(super) fn render(category: SettingsCategory, notes: StorageNotes, palette: &Palette) -> Div {
    let Some(page) = info(category) else {
        return div();
    };
    column()
        .child(page_header(category.label(), category.summary(), palette))
        .child(fact_list(
            "In this build",
            &facts_now(category, notes),
            palette,
        ))
        .child(fact_list("Coming later", page.later, palette))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_category_without_its_own_page_says_what_is_true_and_what_will_come() {
        for category in SettingsCategory::ALL {
            let has_own_view = matches!(
                category,
                SettingsCategory::Accounts
                    | SettingsCategory::Destinations
                    | SettingsCategory::Appearance
            );
            match info(category) {
                None => assert!(has_own_view, "{category:?} has no page"),
                Some(page) => {
                    assert!(!has_own_view, "{category:?} has two pages");
                    assert!(!page.now.is_empty() && !page.later.is_empty());
                    for line in page.now.iter().chain(page.later) {
                        assert!(line.ends_with('.'), "{line}");
                        assert!(line.starts_with(char::is_uppercase), "{line}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_general_and_privacy_pages_say_where_data_is_kept() {
        use crate::services::Persistence;
        use crate::views::settings::appearance::saving_note;
        use crate::views::settings::destinations::persistence_note;

        for persistence in [Persistence::Memory, Persistence::Saved] {
            let notes = StorageNotes {
                destinations: persistence_note(persistence),
                appearance: saving_note(persistence),
            };
            let privacy = facts_now(SettingsCategory::Privacy, notes);
            let general = facts_now(SettingsCategory::General, notes);
            assert_eq!(
                privacy.iter().filter(|f| **f == notes.destinations).count(),
                1
            );
            assert!(!privacy.contains(&notes.appearance));
            assert_eq!(
                general.iter().filter(|f| **f == notes.appearance).count(),
                1
            );
            assert!(!general.contains(&notes.destinations));
            for fact in privacy.iter().chain(&general) {
                assert!(fact.ends_with('.') && fact.starts_with(char::is_uppercase));
            }
        }
        assert!(persistence_note(Persistence::Memory).contains("lost when Open Record closes"));
        assert!(!persistence_note(Persistence::Saved).contains("lost"));
        assert!(saving_note(Persistence::Memory).contains("reset when Open Record closes"));
        assert!(saving_note(Persistence::Saved).contains("saved"));
    }

    #[test]
    fn the_audio_page_promises_no_controls_yet() {
        let audio = info(SettingsCategory::Audio).unwrap();
        assert_eq!(audio.later, ["Devices, tracks, routing and monitoring."]);
    }
}

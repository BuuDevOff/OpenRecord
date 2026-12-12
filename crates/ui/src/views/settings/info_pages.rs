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
const TEXT_KEYS: &str = "Text fields: Left and Right move by character, and by word with \
     Ctrl; Shift extends the selection; Home and End go to the ends; Backspace and Delete \
     erase a character, or a word with Ctrl; Ctrl+A, Ctrl+C, Ctrl+X and Ctrl+V select all, \
     copy, cut and paste; Enter confirms and Escape cancels.";
/// The same on macOS.
const TEXT_KEYS_MAC: &str = "Text fields: Left and Right move by character, by word with \
     Option and to the ends with Command; Shift extends the selection; Delete erases a \
     character, a word with Option, or to the start with Command; Command+A, Command+C, \
     Command+X and Command+V select all, copy, cut and paste; Return confirms and Escape \
     cancels.";

/// The page of `category`, if it is one of the informational pages.
fn info(category: SettingsCategory) -> Option<InfoPage> {
    let page = match category {
        SettingsCategory::Accounts | SettingsCategory::Destinations => return None,
        SettingsCategory::General => InfoPage {
            now: &[
                "Open Record is available in English only for now.",
                "Theme, window opacity, blur, ambient light and glow are in the Display tab.",
            ],
            later: &["Language and startup behaviour."],
        },
        SettingsCategory::Output => InfoPage {
            now: &["Encoder, bitrate and keyframe settings cannot be changed from the app yet."],
            later: &[
                "Video and audio encoders, rate control, bitrate and keyframe interval, once \
                 the app drives the encoding pipeline.",
            ],
        },
        SettingsCategory::Recording => InfoPage {
            now: &[
                "The app cannot record yet: the recording pipeline is not connected to \
                    the interface.",
            ],
            later: &["Containers, file names, folders and splitting of long recordings."],
        },
        SettingsCategory::Recovery => InfoPage {
            now: &["There are no recovery options yet."],
            later: &["Replay buffer, disk space reserve and the recovery journal."],
        },
        SettingsCategory::Video => InfoPage {
            now: &["The interface is not connected to video capture yet."],
            later: &["Canvases, resolutions, frame rates and colour."],
        },
        SettingsCategory::Audio => InfoPage {
            now: &["Open Record does not capture or mix audio yet."],
            later: &["Devices, tracks, routing and monitoring arrive with the audio engine."],
        },
        SettingsCategory::Hotkeys => InfoPage {
            now: if cfg!(target_os = "macos") {
                &[
                    "Production: Command+Shift+C shows or hides the chat, Command+Shift+P the \
                     performance panel, and Command+Shift+M collapses or expands the mixer; \
                     Escape closes an open panel.",
                    TEXT_KEYS_MAC,
                    "Stream key fields never copy or cut their value.",
                    "Sliders in the Display tab, once clicked: Left and Down lower the value \
                     by 5 %, Right and Up raise it; Page Up and Page Down move by 20 %; Home \
                     and End go to 0 and 100 %.",
                    "Settings categories, once the list has focus: Up and Down move between \
                     categories; Home and End go to the first and the last.",
                    "Once a control of the Settings tab has focus, Tab and Shift+Tab move \
                     between its controls.",
                ]
            } else {
                &[
                    "Production: Ctrl+Shift+C shows or hides the chat, Ctrl+Shift+P the \
                     performance panel, and Ctrl+Shift+M collapses or expands the mixer; \
                     Escape closes an open panel.",
                    TEXT_KEYS,
                    "Stream key fields never copy or cut their value.",
                    "Sliders in the Display tab, once clicked: Left and Down lower the value \
                     by 5 %, Right and Up raise it; Page Up and Page Down move by 20 %; Home \
                     and End go to 0 and 100 %.",
                    "Settings categories, once the list has focus: Up and Down move between \
                     categories; Home and End go to the first and the last.",
                    "Once a control of the Settings tab has focus, Tab and Shift+Tab move \
                     between its controls.",
                ]
            },
            later: &["Global hotkeys, and changing any shortcut."],
        },
        SettingsCategory::Advanced => InfoPage {
            now: &[
                "Logs are written to standard output. The RUST_LOG environment variable sets \
                 their level; without it, Open Record logs at info level, and its own \
                 modules at debug level.",
            ],
            later: &["Thread, GPU and diagnostics settings."],
        },
        SettingsCategory::Privacy => InfoPage {
            now: &[
                "This build collects no telemetry, and Open Record's own code opens no \
                 network connection.",
                "Stream keys stay hidden until you press Show, and are never copied to the \
                 clipboard.",
            ],
            later: &["Opt-in crash reports, and how long data is kept."],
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
    /// What happens to the display settings (General page).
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
                SettingsCategory::Accounts | SettingsCategory::Destinations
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
        use crate::views::display::saving_note;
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
        assert!(saving_note(Persistence::Memory).contains("return to their defaults"));
        assert!(saving_note(Persistence::Saved).contains("saved"));
    }

    #[test]
    fn the_audio_page_promises_no_controls_yet() {
        let audio = info(SettingsCategory::Audio).unwrap();
        assert_eq!(
            audio.later,
            ["Devices, tracks, routing and monitoring arrive with the audio engine."]
        );
    }
}

//! The Hotkeys page: the shortcuts of the Production tab, of its scenes
//! rail and of its preview, from their binding tables
//! (`views/production/hotkeys.rs`), each of which may be changed
//! (`editor.rs`, ADR-0160, ADR-0345). The few keys that stay are listed
//! only: Escape, and those the mixer, text fields, sliders and Settings
//! handle themselves.

mod editor;
#[cfg(test)]
mod editor_tests;

use gpui::{div, prelude::*, AnyElement, Context, Div, FontWeight, Role, Stateful};

pub(super) use self::editor::{HotkeysPage, FIRST_BACKGROUND_ROW, IN_BACKGROUND};
use super::page::{column, fact_list, page_header};
use super::{SettingsCategory, SettingsView};
use crate::locale::{current, say, say_with, Key};
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};
use crate::views::production::hotkeys::{Hotkey, Part};

/// The panels, in the page's order, with their test tags.
const PANELS: [(Part, &str); 3] = [
    (Part::Tab, "hotkeys-production"),
    (Part::Scenes, "hotkeys-scenes"),
    (Part::Preview, "hotkeys-preview"),
];

/// Height of a shortcut row.
const ROW_HEIGHT: f32 = 30.0;

/// The keys the controls handle themselves, on this system: those of text
/// fields as `components/text_input/keys.rs` maps them, of sliders as
/// `components/slider.rs` does, and of the Settings tab as `mod.rs`,
/// `rail.rs` and `search_bar.rs` do.
fn control_keys() -> [Key; 5] {
    let mac = cfg!(target_os = "macos");
    [
        if mac {
            Key::HotkeysTextKeysMac
        } else {
            Key::HotkeysTextKeys
        },
        Key::HotkeysStreamKeys,
        Key::HotkeysSliderKeys,
        if mac {
            Key::HotkeysSettingsKeysMac
        } else {
            Key::HotkeysSettingsKeys
        },
        Key::HotkeysMixerKeys,
    ]
}

impl SettingsView {
    /// The Hotkeys page: the shortcuts, which may be changed, then the keys
    /// the controls keep.
    pub(super) fn render_hotkeys(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let category = SettingsCategory::Hotkeys;
        let mut page = column().child(page_header(
            category.label_in(current()),
            category.summary_in(current()),
            palette,
        ));
        for (part, tag) in PANELS {
            let panel = self.part_panel(part, palette, cx);
            page = page.child(panel.debug_selector(|| tag.to_owned()));
        }
        page.child(fact_list(
            say(Key::HotkeysControls),
            &control_keys().map(say),
            palette,
        ))
        .into_any_element()
    }
}

/// What a screen reader says for `hotkey`: "Ctrl+Y or Ctrl+Shift+Z: Redo
/// the edit undone last".
fn spoken(hotkey: &Hotkey) -> String {
    say_with(
        Key::HotkeysSpoken,
        &[
            ("keys", &spoken_keys(&hotkey.keys)),
            ("action", say(hotkey.action)),
        ],
    )
}

/// `keys` as a sentence names them: "Ctrl+Y or Ctrl+Shift+Z", or that
/// there are none.
fn spoken_keys(keys: &[String]) -> String {
    if keys.is_empty() {
        return say(Key::HotkeysNoKeys).to_owned();
    }
    keys.join(&format!(" {} ", say(Key::HotkeysOr)))
}

/// `keys` drawn as key caps, any one of which works, or that there are
/// none.
fn key_caps(keys: &[String], palette: &Palette) -> Div {
    let word = |key| {
        div()
            .text_size(px(font_size::CAPTION))
            .text_color(palette.text_faint)
            .child(say(key))
    };
    let mut caps = div().flex_none().flex().items_center().gap(px(spacing::XS));
    if keys.is_empty() {
        return caps.child(word(Key::HotkeysNoKeys));
    }
    for (position, alternative) in keys.iter().enumerate() {
        if position > 0 {
            caps = caps.child(word(Key::HotkeysOr));
        }
        caps = caps.child(key_cap(alternative, palette));
    }
    caps
}

/// A row that is listed only.
fn hotkey_row(
    row: impl Into<gpui::ElementId>,
    hotkey: &Hotkey,
    palette: &Palette,
) -> Stateful<Div> {
    div()
        .id(row)
        .role(Role::ListItem)
        .aria_label(spoken(hotkey))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(spacing::M))
        .min_h(px(ROW_HEIGHT))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(font_size::BODY))
                .child(say(hotkey.action)),
        )
        .child(key_caps(&hotkey.keys, palette))
}

/// `keys` drawn as a key cap.
pub(super) fn key_cap(keys: &str, palette: &Palette) -> Div {
    div()
        .px(px(spacing::S))
        .py(px(2.0))
        .rounded(px(radius::SM))
        .border_1()
        .border_color(palette.control_border)
        .bg(palette.raised)
        .text_size(px(font_size::LABEL))
        .font_weight(FontWeight::MEDIUM)
        .text_color(palette.text)
        .child(keys.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::production::hotkeys::ShortcutTable;

    #[test]
    fn the_control_keys_read_as_sentences() {
        for line in control_keys().map(say) {
            assert!(line.starts_with(char::is_uppercase), "{line}");
            assert!(line.ends_with('.'), "{line}");
        }
    }

    #[test]
    fn the_page_draws_its_panels_one_under_another_in_the_smallest_window() {
        use gpui::{px, size, TestAppContext, VisualTestContext, WeakEntity, Window};

        use super::super::page::MAX_WIDTH;
        use crate::services::UiServices;
        use crate::theme::{Appearance, ThemeSettings};
        use crate::views::settings::SettingsView;

        let mut app = TestAppContext::single();
        app.set_global(UiServices::in_memory());
        app.set_global(Appearance {
            settings: ThemeSettings::default(),
        });
        let window = app.open_window(size(px(960.0), px(600.0)), |_, cx| {
            let mut view = SettingsView::new(WeakEntity::new_invalid(), cx);
            view.select(SettingsCategory::Hotkeys, cx);
            view
        });
        let mut cx = VisualTestContext::from_window(window.into(), &app);
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);

        let mut bottom = px(0.0);
        for (_, tag) in PANELS {
            let panel = cx
                .debug_bounds(tag)
                .unwrap_or_else(|| panic!("{tag} was not drawn"));
            assert!(panel.origin.y >= bottom, "{tag} overlaps the panel above");
            assert!(panel.size.width <= px(MAX_WIDTH), "{tag}: {panel:?}");
            assert!(panel.right() <= px(960.0), "{tag}: {panel:?}");
            assert!(panel.size.height > px(0.0), "{tag}: {panel:?}");
            bottom = panel.bottom();
        }
    }

    #[test]
    fn a_row_is_read_out_with_every_key_that_works() {
        let row = Hotkey {
            keys: vec!["Ctrl+Y".to_owned(), "Ctrl+Shift+Z".to_owned()],
            action: Key::HotkeysRedo,
        };
        assert_eq!(
            spoken(&row),
            "Ctrl+Y or Ctrl+Shift+Z: Redo the edit undone last"
        );
    }

    #[test]
    fn the_page_lists_the_preview_only_and_record_shortcuts() {
        // The page this one replaces had fallen behind the bindings: it
        // named four of the tab's six shortcuts, and none of the rail's
        // or the preview's.
        let actions: Vec<&str> = ShortcutTable::defaults()
            .rows()
            .iter()
            .map(|row| say(row.action))
            .collect();
        assert!(actions.contains(&"Show the preview alone, or the whole tab"));
        assert!(actions.contains(&"Start recording, or stop it"));
        assert!(actions.contains(&"Turn studio mode on or off"));
        assert!(actions.contains(&"Send the Preview to the Program in studio mode"));
        assert!(actions.contains(&"Open or close the recordings library"));
        assert!(actions.contains(&"Return to live from Instant Delay"));
        assert_eq!(actions.len(), 18);
    }
}

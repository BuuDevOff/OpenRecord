//! The Hotkeys page: the shortcuts of the Production tab, listed from its
//! binding tables (`views/production/hotkeys.rs`), then the keys that text
//! fields, sliders and Settings handle themselves. The tab's own shortcuts
//! may be changed (`editor.rs`, ADR-0160); the keys of the scenes rail,
//! the preview and the controls are listed only.

mod editor;
#[cfg(test)]
mod editor_tests;

use gpui::{div, prelude::*, AnyElement, Context, Div, FontWeight, Role, SharedString, Stateful};

pub(super) use self::editor::{HotkeysPage, FIRST_BACKGROUND_ROW, IN_BACKGROUND};
use super::page::{column, fact_list, page_header};
use super::{SettingsCategory, SettingsView};
use crate::components::{glass_panel, section_header};
use crate::locale::{current, say, say_with, Key};
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};
use crate::views::production::hotkeys::{groups, Hotkey, HotkeyGroup};

/// What the page promises.
const LATER: [Key; 1] = [Key::HotkeysLater];

/// Test tags of the panels, one per group of `groups()`.
const PANEL_TAGS: [&str; 3] = ["hotkeys-production", "hotkeys-scenes", "hotkeys-preview"];

/// Height of a shortcut row.
const ROW_HEIGHT: f32 = 30.0;

/// The keys the controls handle themselves, on this system: those of text
/// fields as `components/text_input/keys.rs` maps them, of sliders as
/// `components/slider.rs` does, and of the Settings tab as `mod.rs`,
/// `rail.rs` and `search_bar.rs` do.
fn control_keys() -> [Key; 4] {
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
    ]
}

impl SettingsView {
    /// The Hotkeys page: the Production tab's shortcuts, which may be
    /// changed, then the others, listed.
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
        for (index, (group, tag)) in groups().iter().zip(PANEL_TAGS).enumerate() {
            let panel = if index == 0 {
                self.production_panel(group, palette, cx)
            } else {
                group_panel(index, group, palette)
            };
            page = page.child(panel.debug_selector(|| tag.to_owned()));
        }
        page.child(fact_list(
            say(Key::HotkeysControls),
            &control_keys().map(say),
            palette,
        ))
        .child(fact_list(
            say(Key::PageComingLater),
            &LATER.map(say),
            palette,
        ))
        .into_any_element()
    }
}

/// A panel with the shortcuts of `group`, which screen readers read as a
/// list of "keys: action" items.
fn group_panel(index: usize, group: &HotkeyGroup, palette: &Palette) -> Div {
    let mut rows = div()
        .id(("hotkey-group", index))
        .role(Role::List)
        .aria_label(say(group.title))
        .flex()
        .flex_col();
    for (row, hotkey) in group.hotkeys.iter().enumerate() {
        rows = rows.child(hotkey_row(row, hotkey, palette));
    }
    glass_panel(palette)
        .child(section_header(
            say(group.title),
            Some(SharedString::from(format!("{}.", say(group.scope)))),
            palette,
        ))
        .child(rows)
}

/// What a screen reader says for `hotkey`: "Ctrl+Y or Ctrl+Shift+Z: Redo
/// the edit undone last".
fn spoken(hotkey: &Hotkey) -> String {
    let or = format!(" {} ", say(Key::HotkeysOr));
    say_with(
        Key::HotkeysSpoken,
        &[
            ("keys", &hotkey.keys.join(&or)),
            ("action", say(hotkey.action)),
        ],
    )
}

fn hotkey_row(row: usize, hotkey: &Hotkey, palette: &Palette) -> Stateful<Div> {
    let mut keys = div().flex_none().flex().items_center().gap(px(spacing::XS));
    for (position, alternative) in hotkey.keys.iter().enumerate() {
        if position > 0 {
            keys = keys.child(
                div()
                    .text_size(px(font_size::CAPTION))
                    .text_color(palette.text_faint)
                    .child(say(Key::HotkeysOr)),
            );
        }
        keys = keys.child(key_cap(alternative, palette));
    }
    div()
        .id(("hotkey", row))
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
        .child(keys)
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

    #[test]
    fn the_control_keys_read_as_sentences() {
        for line in control_keys().iter().chain(&LATER).map(|key| say(*key)) {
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
        for tag in PANEL_TAGS {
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
        let [production, _, _] = groups();
        let actions: Vec<&str> = production
            .hotkeys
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

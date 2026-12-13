//! A start state for the Settings tab in debug builds, for screenshots
//! and layout checks: which page opens, sample data, the theme, and what
//! has keyboard focus. The module is compiled only with
//! `debug_assertions`; release builds read none of these variables.
//!
//! The variables are read once, when the view is created:
//!
//! - `OPENRECORD_UI_START`: the page to open.
//!   - `settings/<category>`, where `<category>` is a
//!     [`SettingsCategory::slug`] such as `general` or `destinations`;
//!   - `settings/destinations/add`: the platform picker;
//!   - `settings/destinations/add/<platform-id>`: the form adding a
//!     destination on that platform, such as `add/custom`;
//!   - `settings/destinations/edit/<n>`: the form editing the n-th
//!     destination of the list, counted from 1;
//!   - `settings/destinations/remove/<n>`: the question confirming the
//!     removal of the n-th destination.
//! - `OPENRECORD_UI_DEMO`: sample data, a comma-separated list of
//!   - `destinations`: three made-up destinations, written through the
//!     ports only if none is configured (see `destinations/demo.rs`);
//!   - `catalog`: a synthetic catalog of 30 made-up platforms in place of
//!     the real one, under a banner saying so;
//!   - `invalid`: types values that fail validation into an open add
//!     form and validates it once, as a press of Save would, without
//!     saving.
//! - `OPENRECORD_UI_THEME`: a comma-separated list of `dark` or `light`,
//!   and `opaque`, applied through the shell as the Appearance page does.
//! - `OPENRECORD_UI_FOCUS`: what has keyboard focus once the page is
//!   drawn: `rail`, `search`, `channel`, `url`, `key`, or `<kind>/<n>`
//!   naming a control of the pages by its focus handle, such as
//!   `add-destination/0` or `destination-switch/1`.
//!
//! None of this can bring the Settings tab to the front: the shell owns
//! the active tab. What needs a window (the theme, focus, typing into
//! fields) waits for the first time the tab is drawn. Values that cannot
//! be used, and the synthetic catalog, are listed in a banner at the top
//! of the page.

use gpui::{div, prelude::*, App, Context, Div, FocusHandle, Window};

use super::category::SettingsCategory;
use super::destinations::demo::{destination_at, Field};
use super::page::MAX_WIDTH;
use super::test_catalog::CATALOG;
use super::SettingsView;
use crate::theme::{Palette, ThemeKind};
use crate::tokens::{font_size, px, radius, spacing};
use crate::views::Shell;

/// The page to open.
const START: &str = "OPENRECORD_UI_START";
/// Sample data.
const DEMO: &str = "OPENRECORD_UI_DEMO";
/// The theme.
const THEME: &str = "OPENRECORD_UI_THEME";
/// What has keyboard focus.
const FOCUS: &str = "OPENRECORD_UI_FOCUS";

/// What `OPENRECORD_UI_START` opens.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Start {
    /// A category's page.
    Category(SettingsCategory),
    /// The platform picker.
    Picker,
    /// The form adding a destination on the platform with this id.
    Add(String),
    /// The form editing the destination at this position, from 1.
    Edit(usize),
    /// The removal question of the destination at this position, from 1.
    Remove(usize),
}

/// What `OPENRECORD_UI_DEMO` asks for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Demo {
    destinations: bool,
    catalog: bool,
    invalid: bool,
}

/// What `OPENRECORD_UI_THEME` asks for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Theme {
    kind: Option<ThemeKind>,
    opaque: bool,
}

/// What `OPENRECORD_UI_FOCUS` asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Focus {
    /// The category rail.
    Rail,
    /// A field of the add flow.
    Field(Field),
    /// A control of the pages, by the name and number of its focus handle.
    Control(String, u64),
}

/// Everything the variables ask for, and what could not be understood.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Request {
    start: Option<Start>,
    demo: Demo,
    theme: Theme,
    focus: Option<Focus>,
    problems: Vec<String>,
}

impl Request {
    /// Read the variables through `var`, which returns a variable's value
    /// if it is set.
    fn read(var: impl Fn(&str) -> Option<String>) -> Self {
        let set = |name: &str| var(name).filter(|value| !value.trim().is_empty());
        let mut request = Self::default();
        let mut problems = Vec::new();
        if let Some(value) = set(START) {
            match parse_start(&value) {
                Ok(start) => request.start = Some(start),
                Err(problem) => problems.push(problem),
            }
        }
        if let Some(value) = set(DEMO) {
            match parse_demo(&value) {
                Ok(demo) => request.demo = demo,
                Err(problem) => problems.push(problem),
            }
        }
        if let Some(value) = set(THEME) {
            match parse_theme(&value) {
                Ok(theme) => request.theme = theme,
                Err(problem) => problems.push(problem),
            }
        }
        if let Some(value) = set(FOCUS) {
            match parse_focus(&value) {
                Ok(focus) => request.focus = Some(focus),
                Err(problem) => problems.push(problem),
            }
        }
        request.problems = problems;
        request
    }
}

/// Parse `OPENRECORD_UI_START`.
fn parse_start(value: &str) -> Result<Start, String> {
    let problem = || {
        format!(
            "{START}={value} is not understood: use settings/<category>, or \
             settings/destinations/ followed by add, add/<platform>, edit/<n> or remove/<n>."
        )
    };
    let parts: Vec<&str> = value.trim().trim_matches('/').split('/').collect();
    let ["settings", slug, action @ ..] = parts.as_slice() else {
        return Err(problem());
    };
    let category = SettingsCategory::from_slug(slug).ok_or_else(problem)?;
    let position = |text: &str| {
        text.parse::<usize>()
            .ok()
            .filter(|position| *position > 0)
            .ok_or_else(problem)
    };
    match (category, action) {
        (_, []) => Ok(Start::Category(category)),
        (SettingsCategory::Destinations, ["add"]) => Ok(Start::Picker),
        (SettingsCategory::Destinations, ["add", platform]) if !platform.is_empty() => {
            Ok(Start::Add((*platform).to_owned()))
        }
        (SettingsCategory::Destinations, ["edit", n]) => position(n).map(Start::Edit),
        (SettingsCategory::Destinations, ["remove", n]) => position(n).map(Start::Remove),
        _ => Err(problem()),
    }
}

/// Parse `OPENRECORD_UI_DEMO`.
fn parse_demo(value: &str) -> Result<Demo, String> {
    let mut demo = Demo::default();
    for word in words(value) {
        match word {
            "destinations" => demo.destinations = true,
            "catalog" => demo.catalog = true,
            "invalid" => demo.invalid = true,
            other => {
                return Err(format!(
                    "{DEMO}: \"{other}\" is not understood: use destinations, catalog or invalid."
                ))
            }
        }
    }
    Ok(demo)
}

/// Parse `OPENRECORD_UI_THEME`.
fn parse_theme(value: &str) -> Result<Theme, String> {
    let mut theme = Theme::default();
    for word in words(value) {
        match word {
            "dark" => theme.kind = Some(ThemeKind::DarkGlass),
            "light" => theme.kind = Some(ThemeKind::LightGlass),
            "opaque" => theme.opaque = true,
            other => {
                return Err(format!(
                    "{THEME}: \"{other}\" is not understood: use dark or light, and opaque."
                ))
            }
        }
    }
    Ok(theme)
}

/// Parse `OPENRECORD_UI_FOCUS`.
fn parse_focus(value: &str) -> Result<Focus, String> {
    let value = value.trim();
    Ok(match value {
        "rail" => Focus::Rail,
        "search" => Focus::Field(Field::Search),
        "channel" => Focus::Field(Field::Channel),
        "url" => Focus::Field(Field::Url),
        "key" => Focus::Field(Field::Key),
        _ => {
            let control = value.split_once('/').and_then(|(kind, index)| {
                let index = index.parse::<u64>().ok()?;
                (!kind.is_empty()).then(|| Focus::Control(kind.to_owned(), index))
            });
            control.ok_or_else(|| {
                format!(
                    "{FOCUS}={value} is not understood: use rail, search, channel, url, key \
                     or <kind>/<n>."
                )
            })?
        }
    })
}

/// The non-empty, trimmed words of a comma-separated list.
fn words(value: &str) -> impl Iterator<Item = &str> {
    value
        .split(',')
        .map(str::trim)
        .filter(|word| !word.is_empty())
}

/// The debug start state the view keeps.
#[derive(Debug, Default)]
pub(super) struct DebugStart {
    /// Lines shown above the page: the synthetic catalog, and values that
    /// could not be used.
    banner: Vec<String>,
    /// What waits for the first draw, when a window is at hand.
    pending: Option<Pending>,
}

/// What waits for the first draw.
#[derive(Debug)]
struct Pending {
    theme: Theme,
    invalid: bool,
    focus: Option<Focus>,
}

/// `view` set up as the variables ask: sample data, the catalog, the
/// page. The rest waits for [`finish`].
pub(super) fn started(mut view: SettingsView, cx: &mut Context<'_, SettingsView>) -> SettingsView {
    let request = Request::read(|name| std::env::var(name).ok());
    let mut banner = request.problems;
    if request.demo.catalog {
        view.catalog = CATALOG;
        banner.push(
            "Synthetic catalog for layout checks (debug build): every platform here is made up."
                .to_owned(),
        );
    }
    if request.demo.destinations {
        if let Err(problem) = view.demo_seed(cx) {
            banner.push(problem);
        }
    }
    if let Some(start) = request.start {
        if let Err(problem) = open(&mut view, start, cx) {
            banner.push(problem);
        }
    }
    let pending = Pending {
        theme: request.theme,
        invalid: request.demo.invalid,
        focus: request.focus,
    };
    let idle = pending.theme == Theme::default() && !pending.invalid && pending.focus.is_none();
    view.debug = DebugStart {
        banner,
        pending: (!idle).then_some(pending),
    };
    view
}

/// Open the page `start` names.
fn open(
    view: &mut SettingsView,
    start: Start,
    cx: &mut Context<'_, SettingsView>,
) -> Result<(), String> {
    let destinations = SettingsCategory::Destinations;
    match start {
        Start::Category(category) => view.category = category,
        Start::Picker => {
            view.category = destinations;
            view.open_picker(cx);
        }
        Start::Add(id) => {
            view.category = destinations;
            let platform = view
                .catalog
                .iter()
                .find(|platform| platform.id == id)
                .copied()
                .ok_or_else(|| format!("{START}: no platform \"{id}\" in the catalog."))?;
            view.open_add(&platform, cx);
        }
        Start::Edit(position) | Start::Remove(position) => {
            view.category = destinations;
            let id = destination_at(position, cx)
                .ok_or_else(|| format!("{START}: there is no destination {position}."))?;
            if matches!(start, Start::Edit(_)) {
                view.open_edit(id, cx);
            } else {
                view.ask_remove(id, cx);
            }
        }
    }
    Ok(())
}

/// On the first draw: apply the theme, type into the form, and move the
/// focus, once the frame is done.
pub(super) fn finish(
    view: &mut SettingsView,
    window: &mut Window,
    cx: &mut Context<'_, SettingsView>,
) {
    let Some(pending) = view.debug.pending.take() else {
        return;
    };
    let this = cx.entity().downgrade();
    window.defer(cx, move |window, cx| {
        apply_theme(pending.theme, window, cx);
        // The view only goes away with its window; nothing to do then.
        let _ = this.update(cx, |view, cx| {
            if pending.invalid {
                if let Err(problem) = view.demo_fill_invalid(window, cx) {
                    view.debug.banner.push(problem);
                }
            }
            if let Some(focus) = pending.focus {
                match focus_handle(view, &focus, cx) {
                    Some(handle) => window.focus(&handle, cx),
                    None => view.debug.banner.push(format!(
                        "{FOCUS}: nothing to focus for {focus:?} on this page."
                    )),
                }
            }
            cx.notify();
        });
    });
}

/// Switch the whole window to `theme`, through the shell that owns the
/// appearance settings.
fn apply_theme(theme: Theme, window: &mut Window, cx: &mut App) {
    if theme == Theme::default() {
        return;
    }
    let Some(Some(shell)) = window.root::<Shell>() else {
        return;
    };
    shell.update(cx, |shell, cx| {
        shell.update_settings(
            |settings| {
                if let Some(kind) = theme.kind {
                    settings.theme = kind;
                }
                settings.opaque |= theme.opaque;
            },
            window,
            cx,
        );
    });
}

/// The focus handle `focus` names, if the page shows it.
fn focus_handle(view: &SettingsView, focus: &Focus, cx: &App) -> Option<FocusHandle> {
    match focus {
        Focus::Rail => Some(view.rail_focus.clone()),
        Focus::Field(field) => view.demo_field_focus(*field, cx),
        Focus::Control(kind, index) => view.focus.existing(kind, *index),
    }
}

/// The banner above the page, if there is anything to say.
pub(super) fn banner(debug: &DebugStart, palette: &Palette) -> Option<Div> {
    if debug.banner.is_empty() {
        return None;
    }
    let mut banner = div()
        .flex()
        .flex_col()
        .gap(px(spacing::XS))
        .max_w(px(MAX_WIDTH))
        .mb(px(spacing::L))
        .px(px(spacing::M))
        .py(px(spacing::S))
        .rounded(px(radius::MD))
        .border_1()
        .border_color(palette.shared.accent_edge)
        .text_size(px(font_size::CAPTION))
        .text_color(palette.accent_text);
    for line in &debug.banner {
        banner = banner.child(line.clone());
    }
    Some(banner)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn read(vars: &[(&str, &str)]) -> Request {
        let vars: HashMap<String, String> = vars
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect();
        Request::read(|name| vars.get(name).cloned())
    }

    #[test]
    fn start_opens_categories_and_the_destination_flow() {
        assert_eq!(
            parse_start("settings/general"),
            Ok(Start::Category(SettingsCategory::General))
        );
        assert_eq!(
            parse_start(" /settings/recording/ "),
            Ok(Start::Category(SettingsCategory::Recording))
        );
        assert_eq!(parse_start("settings/destinations/add"), Ok(Start::Picker));
        assert_eq!(
            parse_start("settings/destinations/add/custom"),
            Ok(Start::Add("custom".to_owned()))
        );
        assert_eq!(
            parse_start("settings/destinations/edit/2"),
            Ok(Start::Edit(2))
        );
        assert_eq!(
            parse_start("settings/destinations/remove/1"),
            Ok(Start::Remove(1))
        );
    }

    #[test]
    fn start_rejects_what_it_cannot_open() {
        for value in [
            "",
            "settings",
            "production/general",
            "settings/nowhere",
            "settings//general",
            "settings/general/add",
            "settings/accounts/add/custom",
            "settings/destinations/edit/0",
            "settings/destinations/edit/x",
            "settings/destinations/remove",
            "settings/destinations/add/custom/more",
        ] {
            assert!(parse_start(value).is_err(), "{value} should be rejected");
        }
    }

    #[test]
    fn demo_and_theme_take_comma_separated_words() {
        assert_eq!(
            parse_demo("destinations, invalid"),
            Ok(Demo {
                destinations: true,
                catalog: false,
                invalid: true,
            })
        );
        assert_eq!(
            parse_demo("catalog,"),
            Ok(Demo {
                catalog: true,
                ..Demo::default()
            })
        );
        assert!(parse_demo("1").is_err());
        assert_eq!(
            parse_theme("light,opaque"),
            Ok(Theme {
                kind: Some(ThemeKind::LightGlass),
                opaque: true,
            })
        );
        assert_eq!(
            parse_theme("dark"),
            Ok(Theme {
                kind: Some(ThemeKind::DarkGlass),
                opaque: false,
            })
        );
        assert!(parse_theme("sepia").is_err());
    }

    #[test]
    fn focus_names_fields_and_controls() {
        assert_eq!(parse_focus("rail"), Ok(Focus::Rail));
        assert_eq!(parse_focus("key"), Ok(Focus::Field(Field::Key)));
        assert_eq!(parse_focus("search"), Ok(Focus::Field(Field::Search)));
        assert_eq!(
            parse_focus("destination-switch/1"),
            Ok(Focus::Control("destination-switch".to_owned(), 1))
        );
        for value in ["", "/1", "add-destination", "add-destination/x"] {
            assert!(parse_focus(value).is_err(), "{value} should be rejected");
        }
    }

    #[test]
    fn unset_or_blank_variables_ask_for_nothing() {
        assert_eq!(read(&[]), Request::default());
        assert_eq!(read(&[(START, "  "), (DEMO, "")]), Request::default());
    }

    #[test]
    fn every_variable_is_read_and_problems_are_collected() {
        let request = read(&[
            (START, "settings/destinations/add/custom"),
            (DEMO, "destinations,invalid"),
            (THEME, "light"),
            (FOCUS, "key"),
        ]);
        assert_eq!(request.start, Some(Start::Add("custom".to_owned())));
        assert!(request.demo.destinations && request.demo.invalid);
        assert_eq!(request.theme.kind, Some(ThemeKind::LightGlass));
        assert_eq!(request.focus, Some(Focus::Field(Field::Key)));
        assert_eq!(request.problems, Vec::<String>::new());

        let request = read(&[(START, "settings/nowhere"), (THEME, "sepia")]);
        assert_eq!(request.start, None);
        assert_eq!(request.problems.len(), 2);
    }
}

//! The report of an import (ADR-0457): what became of each scene, source
//! and filter of another program's file, in a dialog over the tab. A choice
//! above the list counts each state and shows one alone. Where a plugin the
//! registry offers stands for something, a button opens its page in the
//! Marketplace, where it is reviewed before it is installed: nothing is
//! downloaded or installed from here.
//!
//! The Scenes panel and Settings hand their lines to [`show`]. Names are the
//! user's own: shown, never logged.

use std::rc::Rc;

use gpui::{
    div, prelude::*, AnyElement, App, Context, Div, Entity, EventEmitter, FocusHandle, FontWeight,
    Global, KeyDownEvent, MouseButton, Role, ScrollHandle, SharedString, Window,
};
use openrecord_application::ports::scene_report::{
    ImportLine, ImportReason, ImportState, ImportedThing,
};
use openrecord_application::services::import_report::{ImportReport, ReportLine};
use openrecord_domain::plugin::PluginId;

use crate::components::{
    button, focus_ring, icon_button, kept_focus, menu_fill, segmented, status_pill, tab_stop,
    ButtonKind, IconName, OnChange, StatusTone, RING_ROOM,
};
use crate::locale::{self, fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::{Appearance, Palette};
use crate::tokens::{font_size, line_height, px, radius, spacing, ui_scale};

/// Widest the dialog is drawn.
const WIDTH: f32 = 860.0;
/// Room it keeps from the window's edges.
const MARGIN: f32 = 24.0;
/// Lines drawn at first, and added by the button under them.
const PAGE: usize = 100;
/// How far an arrow and a page key scroll the list, in pixels.
const LINE_STEP: f32 = 48.0;
const PAGE_STEP: f32 = 320.0;
/// More Tab stops than the dialog and the tab behind it can hold: where the
/// search for the next one inside gives up.
const STOPS: usize = 512;

/// What the dialog asks of the shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ImportReportEvent {
    /// Show the page of this plugin in the Marketplace.
    OpenPlugin(PluginId),
}

/// The dialog, for the views that import.
#[derive(Clone)]
struct ImportReportHandle(Entity<ImportReportView>);

impl Global for ImportReportHandle {}

/// The dialog of the last import.
pub(super) struct ImportReportView {
    report: Rc<ImportReport>,
    open: bool,
    /// The state shown alone; `None` for all.
    state: Option<ImportState>,
    /// Most lines drawn.
    most: usize,
    focus: FocusHandle,
    states_focus: FocusHandle,
    list_focus: FocusHandle,
    scroll: ScrollHandle,
    /// Whether it took the focus, and what had it before.
    placed: bool,
    back: Option<FocusHandle>,
}

impl EventEmitter<ImportReportEvent> for ImportReportView {}

/// Show what became of `lines`; nothing for a file of ours, which has none.
pub(in crate::views) fn show(lines: Vec<ImportLine>, cx: &mut App) {
    let Some(handle) = cx.try_global::<ImportReportHandle>().cloned() else {
        return;
    };
    if lines.is_empty() {
        return;
    }
    // The last list accepted, from memory: nothing is asked of the network.
    let shelf = cx
        .try_global::<UiServices>()
        .and_then(|services| services.plugin_registry.as_ref()?.shelf());
    let report = ImportReport::new(lines, shelf.as_ref());
    handle.0.update(cx, |view, cx| {
        view.report = Rc::new(report);
        view.reopen(cx);
    });
}

/// Whether there is a report to show again.
pub(in crate::views) fn has_last(cx: &App) -> bool {
    cx.try_global::<ImportReportHandle>()
        .is_some_and(|handle| !handle.0.read(cx).report.lines.is_empty())
}

/// Show the last report again.
pub(in crate::views) fn show_last(cx: &mut App) {
    if let Some(handle) = cx.try_global::<ImportReportHandle>().cloned() {
        handle.0.update(cx, ImportReportView::reopen);
    }
}

impl ImportReportView {
    /// The dialog, closed, which [`show`] opens from now on.
    pub(super) fn install(cx: &mut App) -> Entity<Self> {
        let view = cx.new(|cx| Self {
            report: Rc::default(),
            open: false,
            state: None,
            most: PAGE,
            focus: cx.focus_handle(),
            states_focus: cx.focus_handle().tab_stop(true),
            list_focus: cx.focus_handle().tab_stop(true),
            scroll: ScrollHandle::new(),
            placed: false,
            back: None,
        });
        cx.set_global(ImportReportHandle(view.clone()));
        view
    }

    /// Whether the dialog is open and holds the focus.
    pub(super) fn holds_focus(&self, window: &Window, cx: &App) -> bool {
        self.open && self.focus.contains_focused(window, cx)
    }

    #[cfg(test)]
    pub(in crate::views) const fn is_open(&self) -> bool {
        self.open
    }

    #[cfg(test)]
    pub(in crate::views) const fn put_away(&mut self) {
        self.open = false;
    }

    fn reopen(&mut self, cx: &mut Context<'_, Self>) {
        self.open = true;
        self.show_state(None, cx);
    }

    fn show_state(&mut self, state: Option<ImportState>, cx: &mut Context<'_, Self>) {
        self.state = state;
        self.most = PAGE;
        self.scroll.set_offset(gpui::Point::default());
        cx.notify();
    }

    /// Close the dialog; the focus goes back where it was.
    fn close(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.open = false;
        self.placed = false;
        if let Some(back) = self.back.take() {
            window.focus(&back, cx);
        }
        cx.notify();
    }

    /// Escape closes the dialog, and Tab stays in it.
    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<'_, Self>) {
        let modifiers = event.keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform {
            return;
        }
        match event.keystroke.key.as_str() {
            "escape" => self.close(window, cx),
            "tab" => {
                for _ in 0..STOPS {
                    if modifiers.shift {
                        window.focus_prev(cx);
                    } else {
                        window.focus_next(cx);
                    }
                    let inside = self.focus.contains_focused(window, cx);
                    if inside && !self.focus.is_focused(window) {
                        break;
                    }
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    /// The list scrolls from the keyboard.
    fn on_list_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<'_, Self>) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let most = f32::from(self.scroll.max_offset().y).abs();
        let at = -f32::from(self.scroll.offset().y);
        let to = match event.keystroke.key.as_str() {
            "up" => at - LINE_STEP,
            "down" => at + LINE_STEP,
            "pageup" => at - PAGE_STEP,
            "pagedown" => at + PAGE_STEP,
            "home" => 0.0,
            "end" => most,
            _ => return,
        };
        let mut offset = self.scroll.offset();
        offset.y = gpui::px(-to.clamp(0.0, most));
        self.scroll.set_offset(offset);
        cx.stop_propagation();
        cx.notify();
    }

    /// The choice of a state, each with its count.
    fn states(&self, look: &Look<'_>, window: &Window, cx: &Context<'_, Self>) -> AnyElement {
        let counted = |state: Key, count: usize| {
            let slots = [
                ("state", text(state, look.language)),
                ("count", &count.to_string()),
            ];
            SharedString::from(fill(Key::ImportReportCount, look.language, &slots))
        };
        let options: Vec<SharedString> =
            std::iter::once(counted(Key::ImportReportAll, self.report.lines.len()))
                .chain(
                    ImportState::ALL
                        .map(|state| counted(state_name(state), self.report.count(state))),
                )
                .collect();
        let selected = self.state.map_or(0, |shown| {
            ImportState::ALL
                .iter()
                .position(|state| *state == shown)
                .map_or(0, |index| index + 1)
        });
        let this = cx.entity().downgrade();
        let on_state: OnChange<usize> = Rc::new(move |index: usize, _, cx: &mut App| {
            let state = index
                .checked_sub(1)
                .and_then(|index| ImportState::ALL.get(index).copied());
            let _ = this.update(cx, |view, cx| view.show_state(state, cx));
        });
        let ringed = window.last_input_was_keyboard() && self.states_focus.is_focused(window);
        segmented(
            "import-report-states",
            &options,
            selected,
            &self.states_focus,
            ringed,
            look.palette,
            &on_state,
        )
        .aria_label(text(Key::ImportReportShow, look.language))
        .flex_wrap()
        .into_any_element()
    }

    /// The lines in the state chosen.
    fn list(&self, look: &Look<'_>, window: &mut Window, cx: &mut Context<'_, Self>) -> AnyElement {
        let report = Rc::clone(&self.report);
        let all = report.in_state(self.state).count();
        let mut rows: Vec<AnyElement> = report
            .in_state(self.state)
            .take(self.most)
            .enumerate()
            .map(|(place, line)| self.row(place, line, look, window, cx))
            .collect();
        if rows.is_empty() {
            let none = text(Key::ImportReportNone, look.language);
            rows.push(look.caption(none).into_any_element());
        }
        let left = all.saturating_sub(self.most);
        if left > 0 {
            let next = left.min(PAGE).to_string();
            let label = fill(Key::ImportReportMore, look.language, &[("count", &next)]);
            let more = button(
                "import-report-more",
                label,
                ButtonKind::Secondary,
                false,
                look.palette,
            )
            .debug_selector(|| "import-report-more".to_owned())
            .on_click(cx.listener(|view, _, _, cx| {
                view.most += PAGE;
                cx.notify();
            }));
            let key = "import-report-more";
            let more = tab_stop(more, key, radius::MD, look.palette, window, cx);
            rows.push(div().flex().child(more).into_any_element());
        }
        let ringed = window.last_input_was_keyboard() && self.list_focus.is_focused(window);
        div()
            .id("import-report-list-stop")
            .role(Role::List)
            .aria_label(text(Key::ImportReportTitle, look.language))
            .track_focus(&self.list_focus)
            .on_key_down(cx.listener(Self::on_list_key))
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .rounded(px(radius::MD))
            .child(
                div()
                    .id("import-report-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .p(px(RING_ROOM))
                    .flex()
                    .flex_col()
                    .gap(px(spacing::S))
                    .children(rows),
            )
            .when(ringed, |list| {
                list.child(focus_ring(radius::MD, 0.0, look.palette))
            })
            .into_any_element()
    }

    /// One line: its name, what it is, why, its state, and the way to the
    /// plugin that stands for it.
    fn row(
        &self,
        place: usize,
        line: &ReportLine,
        look: &Look<'_>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let said = Words::of(line, look.language);
        let palette = look.palette;
        let row = div()
            .id(("import-report-row", place))
            .debug_selector(move || format!("import-report-row-{place}"))
            .role(Role::ListItem)
            .aria_label(said.whole(look.language))
            .flex_none()
            .flex()
            .flex_wrap()
            .items_start()
            .gap(px(spacing::M))
            .p(px(spacing::S))
            .rounded(px(radius::MD))
            .bg(palette.raised)
            .child(
                div()
                    .flex_1()
                    .min_w(px(240.0))
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .child(said.name.clone()),
                    )
                    .child(look.caption(said.what.clone()))
                    .children(said.why.iter().map(|why| {
                        div()
                            .text_size(px(font_size::CAPTION))
                            .text_color(palette.text)
                            .child(why.clone())
                    })),
            )
            .child(status_pill(said.state, tone(line.line.state), palette));
        let Some(plugin) = &line.offered else {
            return row.into_any_element();
        };
        let id = plugin.id.clone();
        let names = [("plugin", plugin.name.as_str()), ("name", &said.name)];
        let label = text(Key::ImportReportOpen, look.language);
        let kind = ButtonKind::Secondary;
        let key = ("import-report-open", place);
        let open = button(key, label, kind, false, palette)
            .aria_label(fill(Key::ImportReportOpenName, look.language, &names))
            .debug_selector(move || format!("import-report-open-{place}"))
            .on_click(cx.listener(move |view, _, window, cx| {
                view.close(window, cx);
                cx.emit(ImportReportEvent::OpenPlugin(id.clone()));
            }));
        let focus = kept_focus(key, window, cx);
        let focused = focus.is_focused(window) && window.last_input_was_keyboard();
        if focused {
            // Tab reaches a button that may be under the edge of the list.
            self.scroll.scroll_to_item(place);
        }
        let open = open.relative().track_focus(&focus).when(focused, |open| {
            open.child(focus_ring(radius::MD, 1.0, palette))
        });
        row.child(open).into_any_element()
    }

    fn header(
        look: &Look<'_>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement {
        let close = icon_button("import-report-close", IconName::Close, false, look.palette)
            .role(Role::Button)
            .aria_label(text(Key::ImportReportClose, look.language))
            .debug_selector(|| "import-report-close".to_owned())
            .on_click(cx.listener(|view, _, window, cx| view.close(window, cx)));
        let key = "import-report-close";
        let close = tab_stop(close, key, radius::SM, look.palette, window, cx);
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(spacing::M))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(font_size::TITLE))
                            .line_height(px(line_height::TITLE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(text(Key::ImportReportTitle, look.language)),
                    )
                    .child(look.caption(text(Key::ImportReportIntro, look.language))),
            )
            .child(close)
    }
}

/// What the parts of the dialog are drawn with.
struct Look<'a> {
    palette: &'a Palette,
    language: Language,
}

impl Look<'_> {
    fn caption(&self, words: impl Into<SharedString>) -> Div {
        div()
            .text_size(px(font_size::CAPTION))
            .text_color(self.palette.text_muted)
            .child(words.into())
    }
}

/// How a state reads at a glance; its name always stands beside.
const fn tone(state: ImportState) -> StatusTone {
    match state {
        ImportState::Compatible | ImportState::Converted => StatusTone::Accent,
        ImportState::Partly | ImportState::PluginNeeded => StatusTone::Warning,
        ImportState::NotSupported => StatusTone::Neutral,
    }
}

const fn state_name(state: ImportState) -> Key {
    match state {
        ImportState::Compatible => Key::ImportReportCompatible,
        ImportState::Converted => Key::ImportReportConverted,
        ImportState::Partly => Key::ImportReportPartly,
        ImportState::PluginNeeded => Key::ImportReportPluginNeeded,
        ImportState::NotSupported => Key::ImportReportNotSupported,
    }
}

const fn thing_name(thing: ImportedThing) -> Key {
    match thing {
        ImportedThing::Scene => Key::ImportReportScene,
        ImportedThing::Group => Key::ImportReportGroup,
        ImportedThing::Source => Key::ImportReportSource,
        ImportedThing::Filter => Key::ImportReportFilter,
        ImportedThing::Shortcuts => Key::ImportReportShortcuts,
        ImportedThing::Transition => Key::ImportReportTransition,
        ImportedThing::Script => Key::ImportReportScript,
    }
}

const fn why(reason: ImportReason) -> Key {
    match reason {
        ImportReason::Target => Key::ImportWhyTarget,
        ImportReason::Content => Key::ImportWhyContent,
        ImportReason::Sound => Key::ImportWhySound,
        ImportReason::SoundEffect => Key::ImportWhySoundEffect,
        ImportReason::Volume => Key::ImportWhyVolume,
        ImportReason::Unused => Key::ImportWhyUnused,
        ImportReason::Missing => Key::ImportWhyMissing,
        ImportReason::OwnerLeftOut => Key::ImportWhyOwnerLeftOut,
        ImportReason::NotOnSource => Key::ImportWhyNotOnSource,
        ImportReason::Blend => Key::ImportWhyBlend,
        ImportReason::Scaling => Key::ImportWhyScaling,
        ImportReason::Bounds => Key::ImportWhyBounds,
        ImportReason::GroupBox => Key::ImportWhyGroupBox,
        ImportReason::ItemTransition => Key::ImportWhyItemTransition,
        ImportReason::Nested => Key::ImportWhyNested,
        ImportReason::Folders => Key::ImportWhyFolders,
        ImportReason::TooMany => Key::ImportWhyTooMany,
        ImportReason::Font => Key::ImportWhyFont,
        ImportReason::CropOff => Key::ImportWhyCropOff,
        ImportReason::CropBySize => Key::ImportWhyCropBySize,
        ImportReason::MaskKind => Key::ImportWhyMaskKind,
        ImportReason::Strength => Key::ImportWhyStrength,
        ImportReason::Settings => Key::ImportWhySettings,
        ImportReason::NeverBrought => Key::ImportWhyNeverBrought,
    }
}

/// A line in words.
struct Words {
    name: String,
    /// What it is, on what, and its kind in the other program.
    what: String,
    state: &'static str,
    /// What was lost, or why it was left out.
    why: Vec<String>,
}

impl Words {
    fn of(said: &ReportLine, language: Language) -> Self {
        let line = &said.line;
        let thing = text(thing_name(line.thing), language);
        let mut what = match &line.of {
            Some(owner) => fill(Key::ImportReportFilterOf, language, &[("name", owner)]),
            None => thing.to_owned(),
        };
        if !line.id.is_empty() {
            what.push_str(" · ");
            what.push_str(&line.id);
        }
        let mut reasons: Vec<String> = line
            .reasons
            .iter()
            .map(|reason| {
                let names = [("names", &*line.settings.join(", "))];
                fill(why(*reason), language, &names)
            })
            .collect();
        if let Some(plugin) = &said.offered {
            let name = [("plugin", plugin.name.as_str())];
            reasons.push(fill(Key::ImportReportOffered, language, &name));
        } else if said.no_equivalent_yet {
            reasons.push(text(Key::ImportReportNotYet, language).to_owned());
        } else if line.state == ImportState::NotSupported && reasons.is_empty() {
            reasons.push(text(Key::ImportReportNothing, language).to_owned());
        }
        Self {
            name: if line.name.is_empty() {
                thing.to_owned()
            } else {
                line.name.clone()
            },
            what,
            state: text(state_name(line.state), language),
            why: reasons,
        }
    }

    /// The whole line, as a screen reader says it.
    fn whole(&self, language: Language) -> String {
        let slots = [
            ("name", self.name.as_str()),
            ("thing", &self.what),
            ("state", self.state),
            ("why", &self.why.join(" ")),
        ];
        fill(Key::ImportReportRow, language, &slots)
            .trim_end()
            .to_owned()
    }
}

impl Render for ImportReportView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        if !self.open {
            return div().into_any_element();
        }
        if !self.placed {
            self.placed = true;
            self.back = window.focused(cx);
            let focus = self.focus.clone();
            window.defer(cx, move |window, cx| window.focus(&focus, cx));
        }
        let palette = cx.global::<Appearance>().settings.palette();
        let look = Look {
            palette: &palette,
            language: locale::language(cx),
        };
        let room = f32::from(window.viewport_size().width) / ui_scale() - 2.0 * MARGIN;
        let panel = div()
            .id("import-report")
            .debug_selector(|| "import-report".to_owned())
            .role(Role::Dialog)
            .aria_label(text(Key::ImportReportTitle, look.language))
            .track_focus(&self.focus)
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_key_down(cx.listener(Self::on_key))
            .flex()
            .flex_col()
            .gap(px(spacing::M))
            .w(px(room.min(WIDTH)))
            .h_full()
            .max_h(px(720.0))
            .p(px(spacing::L))
            .rounded(px(radius::LG))
            .bg(menu_fill(&palette))
            .border_1()
            .border_color(palette.border)
            .text_color(palette.text)
            .child(Self::header(&look, window, cx))
            .child(self.states(&look, window, cx))
            .child(self.list(&look, window, cx));
        div()
            .id("import-report-backdrop")
            .absolute()
            .inset_0()
            .p(px(MARGIN))
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::black().opacity(0.45))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, _, window, cx| {
                    cx.stop_propagation();
                    view.close(window, cx);
                }),
            )
            .child(panel)
            .into_any_element()
    }
}

//! Production tab: page composition (TASK.md 11.4 to 11.6, ADR-0041).
//!
//! The workspace over a transport bar. The left rail holds scenes and
//! sources; the centre holds the preview stage, which takes every pixel
//! the rails leave, over the mixer when it is docked there; the right rail
//! holds the channels, at most one on-demand drawer, and the mixer when it
//! is docked there, so no surface ever covers the preview. Splitters sit
//! in the gaps. See `docs/design/visual-direction.md`, "Production
//! workspace".
//!
//! The sizes come from `workspace::model`, which needs the room the
//! workspace has: a container query lays the parts out once that room is
//! known, in the same frame. The scenes rail, the stage, the right rail,
//! the mixer's header and strips and the transport bar are embedded as
//! cached views at definite sizes, so a preview frame redraws the stage
//! only and reuses what the others drew (`views/kept.rs`).

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    container_query, div, prelude::*, AnyElement, Context, Div, Entity, FocusHandle, FontWeight,
    Pixels, SharedString, Size, StyleRefinement, Window,
};
use openrecord_application::ports::panel_windows::PanelKind;
use openrecord_application::ports::workspace::WorkspaceLayout;

use super::chat::ChatPanel;
use super::delay_control::QuickDelay;
use super::scenes::ScenesRail;
use super::surfaces::Drawer;
use super::workspace::model::{self, Arrangement, MixerPlace, GAP};
use super::workspace::{splitter_value, Handle, StageHost};
use super::{channels, drawers, mixer, panels, transport, ProductionView};
use crate::components::{
    splitter, OnChange, Splitter, SplitterInput, GHOST_HEIGHT, GHOST_LINE_HEIGHT,
};
use crate::theme::{Appearance, Palette};
use crate::tokens::{design, font_size, px, spacing};
use crate::views::kept::{follows, Kept};
use crate::views::screen_reader;

/// Render the Production tab.
pub(super) fn render(
    view: &ProductionView,
    palette: &Palette,
    window: &mut Window,
    cx: &mut Context<'_, ProductionView>,
) -> Div {
    let parts = Parts::new(view, palette, window, cx);
    div()
        .size_full()
        .flex()
        .flex_col()
        .gap(px(spacing::M))
        .child(
            div().relative().flex_1().min_h(px(0.0)).child(
                container_query(move |size, _, _| parts.place(size))
                    .absolute()
                    .top_0()
                    .left_0(),
            ),
        )
        .child(screen_reader::cached(
            view.kept.transport.clone(),
            transport::embedded(),
            window.is_a11y_active(),
        ))
}

/// The parts of the tab that a preview frame leaves as they are.
pub(super) struct KeptParts {
    /// The channels and the drawer.
    right: Entity<Kept<ProductionView>>,
    pub(super) mixer_header: Entity<Kept<ProductionView>>,
    transport: Entity<Kept<ProductionView>>,
}

impl KeptParts {
    /// The parts of a new Production view, which reads `delay` and `chat`.
    pub(super) fn new(
        delay: &Entity<QuickDelay>,
        chat: &Entity<ChatPanel>,
        cx: &mut Context<'_, ProductionView>,
    ) -> Self {
        let right = Kept::new(
            |view, window, cx| {
                let palette = cx.global::<Appearance>().settings.palette();
                right_rail(view, &palette, window, cx)
                    .size_full()
                    .into_any_element()
            },
            cx,
        );
        // The drawer's title is the chat's.
        follows(&right, chat, cx);
        let mixer_header = Kept::new(
            |view, window, cx| {
                let palette = cx.global::<Appearance>().settings.palette();
                mixer::header(view, &palette, window, cx)
                    .size_full()
                    .into_any_element()
            },
            cx,
        );
        let transport = Kept::new(
            |view, window, cx| {
                let palette = cx.global::<Appearance>().settings.palette();
                let compact = transport::is_compact(window.viewport_size().width);
                transport::render(view, &palette, compact, window, cx)
                    .size_full()
                    .into_any_element()
            },
            cx,
        );
        // Whether it has the quick control at all.
        follows(&transport, delay, cx);
        Self {
            right,
            mixer_header,
            transport,
        }
    }

    /// How often each was drawn.
    #[cfg(test)]
    pub(super) fn draws(&self, cx: &gpui::App) -> [usize; 3] {
        [&self.right, &self.mixer_header, &self.transport].map(|part| part.read(cx).draws)
    }
}

/// One splitter, ready to be placed once its pane's size is known.
struct SplitterPart {
    focus: FocusHandle,
    ringed: bool,
    dragging: bool,
    input: OnChange<SplitterInput>,
}

/// The right rail, as the workspace shows it.
enum RightRail {
    /// Drawn with the tab: the library in it has its own cache.
    WithLibrary(Div),
    Kept(Entity<Kept<ProductionView>>),
}

/// The workspace's parts, built before the room is known and placed in it.
struct Parts {
    layout: WorkspaceLayout,
    scenes: Entity<ScenesRail>,
    stage: Entity<StageHost>,
    /// The channels and the drawer; `None` in preview only or when folded.
    right: Option<RightRail>,
    /// The mixer; `None` in preview only.
    mixer: Option<Div>,
    /// The splitters, in the order of [`Handle`].
    splitters: [SplitterPart; 3],
    palette: Palette,
    /// Where the arrangement is written for the splitters' input.
    arranged: Rc<Cell<Option<Arrangement>>>,
    /// Whether a screen reader is attached: the rail and the stage are
    /// then drawn afresh every frame (`views/screen_reader.rs`).
    read: bool,
}

impl Parts {
    fn new(
        view: &ProductionView,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, ProductionView>,
    ) -> Self {
        let workspace = &view.workspace;
        // A panel in its own window leaves its room (ADR-0315).
        let layout = view
            .panels
            .docked(workspace.layout(), view.right_rail_used());
        let mixer_docked = !view.panels.is_out(PanelKind::Mixer);
        let keyboard = window.last_input_was_keyboard();
        let drag = workspace.drag.map(|drag| drag.handle);
        let part = |handle: Handle| {
            let focus = workspace.focus.splitter(handle).clone();
            SplitterPart {
                ringed: keyboard && focus.is_focused(window),
                focus,
                dragging: drag == Some(handle),
                input: Rc::clone(workspace.inputs.of(handle)),
            }
        };
        let splitters = [part(Handle::Left), part(Handle::Right), part(Handle::Mixer)];
        let shown = !layout.preview_only;
        Self {
            layout,
            scenes: view.scenes.clone(),
            stage: workspace.stage_host.clone(),
            right: (shown && !layout.collapsed.right_rail).then(|| {
                if view.surfaces.drawer() == Some(Drawer::Library) {
                    RightRail::WithLibrary(right_rail(view, palette, window, cx))
                } else {
                    RightRail::Kept(view.kept.right.clone())
                }
            }),
            mixer: (shown && mixer_docked).then(|| mixer::render(view, palette, window, cx)),
            splitters,
            palette: *palette,
            arranged: Rc::clone(&workspace.arranged),
            read: window.is_a11y_active(),
        }
    }

    /// The splitter of `handle` in `arranged`, or a plain gap when its
    /// pane cannot be resized.
    fn splitter(&self, handle: Handle, arranged: &Arrangement) -> AnyElement {
        let Some(value) = splitter_value(arranged, handle) else {
            return gap(handle);
        };
        let part = &self.splitters[handle.index()];
        splitter(
            &Splitter {
                id: handle.id(),
                label: handle.label(),
                axis: handle.axis(),
                grows: handle.grows(),
                value,
                dragging: part.dragging,
                focus: &part.focus,
                ringed: part.ringed,
            },
            GAP,
            &self.palette,
            &part.input,
        )
    }

    /// Lay the parts out in a room of `size`. The arrangement is in design
    /// pixels, drawn through `tokens::px`, so the room is measured in them
    /// too at every interface scale.
    fn place(self, size: Size<Pixels>) -> Div {
        let arranged = model::arrange(&self.layout, design(size.width), design(size.height));
        self.arranged.set(Some(arranged));
        let left_bar = arranged
            .left
            .map(|_| self.splitter(Handle::Left, &arranged));
        let right_bar = arranged
            .right
            .map(|_| self.splitter(Handle::Right, &arranged));
        let mixer_bar = self.splitter(Handle::Mixer, &arranged);
        let Self {
            scenes,
            stage,
            right,
            mixer,
            read,
            ..
        } = self;

        // The mixer, sized when open, under the bar that resizes it.
        let mut mixer = mixer.map(|panel| {
            let panel = match arranged.mixer.open_height() {
                Some(height) => panel.h(px(height)),
                None => panel,
            };
            div()
                .flex_none()
                .flex()
                .flex_col()
                // Headless tests find the dock by it.
                .debug_selector(|| "mixer-dock".to_owned())
                .child(mixer_bar)
                .child(panel)
        });

        let mut row = div().size_full().flex();
        if let (Some(width), Some(bar)) = (arranged.left, left_bar) {
            row = row
                .child(screen_reader::cached(
                    scenes,
                    StyleRefinement::default().w(px(width)).h_full().flex_none(),
                    read,
                ))
                .child(bar);
        }
        let mut centre = div()
            .w(px(arranged.stage_width))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .child(screen_reader::cached(
                stage,
                StyleRefinement::default().w_full().flex_1().min_h(px(0.0)),
                read,
            ));
        if let MixerPlace::Bottom(_) = arranged.mixer {
            centre = centre.children(mixer.take());
        }
        row = row.child(centre);
        if let (Some(width), Some(bar), Some(rail)) = (arranged.right, right_bar, right) {
            let mut column = div()
                .w(px(width))
                .h_full()
                .flex_none()
                .flex()
                .flex_col()
                .child(match rail {
                    RightRail::WithLibrary(rail) => rail.flex_1().into_any_element(),
                    RightRail::Kept(rail) => screen_reader::cached(
                        rail,
                        StyleRefinement::default().w_full().flex_1().min_h(px(0.0)),
                        read,
                    ),
                });
            #[cfg(test)]
            {
                column = column.debug_selector(|| "right-rail".to_owned());
            }
            if let MixerPlace::Right(_) = arranged.mixer {
                column = column.children(mixer.take());
            }
            row = row.child(bar).child(column);
        }
        row
    }
}

/// A plain gap where a splitter would be, across the axis of `handle`.
fn gap(handle: Handle) -> AnyElement {
    match handle {
        Handle::Left | Handle::Right => div().flex_none().w(px(GAP)).h_full(),
        Handle::Mixer => div().flex_none().h(px(GAP)).w_full(),
    }
    .into_any_element()
}

fn right_rail(
    view: &ProductionView,
    palette: &Palette,
    window: &mut Window,
    cx: &mut Context<'_, ProductionView>,
) -> Div {
    let drawer = view.surfaces.drawer();
    let pinned = view.surfaces.is_chat_pinned();
    let shared = drawer.is_some() || pinned;
    let rail = div().flex().flex_col().gap(px(spacing::M)).min_h(px(0.0));
    let rail = if !view.panels.is_out(PanelKind::Channels) {
        rail.child(channels::render(view, palette, shared, window, cx))
    } else if shared {
        rail
    } else {
        rail.child(panels::channels_away(palette, cx))
    };
    // A pinned chat stays above the dock (ADR-0232).
    let rail = if pinned {
        rail.child(drawers::chat(view, palette, window, cx))
    } else {
        rail
    };
    match drawer {
        Some(Drawer::Chat) => rail.child(drawers::chat(view, palette, window, cx)),
        Some(Drawer::Performance) => rail.child(drawers::performance(view, palette, window, cx)),
        Some(Drawer::Library) => rail.child(drawers::library(view, palette, window, cx)),
        None => rail,
    }
}

/// The header row of a Production panel: its title, then whatever the
/// caller appends (metadata, quiet buttons), on one 28 px line. Every run
/// on it shares the quiet buttons' even line box, so the 12 px title, the
/// 11 px metadata and the button labels sit on one baseline.
pub(super) fn panel_header(title: &'static str, palette: &Palette) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(spacing::S))
        .h(px(GHOST_HEIGHT))
        .line_height(px(GHOST_LINE_HEIGHT))
        .child(
            div()
                // Whole before anything else: what follows gives way.
                .flex_grow(1.0)
                .flex_shrink(0.0)
                .whitespace_nowrap()
                .text_size(px(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(palette.text_muted)
                .child(title),
        )
}

/// A count in a panel header: whole, or left out where the title and the
/// buttons leave it no room. Three dots would say nothing.
pub(super) fn header_count(text: impl Into<SharedString>, palette: &Palette) -> Div {
    let line = || div().flex_none().h(px(GHOST_LINE_HEIGHT));
    // One line high: what does not fit wraps to a second one, unseen.
    div()
        .flex()
        .flex_wrap()
        .flex_shrink(1.0)
        .min_w(px(0.0))
        .h(px(GHOST_LINE_HEIGHT))
        .overflow_hidden()
        .text_size(px(font_size::CAPTION))
        .text_color(palette.text_faint)
        .child(line())
        .child(line().whitespace_nowrap().child(text.into()))
}

/// Metadata at the end of a panel header, such as a note. It is cut
/// before the title is.
pub(super) fn header_meta(text: impl Into<SharedString>, palette: &Palette) -> Div {
    div()
        .flex_shrink(1.0)
        .min_w(px(0.0))
        .truncate()
        .text_size(px(font_size::CAPTION))
        .text_color(palette.text_faint)
        .child(text.into())
}

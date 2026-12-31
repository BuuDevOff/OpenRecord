//! How the transition settings and the button that opens them are drawn.

use std::rc::Rc;

use gpui::{
    div, prelude::*, App, BoxShadow, ClickEvent, Context, Div, Entity, FocusHandle, FontWeight,
    KeyDownEvent, MouseDownEvent, Role, SharedString, Stateful, Window,
};
use openrecord_domain::studio::{StudioCanvas, TransitionKind, WipeDirection};

use super::super::super::transport::reachable;
use super::super::transition_model::{
    direction_key, kind_key, range_text, summary, target_key, KINDS, RATES,
};
use super::super::{HeaderRoom, StudioBar, TARGETS};
use super::{Number, Shown, TransitionPanel, KEY_CONTEXT};
use crate::components::{
    button, chevron, field, floating_room, ghost_button, icon, menu_fill, rim, segmented, tooltip,
    ButtonKind, FieldMessage, IconName, OnChange,
};
use crate::locale::{self, fill, text, Key};
use crate::theme::{Appearance, Palette};
use crate::tokens::{font_size, icon_size, px, radius, spacing};

/// Width of a number field.
const NUMBER_WIDTH: f32 = 120.0;
/// Width of the settings: the longest choice fits on one line.
const PANEL_WIDTH: f32 = 460.0;
/// Space kept between the settings and the window's edges.
const WINDOW_MARGIN: f32 = 8.0;

/// A choice of the panel, drawn as a segmented control.
pub(super) struct Choice<'a> {
    pub(super) id: &'static str,
    pub(super) name: Key,
    pub(super) labels: Vec<SharedString>,
    /// The place of the option in use, past the last for none.
    pub(super) selected: usize,
    pub(super) focus: &'a FocusHandle,
    /// Called with the place picked.
    pub(super) pick: fn(&mut TransitionPanel, usize, &mut Context<'_, TransitionPanel>),
}

pub(super) fn caption(said: impl Into<SharedString>, palette: &Palette) -> Div {
    div()
        .text_size(px(font_size::CAPTION))
        .text_color(palette.text_muted)
        .child(said.into())
}

impl TransitionPanel {
    pub(super) fn choice(
        choice: Choice<'_>,
        palette: &Palette,
        window: &Window,
        cx: &Context<'_, Self>,
    ) -> Div {
        let Choice {
            id,
            name,
            labels,
            selected,
            focus,
            pick,
        } = choice;
        let panel = cx.weak_entity();
        let on_select: OnChange<usize> = Rc::new(move |index, _, cx| {
            // The panel goes away only with its view.
            let _ = panel.update(cx, |panel, cx| pick(panel, index, cx));
        });
        let ringed = focus.is_focused(window) && window.last_input_was_keyboard();
        let name = text(name, locale::language(cx));
        let control =
            segmented(id, &labels, selected, focus, ringed, palette, &on_select).aria_label(name);
        field(name, control, FieldMessage::None, palette)
            .flex_none()
            .max_w_full()
            .debug_selector(move || id.to_owned())
    }

    /// The field of `number` with its range under it.
    pub(super) fn number(
        &self,
        number: Number,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let (min, max) = self.range(number);
        let help = match number {
            Number::Duration | Number::Delay => Key::StudioRange,
            Number::CutPoint => Key::StudioStingerCutHelp,
        };
        let message = if self.refused == Some(number) {
            FieldMessage::Error(range_text(Key::StudioNotInRange, min, max, language).into())
        } else {
            FieldMessage::Help(range_text(help, min, max, language).into())
        };
        let id = match number {
            Number::Duration => "studio-duration",
            Number::CutPoint => "studio-cut-point",
            Number::Delay => "studio-motion-delay",
        };
        let control = div()
            .id(id)
            .debug_selector(move || id.to_owned())
            .w(px(NUMBER_WIDTH))
            .capture_key_down(cx.listener(move |panel, event: &KeyDownEvent, _, cx| {
                let modifiers = event.keystroke.modifiers;
                let up = match event.keystroke.key.as_str() {
                    "up" => true,
                    "down" => false,
                    _ => return,
                };
                if modifiers.control || modifiers.alt || modifiers.platform {
                    return;
                }
                cx.stop_propagation();
                panel.step_number(number, up, modifiers.shift, cx);
            }))
            .child(self.input(number).clone());
        field(text(number.label(), language), control, message, palette)
    }

    /// The controls of a stinger: its folder, its rate and its cut point.
    fn stinger_controls(
        &self,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Vec<Div> {
        let language = locale::language(cx);
        let choose = button(
            "studio-stinger-folder",
            text(Key::StudioStingerChoose, language),
            ButtonKind::Secondary,
            self.reading,
            palette,
        )
        .role(Role::Button)
        .debug_selector(|| "studio-stinger-folder".to_owned());
        let mut choose = reachable(choose, &self.focus.folder, radius::MD, palette, window);
        if !self.reading {
            choose = choose.on_click(cx.listener(|panel, _, _, cx| panel.choose_folder(cx)));
        }
        let stinger = self.stinger();
        // The folder's own name, for the user who chose it: drawn, never
        // logged.
        let folder = stinger
            .as_ref()
            .and_then(|stinger| stinger.folder().file_name())
            .map(|name| {
                fill(
                    Key::StudioStingerFolder,
                    language,
                    &[("folder", &name.to_string_lossy())],
                )
            });
        let chosen = div()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(spacing::XS))
            .child(choose)
            .children(folder.map(|folder| caption(folder, palette)));
        let rates = Choice {
            id: "studio-stinger-rate",
            name: Key::StudioStingerRate,
            labels: RATES.iter().map(|fps| fps.to_string().into()).collect(),
            selected: self.shown_rate(),
            focus: &self.focus.rate,
            pick: Self::set_rate,
        };
        let mut controls = vec![chosen, Self::choice(rates, palette, window, cx)];
        if stinger.is_some() && self.current().kind() == TransitionKind::Stinger {
            controls.push(self.number(Number::CutPoint, palette, cx));
        }
        controls
    }

    /// Which canvases the settings are for, and the kind.
    fn first_choices(
        &self,
        palette: &Palette,
        window: &Window,
        cx: &Context<'_, Self>,
    ) -> [Div; 2] {
        let language = locale::language(cx);
        let kind = self.kind();
        let targets = Choice {
            id: "studio-settings-canvas",
            name: Key::StudioSettingsFor,
            labels: TARGETS
                .iter()
                .map(|target| text(target_key(*target), language).into())
                .collect(),
            selected: TARGETS
                .iter()
                .position(|target| *target == self.target)
                .unwrap_or_default(),
            focus: &self.focus.target,
            pick: |panel, index, cx| {
                if let Some(target) = TARGETS.get(index) {
                    panel.set_target(*target, cx);
                }
            },
        };
        let kinds = Choice {
            id: "studio-kind",
            name: Key::StudioKind,
            labels: self
                .kinds()
                .iter()
                .map(|kind| text(kind_key(*kind), language).into())
                .collect(),
            selected: KINDS
                .iter()
                .position(|offered| *offered == kind)
                .unwrap_or(KINDS.len()),
            focus: &self.focus.kind,
            pick: |panel, index, cx| {
                if let Some(kind) = KINDS.get(index) {
                    panel.set_kind(*kind, cx);
                }
            },
        };
        [
            Self::choice(targets, palette, window, cx),
            Self::choice(kinds, palette, window, cx),
        ]
    }

    /// Where a wipe goes.
    fn directions(&self, palette: &Palette, window: &Window, cx: &Context<'_, Self>) -> Div {
        let language = locale::language(cx);
        let now = self.current().wipe_direction();
        let directions = Choice {
            id: "studio-direction",
            name: Key::StudioDirection,
            labels: WipeDirection::ALL
                .iter()
                .map(|direction| text(direction_key(*direction), language).into())
                .collect(),
            selected: WipeDirection::ALL
                .iter()
                .position(|direction| Some(*direction) == now)
                .unwrap_or_default(),
            focus: &self.focus.direction,
            pick: |panel, index, cx| {
                if let Some(direction) = WipeDirection::ALL.get(index) {
                    panel.set_direction(*direction, cx);
                }
            },
        };
        Self::choice(directions, palette, window, cx)
    }

    /// The transition of `canvas` in one line: "PC: Fade, 300 ms".
    pub(in super::super) fn canvas_line(&self, canvas: StudioCanvas, cx: &App) -> String {
        let language = locale::language(cx);
        fill(
            Key::StudioSettingsLine,
            language,
            &[
                ("canvas", text(target_key(canvas.into()), language)),
                (
                    "transition",
                    &summary(self.service.transition_for(canvas), language),
                ),
            ],
        )
    }
}

impl Render for TransitionPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let palette = cx.global::<Appearance>().settings.palette();
        let language = locale::language(cx);
        self.wire_window(window, cx);
        // An open list says so again while it is drawn.
        self.motion.listing.set(false);
        if self.shown == Shown::Opening {
            self.shown = Shown::Open;
            let focus = self.focus.kind.clone();
            // Production takes the focus back once a control drawn for the
            // first time is drawn; this runs after it.
            window.defer(cx, move |window, cx| window.focus(&focus, cx));
        }
        let kind = self.kind();
        let mut controls = div()
            .flex()
            .flex_wrap()
            .items_start()
            .gap(px(spacing::M))
            .children(self.first_choices(&palette, window, cx));
        if matches!(kind, TransitionKind::Fade | TransitionKind::Wipe) {
            controls = controls.child(self.number(Number::Duration, &palette, cx));
        }
        if kind == TransitionKind::Wipe {
            controls = controls.child(self.directions(&palette, window, cx));
        }
        if kind == TransitionKind::Motion {
            controls = controls.children(self.motion_controls(&palette, window, cx));
        }
        if self.shows_stinger() {
            controls = controls.children(self.stinger_controls(&palette, window, cx));
        }
        // One line per canvas, where they differ.
        let [pc, mobile] = StudioCanvas::ALL.map(|canvas| self.service.transition_for(canvas));
        let lines = (pc != mobile).then(|| {
            div().flex().flex_wrap().gap(px(spacing::M)).children(
                StudioCanvas::ALL.map(|canvas| caption(self.canvas_line(canvas, cx), &palette)),
            )
        });
        let most = floating_room(window, WINDOW_MARGIN);
        let shade = BoxShadow::new(px(0.0), px(8.0), palette.shared.drop).blur_radius(px(24.0));
        let mut root = div()
            .id("studio-settings")
            .key_context(KEY_CONTEXT)
            .on_action(cx.listener(Self::escape))
            .role(Role::Group)
            .aria_label(text(Key::StudioSettings, language))
            .debug_selector(|| "studio-settings".to_owned())
            .on_mouse_down_out(cx.listener(|panel, event: &MouseDownEvent, _, cx| {
                panel.dismiss(event.position, cx);
            }))
            .occlude()
            .w(px(PANEL_WIDTH))
            .max_w(most.width)
            .max_h(most.height)
            .overflow_y_scroll()
            .p(px(spacing::M))
            .rounded(px(radius::MD))
            .bg(menu_fill(&palette))
            .border_1()
            .border_color(palette.border)
            .shadow(vec![rim(palette.specular), shade])
            .flex()
            .flex_col()
            .gap(px(spacing::M))
            .child(
                div()
                    .text_size(px(font_size::LABEL))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(palette.text)
                    .child(text(Key::StudioSettings, language)),
            )
            .child(self.scene_choices(&palette, window, cx))
            .child(controls)
            .children(lines)
            .children(self.pair_list(&palette, cx));
        if let Some((said, problem)) = self.said(language) {
            let (color, role) = if problem {
                (palette.error_text, Role::Alert)
            } else {
                (palette.text_muted, Role::Status)
            };
            root = root.child(
                div()
                    .id("studio-settings-said")
                    .text_size(px(font_size::CAPTION))
                    .text_color(color)
                    .role(role)
                    .child(said),
            );
        }
        root
    }
}

impl StudioBar {
    /// The button that says which transition is used, as `room` allows,
    /// and opens its settings; `boxed` among the commands.
    pub(in super::super) fn settings_button(
        &self,
        room: HeaderRoom,
        boxed: bool,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let language = locale::language(cx);
        let [pc, mobile] = StudioCanvas::ALL.map(|canvas| self.service.transition_for(canvas));
        let short = summary(pc, language);
        let name: SharedString = if pc == mobile {
            fill(Key::StudioSettingsOne, language, &[("transition", &short)]).into()
        } else {
            text(Key::StudioSettingsEach, language).into()
        };
        let label = match room {
            HeaderRoom::Short if pc == mobile => Some(short.into()),
            HeaderRoom::Full | HeaderRoom::Short => Some(name.clone()),
            HeaderRoom::Tight => None,
        };
        let panel = self.settings.read(cx);
        let open = panel.is_open();
        let focus = panel.focus.opener.clone();
        let id = "studio-settings-button";
        // Among the commands it looks like them.
        let (element, corner, color) = if boxed {
            let empty = SharedString::default();
            let element = button(id, empty, ButtonKind::Secondary, false, palette)
                .px(px(spacing::M))
                .gap(px(spacing::XS));
            (element, radius::MD, palette.text)
        } else {
            let color = if open {
                palette.accent_text
            } else {
                palette.text_muted
            };
            (ghost_button(id, open, false, palette), radius::SM, color)
        };
        let element = element
            .role(Role::Button)
            .aria_label(name.clone())
            .aria_expanded(open)
            .debug_selector(move || id.to_owned());
        let element = match label {
            Some(label) => element
                .child(div().whitespace_nowrap().child(label))
                .child(chevron(true, icon_size::SM, color)),
            None => element.child(icon(IconName::Settings, icon_size::SM, color)),
        };
        let element = reachable(element, &focus, corner, palette, window).on_click(cx.listener(
            |bar, event: &ClickEvent, _, cx| {
                bar.settings
                    .update(cx, |panel, cx| panel.press_opener(event, cx));
            },
        ));
        tooltip(
            element,
            "studio-settings-tip",
            name,
            &focus,
            palette,
            window,
            cx,
        )
    }

    /// What keeps the transitions from being drawn as their button says,
    /// while the settings are closed.
    pub(in super::super) fn settings_trouble(
        &self,
        palette: &Palette,
        cx: &App,
    ) -> Option<Stateful<Div>> {
        let said = self.settings.read(cx).trouble(locale::language(cx))?;
        Some(
            div()
                .id("studio-settings-trouble")
                .debug_selector(|| "studio-settings-trouble".to_owned())
                .w_full()
                .text_size(px(font_size::CAPTION))
                .text_color(palette.error_text)
                .role(Role::Alert)
                .child(said),
        )
    }

    /// The settings, while they are open.
    pub(in super::super) fn settings_shown(&self, cx: &App) -> Option<Entity<TransitionPanel>> {
        self.settings
            .read(cx)
            .is_open()
            .then(|| self.settings.clone())
    }
}

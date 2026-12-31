//! The controls of the page, each kept under a name between frames: the
//! place of the part it changes. Every one is a Tab stop, named for screen
//! readers and ringed when the keyboard moves to it.

use std::rc::Rc;

use gpui::{
    div, prelude::*, AnyElement, App, Context, Div, FocusHandle, Role, SharedString, Stateful,
    Toggled, Window,
};
use openrecord_domain::automation::Rule;

use super::{AutomationView, Field};
use crate::components::{
    button, focus_ring, ghost_button, icon_button, select, toggle, ButtonKind, FieldState,
    IconName, OnChange, TextInput, TextInputEvent, GHOST_HEIGHT, SWITCH_RADIUS,
};
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};

/// Room in a text field, in bytes: more than any text a rule keeps, so that
/// a long paste is told rather than cut.
const FIELD_BYTES: usize = 1024;

/// What a press does.
type Press = Rc<dyn Fn(&mut AutomationView, &mut Context<'_, AutomationView>)>;

/// Puts what is typed in the rule; returns whether it could be read.
pub(super) type Typed = Rc<dyn Fn(&mut Rule, &str) -> bool>;

impl AutomationView {
    /// The focus of the control `id`, made at its first use.
    pub(super) fn handle(&mut self, id: &str, cx: &mut Context<'_, Self>) -> FocusHandle {
        if let Some(focus) = self.focus.get(id) {
            return focus.clone();
        }
        let focus = cx.focus_handle().tab_stop(true);
        self.focus.insert(id.to_owned(), focus.clone());
        focus
    }

    /// `element` as the Tab stop `id`, doing `press`; dimmed ones do
    /// nothing.
    fn pressed(
        &mut self,
        element: Stateful<Div>,
        (id, corner): (&str, f32),
        name: String,
        press: Option<Press>,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let element = element.role(Role::Button).aria_label(name);
        let Some(press) = press else {
            return element;
        };
        let focus = self.handle(id, cx);
        let ringed = self.visible_focus.as_ref() == Some(&focus);
        element
            .track_focus(&focus)
            .on_click(cx.listener(move |view, _, _, cx| press(view, cx)))
            .when(ringed, |element| {
                element.relative().child(focus_ring(corner, 1.0, palette))
            })
    }

    /// A button that says `label` and is named `name`, waiting while a
    /// change is on its way.
    pub(super) fn button(
        &mut self,
        id: &str,
        (label, name): (&'static str, String),
        kind: ButtonKind,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
        press: impl Fn(&mut Self, &mut Context<'_, Self>) + 'static,
    ) -> AnyElement {
        let id = SharedString::from(id.to_owned());
        let press = (!self.busy).then(|| Rc::new(press) as Press);
        let element = button(id.clone(), label, kind, self.busy, palette);
        self.pressed(element, (&id, radius::MD), name, press, palette, cx)
            .into_any_element()
    }

    /// A small button with the icon `glyph` alone, named `name`.
    pub(super) fn icon_button(
        &mut self,
        id: &str,
        glyph: IconName,
        name: String,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
        press: impl Fn(&mut Self, &mut Context<'_, Self>) + 'static,
    ) -> AnyElement {
        let id = SharedString::from(id.to_owned());
        let element = icon_button(id.clone(), glyph, false, palette);
        let press: Press = Rc::new(press);
        self.pressed(element, (&id, radius::SM), name, Some(press), palette, cx)
            .into_any_element()
    }

    /// A small button that stays down while `on`, such as a day.
    pub(super) fn chip(
        &mut self,
        id: &str,
        (label, name): (&'static str, String),
        on: bool,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
        press: impl Fn(&mut Self, &mut Context<'_, Self>) + 'static,
    ) -> AnyElement {
        let id = SharedString::from(id.to_owned());
        let element = ghost_button(id.clone(), on, false, palette).child(label);
        let press: Press = Rc::new(press);
        self.pressed(element, (&id, radius::SM), name, Some(press), palette, cx)
            .aria_toggled(toggled(on))
            .into_any_element()
    }

    /// A switch named `name`.
    pub(super) fn switch(
        &mut self,
        id: &str,
        name: String,
        on: bool,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
        press: impl Fn(&mut Self, &mut Context<'_, Self>) + 'static,
    ) -> AnyElement {
        let id = SharedString::from(id.to_owned());
        let element = toggle(id.clone(), on, palette);
        let press: Press = Rc::new(press);
        self.pressed(
            element,
            (&id, SWITCH_RADIUS),
            name,
            Some(press),
            palette,
            cx,
        )
        .role(Role::Switch)
        .aria_toggled(toggled(on))
        .into_any_element()
    }

    /// A drop-down named `name` over `options`; choosing another calls
    /// `choose` with its place.
    #[allow(clippy::too_many_arguments)] // one control, each part named
    pub(super) fn select(
        &mut self,
        id: &str,
        name: String,
        options: &[SharedString],
        chosen: usize,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
        choose: impl Fn(&mut Self, usize, &mut Context<'_, Self>) + 'static,
    ) -> AnyElement {
        let focus = self.handle(id, cx);
        let ringed = self.visible_focus.as_ref() == Some(&focus);
        let view = cx.entity().downgrade();
        let on_select: OnChange<usize> = Rc::new(move |place, _: &mut Window, cx: &mut App| {
            // The view only goes away with its page.
            let _ = view.update(cx, |view, cx| choose(view, place, cx));
        });
        select(
            id.to_owned(),
            options,
            chosen,
            &focus,
            ringed,
            palette,
            &on_select,
        )
        .aria_label(name)
        .into_any_element()
    }

    /// A text field `width` wide, named by `name`, holding `text` when it is
    /// made. What is typed goes in the rule with `typed`; a text it cannot
    /// read marks the field and keeps the rule from being saved.
    pub(super) fn field(
        &mut self,
        id: &str,
        name: impl Fn() -> String + 'static,
        text: &str,
        width: f32,
        cx: &mut Context<'_, Self>,
        typed: Typed,
    ) -> Div {
        if !self.fields.contains_key(id) {
            let input = cx.new(|cx| {
                TextInput::following(
                    move || [SharedString::default(), name().into()],
                    FIELD_BYTES,
                    cx,
                )
                .with_text(text)
            });
            let field = id.to_owned();
            let event = cx.subscribe(&input, move |view, input, event: &TextInputEvent, cx| {
                match event {
                    TextInputEvent::Changed => {}
                    TextInputEvent::Submitted if view.editing.is_none() => {
                        return view.add_variable(cx);
                    }
                    _ => return,
                }
                let text = input.read(cx).text().to_owned();
                let read = view
                    .editing
                    .as_mut()
                    .is_none_or(|editing| typed(&mut editing.rule, &text));
                let state = if read {
                    view.wrong.remove(&field);
                    FieldState::Normal
                } else {
                    view.wrong.insert(field.clone());
                    FieldState::Invalid
                };
                input.update(cx, |input, cx| input.set_state(state, cx));
                view.edited(cx);
            });
            self.fields.insert(
                id.to_owned(),
                Field {
                    input,
                    _event: event,
                },
            );
        }
        let input = self.fields.get(id).map(|field| field.input.clone());
        div().w(px(width)).max_w_full().children(input)
    }
}

const fn toggled(on: bool) -> Toggled {
    if on {
        Toggled::True
    } else {
        Toggled::False
    }
}

/// A word between two controls.
pub(super) fn word(text: impl Into<SharedString>, palette: &Palette) -> Div {
    div()
        .flex_none()
        .text_size(px(font_size::BODY))
        .text_color(palette.text_muted)
        .child(text.into())
}

/// Controls one after another, on more lines where they do not fit.
pub(super) fn line() -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(px(spacing::S))
        .gap_y(px(spacing::XS))
        .min_h(px(GHOST_HEIGHT))
}

//! The Canvases section and the Video page as drawn: reading and saving
//! the canvases through the preferences port, the fields of each canvas,
//! and the controls, each reachable with Tab (`video.rs` holds the rules
//! and the section's state).

use std::sync::Arc;

use gpui::{
    div, prelude::*, AnyElement, App, Context, Div, Entity, Focusable, FontWeight, Role,
    SharedString, Stateful, Toggled,
};
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_domain::canvas::{
    AspectPreset, CanvasColor, CanvasError, CanvasSet, CanvasSettings, CanvasSetup,
    ConfiguredCanvas, FrameRate, Size, MAX_CANVASES,
};
use openrecord_domain::ids::CanvasId;

use super::super::page::{column, error_note, note, page_header};
use super::super::status_pages::setup_now;
use super::super::{program_facts, SettingsCategory, SettingsView};
use super::{
    canvas_summary, color_index, color_label, free_name, parse_canvas, rate_text, setup_label,
    shape_label, CanvasField, CanvasFields, CanvasNotice, CanvasProblem, ADD_FOCUS, APPLY_FOCUS,
    COLOR_FOCUS, CUSTOM_SHAPE, DEFAULTS_FOCUS, FIELD_BYTES, RATE_HELP, READING, REMOVE_FOCUS,
    SETUPS, SETUP_FOCUS, SHAPE_FOCUS, SIZE_HELP, SWITCH_FOCUS,
};
use crate::components::{
    button, choice, field, glass_panel, section_header, toggle, ButtonKind, FieldMessage,
    FieldState, OnChange, TextInput, TextInputEvent, SWITCH_RADIUS,
};
use crate::locale::{self, fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{font_size, line_height, px, radius, spacing};

/// Narrowest a canvas is drawn beside another.
const CANVAS_MIN: f32 = 380.0;

impl SettingsView {
    /// Read the saved canvases on the background executor. Canvases that
    /// cannot be read show the standard set.
    fn read_canvases(&mut self, cx: &mut Context<'_, Self>) {
        let Some(preferences) = preferences(cx) else {
            return;
        };
        self.canvases.reading = true;
        cx.spawn(async move |this, cx| {
            let set = cx
                .background_executor()
                .spawn(async move { preferences.canvas_set() })
                .await
                .ok()
                .flatten()
                .unwrap_or_default();
            this.update(cx, |view, cx| {
                view.canvases.finish_read(set);
                view.sync_canvas_fields(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Make `change` to the canvases and save them if it was kept.
    fn change_canvases(
        &mut self,
        change: impl FnOnce(&mut CanvasSet) -> Result<(), CanvasError>,
        cx: &mut Context<'_, Self>,
    ) {
        if self.canvases.edit(change) {
            self.sync_canvas_fields(cx);
            self.save_canvases(cx);
        }
        cx.notify();
    }

    /// Save the canvases shown, on the background executor.
    fn save_canvases(&mut self, cx: &mut Context<'_, Self>) {
        let Some(preferences) = preferences(cx) else {
            return;
        };
        let Some(set) = self.canvases.begin_save() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let stored = set.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    // The standard set is kept as no choice.
                    let kept = (stored != CanvasSet::standard()).then_some(stored);
                    preferences.save_canvas_set(kept.as_ref())
                })
                .await
                .map_err(|error| error.to_string());
            this.update(cx, |view, cx| {
                if view.canvases.finish_save(set, result) {
                    view.save_canvases(cx);
                }
                view.sync_canvas_fields(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Fields for every canvas of the set shown, filled again where the
    /// canvas changed other than by what is typed in them.
    fn sync_canvas_fields(&mut self, cx: &mut Context<'_, Self>) {
        let Some(set) = self.canvases.shown.clone() else {
            return;
        };
        self.canvases
            .fields
            .retain(|fields| set.get(fields.id).is_some());
        self.canvases
            .custom_shapes
            .retain(|id| set.get(*id).is_some());
        for canvas in set.canvases() {
            let settings = canvas.settings();
            let index = self
                .canvases
                .fields
                .iter()
                .position(|fields| fields.id == canvas.id());
            match index {
                Some(index) if self.canvases.fields[index].filled == settings => {}
                Some(index) => {
                    let typed = self.canvases.fields[index].typed(cx);
                    let parsed = parse_canvas(&typed[0], &typed[1], &typed[2], settings.mode);
                    if parsed == Ok((settings.size, settings.frame_rate)) {
                        // What is typed is what was applied: keep the
                        // fields, and the focus in them.
                        self.canvases.fields[index].filled = settings;
                    } else {
                        let fields = Self::make_canvas_fields(canvas, cx);
                        self.canvases.fields[index] = fields;
                    }
                }
                None => {
                    let fields = Self::make_canvas_fields(canvas, cx);
                    self.canvases.fields.push(fields);
                }
            }
        }
    }

    /// New fields holding the settings of `canvas`.
    fn make_canvas_fields(canvas: &ConfiguredCanvas, cx: &mut Context<'_, Self>) -> CanvasFields {
        let id = canvas.id();
        let settings = canvas.settings();
        let make = |value: String, label: String, cx: &mut Context<'_, Self>| {
            cx.new(|cx| TextInput::plain("", label, FIELD_BYTES, cx).with_text(&value))
        };
        let language = locale::language(cx);
        let [width_name, height_name, rate_name] = field_names(canvas.name(), language);
        let width = make(settings.size.width.to_string(), width_name, cx);
        let height = make(settings.size.height.to_string(), height_name, cx);
        let rate = make(rate_text(settings.frame_rate), rate_name, cx);
        let subscribe = |input: &Entity<TextInput>, cx: &mut Context<'_, Self>| {
            cx.subscribe(
                input,
                move |view, _, event: &TextInputEvent, cx| match event {
                    TextInputEvent::Submitted => view.apply_canvas(id, cx),
                    TextInputEvent::Changed => {
                        view.canvases.notice = None;
                        view.mark_canvas_fields(id, cx);
                        cx.notify();
                    }
                    TextInputEvent::Cancelled => {}
                },
            )
        };
        let events = [
            subscribe(&width, cx),
            subscribe(&height, cx),
            subscribe(&rate, cx),
        ];
        CanvasFields {
            id,
            filled: settings,
            width,
            height,
            rate,
            language,
            _events: events,
        }
    }

    /// What is typed for the canvas `id`, parsed for its mode.
    fn parsed_canvas(
        &self,
        id: CanvasId,
        cx: &App,
    ) -> Option<Result<(Size, FrameRate), CanvasProblem>> {
        let mode = self.canvases.shown.as_ref()?.get(id)?.settings().mode;
        let fields = self.canvases.fields.iter().find(|fields| fields.id == id)?;
        let [width, height, rate] = fields.typed(cx);
        Some(parse_canvas(&width, &height, &rate, mode))
    }

    /// Show which field of the canvas `id` holds a problem.
    fn mark_canvas_fields(&mut self, id: CanvasId, cx: &mut Context<'_, Self>) {
        let wrong = self
            .parsed_canvas(id, cx)
            .and_then(Result::err)
            .map(|problem| problem.field);
        let Some(fields) = self.canvases.fields.iter().find(|fields| fields.id == id) else {
            return;
        };
        let inputs = [
            (fields.width.clone(), CanvasField::Width),
            (fields.height.clone(), CanvasField::Height),
            (fields.rate.clone(), CanvasField::Rate),
        ];
        for (input, field) in inputs {
            let state = if wrong == Some(field) {
                FieldState::Invalid
            } else {
                FieldState::Normal
            };
            input.update(cx, |input, cx| input.set_state(state, cx));
        }
    }

    /// Apply what is typed for the canvas `id`, when it can be.
    fn apply_canvas(&mut self, id: CanvasId, cx: &mut Context<'_, Self>) {
        // The fields already show why values are refused.
        let Some(Ok((size, frame_rate))) = self.parsed_canvas(id, cx) else {
            return;
        };
        self.change_canvases(
            |set| {
                let settings = set.get(id).ok_or(CanvasError::NotFound(id))?.settings();
                set.set_settings(
                    id,
                    CanvasSettings {
                        size,
                        frame_rate,
                        ..settings
                    },
                )
            },
            cx,
        );
    }

    /// The Video page.
    pub(in crate::views::settings) fn render_video(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let category = SettingsCategory::Video;
        let language = locale::language(cx);
        let recorder = setup_now(cx, language);
        let facts = glass_panel(palette)
            .child(section_header(
                text(Key::PageInThisBuild, language),
                None,
                palette,
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(spacing::S))
                    .child(recorder)
                    .child(text(
                        program_facts::canvases_used(program_facts::current(cx)),
                        language,
                    ))
                    .child(text(Key::VideoColour, language)),
            );
        column()
            .child(page_header(
                category.label_in(language),
                category.summary_in(language),
                palette,
            ))
            // The canvases side by side take the page's width.
            .across(self.canvas_section(palette, cx))
            .across(facts)
            .into_any_element()
    }

    /// The canvases shown, side by side while they fit.
    fn canvas_cards(
        &mut self,
        set: &CanvasSet,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let mut cards = div().flex().flex_wrap().items_start().gap(px(spacing::L));
        for canvas in self.canvases.visible() {
            cards = cards.child(
                self.canvas_card(&canvas, set, palette, cx)
                    .flex_1()
                    .flex_basis(px(0.0))
                    .min_w(px(CANVAS_MIN)),
            );
        }
        cards
    }

    /// The Canvases section.
    fn canvas_section(&mut self, palette: &Palette, cx: &mut Context<'_, Self>) -> Div {
        if self.canvases.needs_read() {
            self.read_canvases(cx);
        }
        let language = locale::language(cx);
        let panel = glass_panel(palette).child(section_header(
            text(Key::VideoCanvases, language),
            None,
            palette,
        ));
        let Some(set) = self.canvases.shown.clone() else {
            return panel.child(note(text(READING, language), palette));
        };
        let panel = panel.child(self.setup_choice(palette, cx));
        let panel = panel.child(self.canvas_cards(&set, palette, cx));
        let mut buttons = div().flex().flex_wrap().justify_end().gap(px(spacing::S));
        if self.canvases.custom_open {
            let can_add = set.canvases().len() < MAX_CANVASES;
            let add = self.canvas_button(
                ADD_FOCUS,
                0,
                "add-canvas",
                text(Key::VideoAdd, language),
                can_add,
                palette,
                cx,
            );
            let add = if can_add {
                add.on_click(cx.listener(move |view, _, _, cx| {
                    view.change_canvases(
                        |set| {
                            let name = free_name(set, language);
                            set.add(&name, CanvasSettings::standard_pc(), true)
                                .map(|_| ())
                        },
                        cx,
                    );
                    let full = view
                        .canvases
                        .shown
                        .as_ref()
                        .is_some_and(|set| set.canvases().len() >= MAX_CANVASES);
                    if full {
                        // Add canvas goes: keep the focus on the page.
                        view.pending_focus = Some(view.focus.get(SETUP_FOCUS, 0, cx));
                    }
                }))
            } else {
                add
            };
            buttons = buttons.child(add);
        }
        let can_reset = set != CanvasSet::standard();
        let reset = self.canvas_button(
            DEFAULTS_FOCUS,
            0,
            "canvas-defaults",
            text(Key::VideoUseDefaults, language),
            can_reset,
            palette,
            cx,
        );
        let reset = if can_reset {
            reset.on_click(cx.listener(|view, _, _, cx| {
                view.canvases.custom_open = false;
                view.canvases.custom_shapes.clear();
                view.change_canvases(
                    |set| {
                        *set = CanvasSet::standard();
                        Ok(())
                    },
                    cx,
                );
                // Use defaults goes: keep the focus on the page.
                view.pending_focus = Some(view.focus.get(SETUP_FOCUS, 0, cx));
            }))
        } else {
            reset
        };
        let notice = self.canvases.notice.as_ref().map(|notice| match notice {
            CanvasNotice::Saved => note(notice.text(language), palette).into_any_element(),
            CanvasNotice::NotSaved(_) | CanvasNotice::Refused(_) => {
                error_note("video-canvas-problem", notice.text(language), palette)
                    .into_any_element()
            }
        });
        let memory = self.memory_warning(&set, language, cx).map(|said| {
            div()
                .id("video-memory")
                .debug_selector(|| "video-memory".to_owned())
                .role(Role::Status)
                .text_size(px(font_size::BODY))
                .text_color(palette.text)
                .child(said)
        });
        panel
            .children(memory)
            .child(buttons.child(reset))
            .children(notice)
    }

    /// The setup choice and its caption.
    fn setup_choice(&mut self, palette: &Palette, cx: &mut Context<'_, Self>) -> Div {
        let language = locale::language(cx);
        let labels: Vec<SharedString> = SETUPS
            .iter()
            .map(|setup| SharedString::new_static(setup_label(*setup, language)))
            .collect();
        let this = cx.entity().downgrade();
        let on_select: OnChange<usize> = std::rc::Rc::new(move |index: usize, _, cx| {
            // The view only goes away with its window; nothing to do then.
            let _ = this.update(cx, |view, cx| view.pick_setup(index, cx));
        });
        let focus = self.focus.get(SETUP_FOCUS, 0, cx);
        let ringed = self.visible_focus.as_ref() == Some(&focus);
        let choice = choice(
            "video-setup",
            &labels,
            self.canvases.setup_index(),
            &focus,
            ringed,
            palette,
            &on_select,
        )
        .aria_label(text(Key::VideoCanvases, language));
        let caption = text(
            if self.canvases.custom_open {
                Key::VideoCustomCaption
            } else {
                Key::VideoSetupCaption
            },
            language,
        );
        div()
            .flex()
            .flex_col()
            .gap(px(spacing::XS))
            .child(choice)
            .child(note(caption, palette))
    }

    /// Pick the setup at `index` of [`SETUPS`].
    fn pick_setup(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let Some(setup) = SETUPS.get(index).copied() else {
            return;
        };
        if setup == CanvasSetup::Custom {
            self.canvases.custom_open = true;
            cx.notify();
            return;
        }
        self.canvases.custom_open = false;
        self.change_canvases(|set| set.apply_setup(setup).map(|_| ()), cx);
    }

    /// One canvas: its name, switch and Remove with Custom picked, its
    /// shape, its fields and Apply, and its colour.
    fn canvas_card(
        &mut self,
        canvas: &ConfiguredCanvas,
        set: &CanvasSet,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let id = canvas.id();
        let number = id.get();
        let settings = canvas.settings();
        let language = locale::language(cx);
        let mut title = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(spacing::S))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(SharedString::from(canvas.name().to_owned())),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(font_size::CAPTION))
                    .text_color(palette.text_faint)
                    .child(canvas_summary(settings, language)),
            );
        if self.canvases.custom_open {
            title = title
                .child(self.canvas_switch(canvas, palette, cx))
                .child(self.remove_button(canvas, set, palette, cx));
        }
        let shapes: Vec<SharedString> = (0..=CUSTOM_SHAPE)
            .map(|index| shape_label(index, language))
            .collect();
        let this = cx.entity().downgrade();
        let on_shape: OnChange<usize> = std::rc::Rc::new(move |index: usize, _, cx| {
            let _ = this.update(cx, |view, cx| view.pick_shape(id, index, cx));
        });
        let focus = self.focus.get(SHAPE_FOCUS, number, cx);
        let ringed = self.visible_focus.as_ref() == Some(&focus);
        let shape = choice(
            SharedString::from(format!("video-shape-{number}")),
            &shapes,
            self.canvases.shape_of(canvas),
            &focus,
            ringed,
            palette,
            &on_shape,
        )
        // The shapes say what they are ("16:9"); the group is the canvas.
        .aria_label(SharedString::from(canvas.name().to_owned()));
        let mut card = div()
            .id((
                "video-canvas",
                usize::try_from(number).unwrap_or(usize::MAX),
            ))
            .flex()
            .flex_col()
            .gap(px(spacing::S))
            .pt(px(spacing::S))
            .border_t_1()
            .border_color(palette.control_border)
            .child(title)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_end()
                    .gap_x(px(spacing::L))
                    .gap_y(px(spacing::S))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(spacing::XS))
                            .child(note(text(Key::VideoShapeChoice, language), palette))
                            .child(shape),
                    )
                    .child(self.color_choice(canvas, palette, cx)),
            );
        if let Some(fields) = self.canvas_fields(canvas, palette, cx) {
            card = card.child(fields);
        }
        card
    }

    /// The colour `canvas` is recorded and streamed in.
    fn color_choice(
        &mut self,
        canvas: &ConfiguredCanvas,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let id = canvas.id();
        let language = locale::language(cx);
        let labels =
            CanvasColor::ALL.map(|color| SharedString::new_static(color_label(color, language)));
        let this = cx.entity().downgrade();
        let on_select: OnChange<usize> = std::rc::Rc::new(move |index: usize, _, cx| {
            let Some(color) = CanvasColor::ALL.get(index).copied() else {
                return;
            };
            let _ = this.update(cx, |view, cx| {
                view.change_canvases(|set| set.set_color(id, color.space()), cx);
            });
        });
        let focus = self.focus.get(COLOR_FOCUS, id.get(), cx);
        let ringed = self.visible_focus.as_ref() == Some(&focus);
        let choice = choice(
            SharedString::from(format!("video-colour-{}", id.get())),
            &labels,
            color_index(canvas.settings()),
            &focus,
            ringed,
            palette,
            &on_select,
        )
        .aria_label(fill(
            Key::VideoColourName,
            language,
            &[("name", canvas.name())],
        ));
        div()
            .flex()
            .flex_col()
            .gap(px(spacing::XS))
            .child(note(text(Key::VideoColourChoice, language), palette))
            .child(div().flex().flex_wrap().child(choice))
    }

    /// The width, height and rate fields of `canvas`, and Apply.
    fn canvas_fields(
        &mut self,
        canvas: &ConfiguredCanvas,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Option<Div> {
        let id = canvas.id();
        let language = locale::language(cx);
        let fields = self
            .canvases
            .fields
            .iter_mut()
            .find(|fields| fields.id == id)?;
        let inputs = fields.inputs().map(Entity::clone);
        if fields.language != language {
            // The language changed since the fields were made: rename them.
            fields.language = language;
            for (input, name) in inputs.iter().zip(field_names(canvas.name(), language)) {
                input.update(cx, |input, cx| input.set_labels("", name, cx));
            }
        }
        let parsed = self.parsed_canvas(id, cx)?;
        let message = |field: CanvasField, help: Key| match parsed {
            Err(problem) if problem.field == field => {
                FieldMessage::Error(text(problem.message, language).into())
            }
            _ => FieldMessage::Help(text(help, language).into()),
        };
        let settings = canvas.settings();
        let can_apply = parsed.is_ok_and(|typed| typed != (settings.size, settings.frame_rate));
        let apply = self.canvas_button(
            APPLY_FOCUS,
            id.get(),
            (
                "apply-canvas",
                usize::try_from(id.get()).unwrap_or(usize::MAX),
            ),
            text(Key::VideoApply, language),
            can_apply,
            palette,
            cx,
        );
        let apply = if can_apply {
            apply.on_click(cx.listener(move |view, _, _, cx| {
                view.apply_canvas(id, cx);
                // Apply goes once applied: back to the canvas's width.
                view.pending_focus = view
                    .canvases
                    .fields
                    .iter()
                    .find(|fields| fields.id == id)
                    .map(|fields| fields.width.read(cx).focus_handle(cx));
            }))
        } else {
            apply
        };
        let [width, height, rate] = inputs;
        let sized = |element: Div| element.flex_1().min_w(px(120.0));
        Some(
            div()
                .flex()
                .flex_wrap()
                .items_start()
                .gap(px(spacing::M))
                .child(sized(field(
                    text(Key::VideoWidth, language),
                    width,
                    message(CanvasField::Width, SIZE_HELP),
                    palette,
                )))
                .child(sized(field(
                    text(Key::VideoHeight, language),
                    height,
                    message(CanvasField::Height, SIZE_HELP),
                    palette,
                )))
                .child(sized(field(
                    text(Key::VideoRate, language),
                    rate,
                    message(CanvasField::Rate, RATE_HELP),
                    palette,
                )))
                .child(
                    // Level with the fields, under a label's height.
                    div()
                        .pt(px(line_height::CAPTION + spacing::XS))
                        .child(apply),
                ),
        )
    }

    /// Pick the shape at `index` for the canvas `id`: a preset gives it
    /// that shape at its standard size; the custom size keeps the size
    /// and leaves the fields to type one.
    fn pick_shape(&mut self, id: CanvasId, index: usize, cx: &mut Context<'_, Self>) {
        if let Some(preset) = AspectPreset::ALL.get(index).copied() {
            self.canvases.custom_shapes.remove(&id);
            self.change_canvases(|set| set.set_preset(id, preset), cx);
        } else {
            self.canvases.custom_shapes.insert(id);
            cx.notify();
        }
    }

    /// The switch that turns `canvas` on or off.
    fn canvas_switch(
        &mut self,
        canvas: &ConfiguredCanvas,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let id = canvas.id();
        let on = canvas.enabled();
        let focus = self.focus.get(SWITCH_FOCUS, id.get(), cx);
        self.focusable(
            toggle(
                (
                    "video-canvas-on",
                    usize::try_from(id.get()).unwrap_or(usize::MAX),
                ),
                on,
                palette,
            )
            .role(Role::Switch)
            .aria_label(fill(
                Key::VideoOnName,
                locale::language(cx),
                &[("name", canvas.name())],
            ))
            .aria_toggled(if on { Toggled::True } else { Toggled::False }),
            &focus,
            SWITCH_RADIUS,
            palette,
        )
        .on_click(cx.listener(move |view, _, _, cx| {
            view.change_canvases(|set| set.set_enabled(id, !on), cx);
        }))
    }

    /// Remove for `canvas`, offered while the set keeps another canvas
    /// that is on.
    fn remove_button(
        &mut self,
        canvas: &ConfiguredCanvas,
        set: &CanvasSet,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let id = canvas.id();
        let others_on = set.enabled().any(|other| other.id() != id);
        let can_remove = set.canvases().len() > 1 && others_on;
        let remove = self.canvas_button(
            REMOVE_FOCUS,
            id.get(),
            (
                "remove-canvas",
                usize::try_from(id.get()).unwrap_or(usize::MAX),
            ),
            text(Key::VideoRemove, locale::language(cx)),
            can_remove,
            palette,
            cx,
        );
        if can_remove {
            remove.on_click(cx.listener(move |view, _, _, cx| {
                view.change_canvases(|set| set.remove(id).map(|_| ()), cx);
                // The canvas goes: Add canvas, offered now, takes the focus.
                view.pending_focus = Some(view.focus.get(ADD_FOCUS, 0, cx));
            }))
        } else {
            remove
        }
    }

    /// A secondary button, reachable with Tab while it can be pressed.
    #[allow(clippy::too_many_arguments)]
    fn canvas_button(
        &mut self,
        kind: &'static str,
        index: u64,
        id: impl Into<gpui::ElementId>,
        label: &'static str,
        enabled: bool,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let element = button(id, label, ButtonKind::Secondary, !enabled, palette);
        if !enabled {
            return element;
        }
        let focus = self.focus.get(kind, index, cx);
        self.focusable(element, &focus, radius::MD, palette)
    }
}

/// The accessible names of the width, height and rate fields of the
/// canvas `name`, in `language`.
fn field_names(name: &str, language: Language) -> [String; 3] {
    [
        Key::VideoWidthName,
        Key::VideoHeightName,
        Key::VideoRateName,
    ]
    .map(|key| fill(key, language, &[("name", name)]))
}

/// The preferences port, if the services are wired.
fn preferences(cx: &App) -> Option<Arc<dyn PreferencesStore>> {
    cx.try_global::<UiServices>()
        .map(|services| Arc::clone(&services.preferences))
}

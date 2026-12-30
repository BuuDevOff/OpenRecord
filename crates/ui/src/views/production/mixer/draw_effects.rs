//! How the effects editor is drawn (TASK.md 6.7d, ADR-0071).
//!
//! The editor floats over what is above the mixer, opaque, as a menu
//! does, since the mixer dock is often too short for it: a heading
//! with the buttons that add an effect, show the effect presets and close
//! the editor; the effects to add or the presets when shown; then one
//! card per effect in processing order, with its bypass, the buttons that
//! move it and take it out, its choices as rows of buttons and a slider
//! per value. Every control is a Tab stop with the shared focus ring, and
//! drawing formats nothing: the texts come from the editor
//! ([`super::effects`]).

use gpui::{
    canvas, div, prelude::*, relative, BoxShadow, ClickEvent, Context, Div, DragMoveEvent,
    FontWeight, KeyDownEvent, KeyUpEvent, MouseButton, MouseDownEvent, MouseUpEvent, Role,
    SharedString, Stateful, Toggled, Window,
};

use super::draw::{keep_focus, pan_position, reachable, NoPreview, PAN_KNOB};
use super::effects::{
    kind_title, Control, EffectRow, EffectsEditor, FactoryRow, PresetRow, Stop, Track, KINDS,
    NO_PRESETS,
};
use super::panel::MixerPanel;
use super::plugin_effects;
use openrecord_domain::audio_routing::EffectKind;

use crate::components::{floating_room, ghost_button, menu_fill};
use crate::locale::{say, Key};
use crate::theme::Palette;
use crate::tokens::{font_size, line_height, px, radius, spacing};

/// Width of the editor: three sliders side by side.
const WIDTH: f32 = 760.0;
/// Height of the editor, floating over what is above the mixer.
const HEIGHT: f32 = 380.0;
/// Width of one slider with its label and readout.
const SLIDER_WIDTH: f32 = 236.0;
/// Width of a slider's or a choice's label.
const LABEL: f32 = 92.0;
/// Width of a slider's readout, enough for "-100.0 dB".
const READOUT: f32 = 60.0;
/// Height of a slider.
const SLIDER_HEIGHT: f32 = 14.0;
/// Width of the field a new preset is named in.
const NAME_FIELD: f32 = 260.0;
/// Thickness of a slider's slot.
const SLOT: f32 = 4.0;

/// What an effect slider drag carries: the control it started on.
#[derive(Debug, Clone, Copy)]
struct EffectDrag(Control);

/// `element` as the Tab stop `stop` of the editor, when it has one.
fn stop_of(
    element: Stateful<Div>,
    editor: &EffectsEditor,
    stop: Stop,
    keyboard: bool,
    palette: &Palette,
    window: &Window,
) -> Stateful<Div> {
    match editor.focus.get(&stop) {
        Some(focus) => reachable(element, focus, keyboard, palette, window),
        None => element,
    }
}

/// A text button of the editor.
fn text_button(
    id: impl Into<gpui::ElementId>,
    selected: bool,
    disabled: bool,
    palette: &Palette,
) -> Stateful<Div> {
    ghost_button(id, selected, disabled, palette)
        .flex_none()
        .text_size(px(font_size::CAPTION))
        .line_height(px(line_height::CAPTION))
}

const fn toggled(on: bool) -> Toggled {
    if on {
        Toggled::True
    } else {
        Toggled::False
    }
}

/// The slot, the filled part and the knob of a slider at `position`,
/// inside half a knob of each end.
fn slider_parts(position: f32, bypassed: bool, palette: &Palette) -> Div {
    let slot_top = (SLIDER_HEIGHT - SLOT) / 2.0;
    let fill = if bypassed {
        palette.text_faint
    } else {
        palette.shared.accent
    };
    div()
        .absolute()
        .top_0()
        .bottom_0()
        .left(px(PAN_KNOB / 2.0))
        .right(px(PAN_KNOB / 2.0))
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(px(slot_top))
                .h(px(SLOT))
                .rounded_full()
                .bg(palette.well)
                .border_1()
                .border_color(palette.control_border),
        )
        .child(
            div()
                .absolute()
                .left_0()
                .w(relative(position))
                .top(px(slot_top))
                .h(px(SLOT))
                .rounded_full()
                .bg(fill),
        )
        .child(
            div()
                .absolute()
                .left(relative(position))
                .ml(px(-PAN_KNOB / 2.0))
                .top(px((SLIDER_HEIGHT - PAN_KNOB) / 2.0))
                .size(px(PAN_KNOB))
                .rounded_full()
                .bg(palette.raised_hover)
                .border_1()
                .border_color(palette.shared.accent_edge),
        )
}

/// What a slider shows, from the editor's texts.
struct SliderTexts {
    name: gpui::SharedString,
    readout: gpui::SharedString,
    spoken: gpui::SharedString,
    /// Where the value sits on the slider, `0..=1`.
    position: f32,
}

/// The pointer and keys of the slider of `control`: a press sets it and
/// takes the focus, a drag moves it, a release sends a value held back,
/// a double click resets it. `pressed` is where it was laid out.
fn slider_events(
    element: Stateful<Div>,
    control: Control,
    pressed: Option<Track>,
    cx: &mut Context<'_, MixerPanel>,
) -> Stateful<Div> {
    element
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |panel, event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                if let Some(bounds) = pressed.as_ref().and_then(|track| track.get()) {
                    let at = pan_position(
                        f32::from(event.position.x),
                        f32::from(bounds.origin.x),
                        f32::from(bounds.size.width),
                    );
                    panel.drag_effect(control, at, true, cx);
                }
                panel.focus_effect_later(Stop::Control(control), window, cx);
            }),
        )
        .on_drag(EffectDrag(control), |_, _, _, cx| cx.new(|_| NoPreview))
        .on_drag_move(
            cx.listener(move |panel, event: &DragMoveEvent<EffectDrag>, _, cx| {
                if event.drag(cx).0 != control {
                    return;
                }
                let at = pan_position(
                    f32::from(event.event.position.x),
                    f32::from(event.bounds.origin.x),
                    f32::from(event.bounds.size.width),
                );
                panel.drag_effect(control, at, false, cx);
            }),
        )
        // A value held back for the release is sent wherever the button
        // comes up; sending twice is harmless, the first takes it.
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|panel, _: &MouseUpEvent, _, cx| panel.release_effect(cx)),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(|panel, _: &MouseUpEvent, _, cx| panel.release_effect(cx)),
        )
        .on_click(cx.listener(move |panel, event: &ClickEvent, _, cx| {
            if event.click_count() >= 2 {
                panel.reset_effect(control, cx);
            }
        }))
        .on_key_down(cx.listener(move |panel, event: &KeyDownEvent, _, cx| {
            let modifiers = event.keystroke.modifiers;
            if modifiers.control || modifiers.alt || modifiers.platform {
                return;
            }
            if panel.effect_key(control, &event.keystroke.key, event.is_held, cx) {
                cx.stop_propagation();
            }
        }))
        .on_key_up(cx.listener(|panel, _: &KeyUpEvent, _, cx| panel.release_effect(cx)))
}

/// One slider of the editor: `control`, numbered `number` among the
/// controls for its element id, with its label and readout.
#[allow(clippy::too_many_arguments)]
fn slider(
    editor: &EffectsEditor,
    control: Control,
    number: usize,
    texts: SliderTexts,
    bypassed: bool,
    keyboard: bool,
    palette: &Palette,
    window: &Window,
    cx: &mut Context<'_, MixerPanel>,
) -> Div {
    let Some(parameter) = editor.parameter(control) else {
        return div();
    };
    let position = texts.position;
    let track = editor.tracks.get(&control).cloned();
    let pressed = track.clone();
    let mut element = div()
        .id(("effect-control", number))
        .debug_selector(move || format!("effect-control-{number}"))
        .relative()
        .flex_1()
        .min_w(px(0.0))
        .h(px(SLIDER_HEIGHT))
        .rounded(px(radius::SM))
        .cursor_pointer()
        .role(Role::Slider)
        .aria_label(texts.spoken)
        .aria_value(texts.readout.clone())
        .aria_numeric_value(f64::from(parameter.value))
        .aria_min_numeric_value(f64::from(*parameter.range.start()))
        .aria_max_numeric_value(f64::from(*parameter.range.end()));
    if let Some(track) = track {
        element = element.child(
            canvas(
                move |laid_out, _, _| track.set(Some(laid_out)),
                |_, (), _, _| {},
            )
            .absolute()
            .size_full(),
        );
    }
    let element = slider_events(
        element.child(slider_parts(position, bypassed, palette)),
        control,
        pressed,
        cx,
    );
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(spacing::XS))
        .w(px(SLIDER_WIDTH))
        .child(
            div()
                .flex_none()
                .w(px(LABEL))
                .truncate()
                .text_size(px(font_size::CAPTION))
                .line_height(px(line_height::CAPTION))
                .text_color(palette.text_muted)
                .child(texts.name),
        )
        .child(stop_of(
            element,
            editor,
            Stop::Control(control),
            keyboard,
            palette,
            window,
        ))
        .child(
            div()
                .flex_none()
                .w(px(READOUT))
                .text_right()
                .text_size(px(font_size::CAPTION))
                .line_height(px(line_height::CAPTION))
                .text_color(palette.text)
                .child(texts.readout),
        )
}

/// The title line of slot `slot`: its title, bypass, and the buttons that
/// move it and take it out.
fn slot_header(
    editor: &EffectsEditor,
    slot: usize,
    row: &EffectRow,
    keyboard: bool,
    palette: &Palette,
    window: &Window,
    cx: &mut Context<'_, MixerPanel>,
) -> Div {
    let last = editor.rows.len().saturating_sub(1);
    let bypass = text_button(("effect-bypass", slot), row.bypass, false, palette)
        .debug_selector(move || format!("effect-bypass-{slot}"))
        .role(Role::Button)
        .aria_label(row.bypass_spoken.clone())
        .aria_toggled(toggled(row.bypass))
        .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
            panel.toggle_bypass(slot, cx);
        }))
        .child(say(Key::FxBypass));
    let earlier = text_button(("effect-earlier", slot), false, slot == 0, palette)
        .role(Role::Button)
        .aria_label(row.earlier_spoken.clone())
        .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
            panel.move_slot(slot, false, cx);
        }))
        .child(say(Key::FxUp));
    let later = text_button(("effect-later", slot), false, slot == last, palette)
        .role(Role::Button)
        .aria_label(row.later_spoken.clone())
        .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
            panel.move_slot(slot, true, cx);
        }))
        .child(say(Key::FxDown));
    let remove = text_button(("effect-remove", slot), false, false, palette)
        .debug_selector(move || format!("effect-remove-{slot}"))
        .role(Role::Button)
        .aria_label(row.remove_spoken.clone())
        .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
            panel.remove_slot(slot, cx);
        }))
        .child(say(Key::FxRemove));
    let button = |element: Stateful<Div>, stop: Stop| {
        stop_of(keep_focus(element), editor, stop, keyboard, palette, window)
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(spacing::XS))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .truncate()
                .text_size(px(font_size::CAPTION))
                .line_height(px(line_height::CAPTION))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if row.bypass {
                    palette.text_muted
                } else {
                    palette.text
                })
                .child(row.title.clone()),
        )
        .child(button(bypass, Stop::Bypass(slot)))
        .child(button(earlier, Stop::Earlier(slot)))
        .child(button(later, Stop::Later(slot)))
        .child(button(remove, Stop::Remove(slot)))
}

/// The choices of slot `slot`, one line each: a label and its options.
fn slot_choices(
    editor: &EffectsEditor,
    slot: usize,
    keyboard: bool,
    palette: &Palette,
    window: &Window,
    cx: &mut Context<'_, MixerPanel>,
) -> Vec<Stateful<Div>> {
    let Some(choices) = editor.choices.get(slot) else {
        return Vec::new();
    };
    choices
        .iter()
        .enumerate()
        .map(|(choice, row)| {
            let options = row.options.iter().enumerate().map(|(option, item)| {
                let number = (slot * 16 + choice) * 8 + option;
                let element = text_button(("effect-choice", number), item.selected, false, palette)
                    .debug_selector(move || format!("effect-choice-{slot}-{choice}-{option}"))
                    .role(Role::Button)
                    .aria_label(item.spoken.clone())
                    .aria_toggled(toggled(item.selected))
                    .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
                        panel.choose_effect(slot, choice, option, cx);
                    }))
                    .child(item.label);
                stop_of(
                    keep_focus(element),
                    editor,
                    Stop::Choice(slot, choice, option),
                    keyboard,
                    palette,
                    window,
                )
            });
            div()
                .id(("effect-choices", slot * 16 + choice))
                .role(Role::Group)
                .aria_label(row.spoken.clone())
                .flex()
                .flex_none()
                .flex_wrap()
                .items_center()
                .gap(px(2.0))
                .child(
                    div()
                        .flex_none()
                        .w(px(LABEL))
                        .truncate()
                        .text_size(px(font_size::CAPTION))
                        .line_height(px(line_height::CAPTION))
                        .text_color(palette.text_muted)
                        .child(row.name.clone()),
                )
                .children(options.collect::<Vec<_>>())
        })
        .collect()
}

/// The card of slot `slot`.
fn slot_card(
    editor: &EffectsEditor,
    slot: usize,
    row: &EffectRow,
    keyboard: bool,
    palette: &Palette,
    window: &Window,
    cx: &mut Context<'_, MixerPanel>,
) -> Div {
    // Mix first, then the parameters; numbered for their element ids.
    let base = slot * 64;
    let mut sliders = vec![slider(
        editor,
        Control::Mix(slot),
        base,
        SliderTexts {
            name: say(Key::FxWetDry).into(),
            readout: row.mix_readout.clone(),
            spoken: row.mix_spoken.clone(),
            position: row.mix,
        },
        row.bypass,
        keyboard,
        palette,
        window,
        cx,
    )];
    for (index, control) in row.parameters.iter().enumerate() {
        sliders.push(slider(
            editor,
            Control::Parameter(slot, control.parameter.id),
            base + index + 1,
            SliderTexts {
                name: control.name.clone(),
                readout: control.readout.clone(),
                spoken: control.spoken.clone(),
                position: control.position,
            },
            row.bypass,
            keyboard,
            palette,
            window,
            cx,
        ));
    }
    div()
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(spacing::XS))
        .p(px(spacing::XS))
        .rounded(px(radius::SM))
        .bg(palette.well)
        .border_1()
        .border_color(palette.border)
        .child(slot_header(
            editor, slot, row, keyboard, palette, window, cx,
        ))
        .children(row.note.clone().map(|note| {
            div()
                .id(("effect-note", slot))
                .debug_selector(move || format!("effect-note-{slot}"))
                .role(Role::Label)
                .aria_label(note.clone())
                .flex_none()
                .text_size(px(font_size::CAPTION))
                .line_height(px(line_height::CAPTION))
                .text_color(palette.text_muted)
                .child(note)
        }))
        .children(slot_choices(editor, slot, keyboard, palette, window, cx))
        .child(
            div()
                .flex()
                .flex_none()
                .flex_wrap()
                .gap_x(px(spacing::S))
                .gap_y(px(2.0))
                .children(sliders),
        )
}

/// The heading of the editor, with the buttons that add an effect and
/// close the editor.
fn editor_header(
    editor: &EffectsEditor,
    keyboard: bool,
    palette: &Palette,
    window: &Window,
    cx: &mut Context<'_, MixerPanel>,
) -> Div {
    let full = editor.full();
    let add = text_button("effect-add", editor.adding, full, palette)
        .debug_selector(|| "effect-add".to_owned())
        .role(Role::Button)
        .aria_label(if full {
            say(Key::FxAddFull)
        } else {
            say(Key::FxAddName)
        })
        .aria_expanded(editor.adding)
        .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
            if !full {
                panel.toggle_adding(cx);
            }
        }))
        .child(say(Key::FxAdd));
    let presets = text_button("effect-presets", editor.presets_open, false, palette)
        .debug_selector(|| "effect-presets".to_owned())
        .role(Role::Button)
        .aria_label(say(Key::FxPresetsName))
        .aria_expanded(editor.presets_open)
        .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| panel.toggle_presets(cx)))
        .child(say(Key::FxPresets));
    let close = text_button("effect-close", false, false, palette)
        .debug_selector(|| "effect-close".to_owned())
        .role(Role::Button)
        .aria_label(say(Key::FxCloseName))
        .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| panel.close_effects(cx)))
        .child(say(Key::FxClose));
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(spacing::XS))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .truncate()
                .text_size(px(font_size::CAPTION))
                .line_height(px(line_height::CAPTION))
                .font_weight(FontWeight::MEDIUM)
                .text_color(palette.text)
                .child(editor.heading.clone()),
        )
        .child(stop_of(
            keep_focus(add),
            editor,
            Stop::Add,
            keyboard,
            palette,
            window,
        ))
        .child(stop_of(
            keep_focus(presets),
            editor,
            Stop::Presets,
            keyboard,
            palette,
            window,
        ))
        .child(stop_of(
            keep_focus(close),
            editor,
            Stop::Close,
            keyboard,
            palette,
            window,
        ))
}

/// A caption line of the presets.
fn caption(text: gpui::SharedString, color: gpui::Hsla) -> Div {
    div()
        .flex_none()
        .text_size(px(font_size::CAPTION))
        .line_height(px(line_height::CAPTION))
        .text_color(color)
        .child(text)
}

/// The row that saves the chain as a preset: its button, or the name
/// field with Save and Cancel while a name is typed.
fn save_row(
    editor: &EffectsEditor,
    keyboard: bool,
    palette: &Palette,
    window: &Window,
    cx: &mut Context<'_, MixerPanel>,
) -> Div {
    let row = div().flex().flex_none().items_center().gap(px(spacing::XS));
    let Some(field) = editor.naming.as_ref() else {
        let empty = editor.chain.is_empty();
        let start = text_button("effect-preset-save-start", false, empty, palette)
            .debug_selector(|| "effect-preset-save-start".to_owned())
            .role(Role::Button)
            .aria_label(if empty {
                say(Key::FxSaveFirst)
            } else {
                say(Key::FxSaveName)
            })
            .on_click(cx.listener(move |panel, _: &ClickEvent, window, cx| {
                if !empty {
                    panel.start_naming(window, cx);
                }
            }))
            .child(say(Key::FxSaveAs));
        let import = text_button("effect-preset-import", false, false, palette)
            .debug_selector(|| "effect-preset-import".to_owned())
            .role(Role::Button)
            .aria_label(say(Key::FxImportName))
            .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| panel.import_preset(cx)))
            .child(say(Key::FxImport));
        return row
            .child(stop_of(
                keep_focus(start),
                editor,
                Stop::SaveStart,
                keyboard,
                palette,
                window,
            ))
            .child(stop_of(
                keep_focus(import),
                editor,
                Stop::Import,
                keyboard,
                palette,
                window,
            ));
    };
    let renaming = field.renaming.is_some();
    let save = text_button("effect-preset-save", false, false, palette)
        .debug_selector(|| "effect-preset-save".to_owned())
        .role(Role::Button)
        .aria_label(if renaming {
            say(Key::FxRenameField)
        } else {
            say(Key::FxSaveField)
        })
        .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| panel.save_preset(cx)))
        .child(if renaming {
            say(Key::FxRename)
        } else {
            say(Key::FxSave)
        });
    let cancel = text_button("effect-preset-cancel", false, false, palette)
        .debug_selector(|| "effect-preset-cancel".to_owned())
        .role(Role::Button)
        .aria_label(if renaming {
            say(Key::FxKeepName)
        } else {
            say(Key::FxCancelNew)
        })
        .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| panel.stop_naming(cx)))
        .child(say(Key::FxCancel));
    row.child(
        div()
            .id("effect-preset-name")
            .debug_selector(|| "effect-preset-name".to_owned())
            .flex_none()
            .w(px(NAME_FIELD))
            .child(field.input.clone()),
    )
    // A press keeps the focus in the field: a refused name stays there
    // to be corrected.
    .child(stop_of(
        keep_focus(save),
        editor,
        Stop::Save,
        keyboard,
        palette,
        window,
    ))
    .child(stop_of(
        keep_focus(cancel),
        editor,
        Stop::SaveCancel,
        keyboard,
        palette,
        window,
    ))
    .children(
        field
            .error
            .map(|error| caption(say(error).into(), palette.error_text)),
    )
}

/// The row of preset `index`: its name, Apply and Delete.
#[allow(clippy::too_many_arguments)]
fn preset_row(
    editor: &EffectsEditor,
    index: usize,
    row: &PresetRow,
    keyboard: bool,
    palette: &Palette,
    window: &Window,
    cx: &mut Context<'_, MixerPanel>,
) -> Div {
    let asking = editor.deleting == Some(row.id);
    let apply = text_button(("effect-preset-apply", index), false, false, palette)
        .debug_selector(move || format!("effect-preset-apply-{index}"))
        .role(Role::Button)
        .aria_label(row.apply_spoken.clone())
        .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| panel.apply_preset(index, cx)))
        .child(say(Key::FxApply));
    let rename = text_button(("effect-preset-rename", index), false, false, palette)
        .debug_selector(move || format!("effect-preset-rename-{index}"))
        .role(Role::Button)
        .aria_label(row.rename_spoken.clone())
        .on_click(cx.listener(move |panel, _: &ClickEvent, window, cx| {
            panel.start_renaming(index, window, cx);
        }))
        .child(say(Key::FxRename));
    let export = text_button(("effect-preset-export", index), false, false, palette)
        .debug_selector(move || format!("effect-preset-export-{index}"))
        .role(Role::Button)
        .aria_label(row.export_spoken.clone())
        .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
            panel.export_preset(index, cx);
        }))
        .child(say(Key::FxExport));
    let delete = text_button(("effect-preset-delete", index), asking, false, palette)
        .debug_selector(move || format!("effect-preset-delete-{index}"))
        .role(Role::Button)
        .aria_label(if asking {
            row.confirm_spoken.clone()
        } else {
            row.delete_spoken.clone()
        })
        .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
            panel.delete_preset(index, cx);
        }))
        .child(if asking {
            say(Key::FxConfirmDelete)
        } else {
            say(Key::FxDelete)
        });
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(spacing::XS))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .truncate()
                .text_size(px(font_size::CAPTION))
                .line_height(px(line_height::CAPTION))
                .text_color(palette.text)
                .child(row.name.clone()),
        )
        .child(stop_of(
            keep_focus(apply),
            editor,
            Stop::Apply(index),
            keyboard,
            palette,
            window,
        ))
        .child(stop_of(
            keep_focus(rename),
            editor,
            Stop::Rename(index),
            keyboard,
            palette,
            window,
        ))
        .child(stop_of(
            keep_focus(export),
            editor,
            Stop::Export(index),
            keyboard,
            palette,
            window,
        ))
        .child(stop_of(
            keep_focus(delete),
            editor,
            Stop::Delete(index),
            keyboard,
            palette,
            window,
        ))
}

/// The effect presets: the row that saves one, then the saved ones.
fn presets_section(
    editor: &EffectsEditor,
    keyboard: bool,
    palette: &Palette,
    window: &Window,
    cx: &mut Context<'_, MixerPanel>,
) -> Stateful<Div> {
    let save = save_row(editor, keyboard, palette, window, cx);
    let list: Vec<Div> = match editor.presets.as_ref() {
        None => vec![caption(say(Key::FxReading).into(), palette.text_muted)],
        Some(rows) if rows.is_empty() => vec![caption(say(NO_PRESETS).into(), palette.text_muted)],
        Some(rows) => rows
            .iter()
            .enumerate()
            .map(|(index, row)| preset_row(editor, index, row, keyboard, palette, window, cx))
            .collect(),
    };
    div()
        .id("effect-preset-list")
        .debug_selector(|| "effect-preset-list".to_owned())
        .role(Role::Group)
        .aria_label(say(Key::FxPresetsName))
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(spacing::XS))
        .p(px(spacing::XS))
        .rounded(px(radius::SM))
        .bg(palette.well)
        .border_1()
        .border_color(palette.border)
        .child(save)
        .children(list)
        .child(caption(say(Key::FxBuiltIn).into(), palette.text_muted))
        .children(
            editor
                .factory
                .iter()
                .enumerate()
                .map(|(index, row)| factory_row(editor, index, row, keyboard, palette, window, cx)),
        )
}

/// The row of factory preset `index`: its name and Apply.
#[allow(clippy::too_many_arguments)]
fn factory_row(
    editor: &EffectsEditor,
    index: usize,
    row: &FactoryRow,
    keyboard: bool,
    palette: &Palette,
    window: &Window,
    cx: &mut Context<'_, MixerPanel>,
) -> Div {
    let apply = text_button(("effect-factory-apply", index), false, false, palette)
        .debug_selector(move || format!("effect-factory-apply-{index}"))
        .role(Role::Button)
        .aria_label(row.apply_spoken.clone())
        .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
            panel.apply_factory_preset(index, cx);
        }))
        .child(say(Key::FxApply));
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(spacing::XS))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .truncate()
                .text_size(px(font_size::CAPTION))
                .line_height(px(line_height::CAPTION))
                .text_color(palette.text)
                .child(row.name.clone()),
        )
        .child(stop_of(
            keep_focus(apply),
            editor,
            Stop::ApplyFactory(index),
            keyboard,
            palette,
            window,
        ))
}

/// The effects editor of `editor`'s node.
pub(super) fn editor(
    editor: &EffectsEditor,
    keyboard: bool,
    palette: &Palette,
    window: &Window,
    cx: &mut Context<'_, MixerPanel>,
) -> Stateful<Div> {
    let header = editor_header(editor, keyboard, palette, window, cx);
    let kinds =
        editor.adding.then(|| {
            let own = KINDS
                .iter()
                .map(|&kind| (kind, SharedString::new_static(kind_title(kind))));
            let made = plugin_effects::offered(editor.plugins.as_deref()).into_iter();
            let made = made.map(|(plugin, name)| (EffectKind::Plugin(plugin), name));
            div().flex().flex_none().flex_wrap().gap(px(2.0)).children(
                own.chain(made).enumerate().map(|(number, (kind, name))| {
                    let element = text_button(("effect-kind", number), false, false, palette)
                        .debug_selector(move || format!("effect-kind-{number}"))
                        .role(Role::Button)
                        .aria_label(name.clone())
                        .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
                            panel.add_effect(kind, cx);
                        }))
                        .child(name);
                    stop_of(
                        keep_focus(element),
                        editor,
                        Stop::Kind(kind),
                        keyboard,
                        palette,
                        window,
                    )
                }),
            )
        });
    let presets = editor
        .presets_open
        .then(|| presets_section(editor, keyboard, palette, window, cx));
    let empty = editor.rows.is_empty().then(|| {
        div()
            .flex_none()
            .text_size(px(font_size::CAPTION))
            .line_height(px(line_height::CAPTION))
            .text_color(palette.text_muted)
            .child(editor.empty.clone())
    });
    let cards: Vec<Div> = editor
        .rows
        .iter()
        .enumerate()
        .map(|(slot, row)| slot_card(editor, slot, row, keyboard, palette, window, cx))
        .collect();
    // The mixer's own window can be smaller than the editor (ADR-0315).
    let room = floating_room(window, super::draw::EDITOR_MARGIN);
    div()
        .id("effect-editor")
        .debug_selector(|| "effect-editor".to_owned())
        .role(Role::Group)
        .aria_label(editor.heading.clone())
        .occlude()
        .flex()
        .flex_col()
        .w(px(WIDTH).min(room.width))
        .h(px(HEIGHT).min(room.height))
        .gap(px(spacing::XS))
        .p(px(spacing::XS))
        .rounded(px(radius::MD))
        .bg(menu_fill(palette))
        .border_1()
        .border_color(palette.border)
        .shadow(vec![
            BoxShadow::new(px(0.0), px(8.0), palette.shared.drop).blur_radius(px(24.0))
        ])
        .overflow_y_scroll()
        .child(header)
        .children(kinds)
        .children(presets)
        .children(empty)
        .children(cards)
}

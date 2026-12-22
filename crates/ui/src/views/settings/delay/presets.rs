//! The user's presets on the Instant Delay page (`TASK.md` 17.10c): each
//! row names a preset and its delay, with Use, its shortcut
//! ([`super::preset_keys`]), Rename and Delete; under
//! them, a name field and Add preset keep the delay being edited under
//! that name. A change is saved at once; a name that cannot be kept says
//! why under its field and changes nothing.

use gpui::{div, prelude::*, Context, Div, Entity, Focusable, FontWeight};
use openrecord_application::ports::preferences::{
    PresetError, UserDelayPreset, MAX_PRESET_NAME_CHARS,
};
use openrecord_domain::stream::delay::DelayUnit;

use super::draft::{preset_error_key, shown};
use super::{Change, Rename, Unmade};
use crate::components::{
    button, field, glass_panel, section_header, ButtonKind, FieldMessage, TextInput, TextInputEvent,
};
use crate::locale::{self, fill, text, Key, Language};
use crate::theme::Palette;
use crate::tokens::{px, radius, spacing};

use super::super::page::note;
use super::super::SettingsView;

/// Room in a name field: more than the longest name in the widest
/// characters, so that a long paste is reported rather than cut to a
/// name that passes.
pub(super) const NAME_BYTES: usize = 4 * MAX_PRESET_NAME_CHARS + 16;

/// The focus handle of a preset's Use button.
pub(super) const USE: &str = "delay-preset-use";
/// A preset's Rename button.
pub(super) const RENAME: &str = "delay-preset-rename";
/// A preset's Delete button.
pub(super) const DELETE: &str = "delay-preset-delete";
/// Add preset.
pub(super) const ADD: &str = "delay-preset-add";
/// Save, in a rename.
pub(super) const RENAME_SAVE: &str = "delay-rename-save";
/// Cancel, in a rename.
pub(super) const RENAME_CANCEL: &str = "delay-rename-cancel";

/// `index` as the number of a focus handle.
pub(super) fn number(index: usize) -> u64 {
    u64::try_from(index).unwrap_or(u64::MAX)
}

impl SettingsView {
    /// What follows a save that changed `change`.
    pub(super) fn after_delay_save(&mut self, change: Change, cx: &mut Context<'_, Self>) {
        match change {
            Change::Setting => {}
            Change::PresetAdded => {
                if let Some(fields) = self.delay.fields.as_ref() {
                    fields.name.update(cx, |name, cx| name.set_text("", cx));
                }
            }
            Change::PresetRenamed => {
                if let Some(index) = self.delay.renaming.take().map(|rename| rename.index) {
                    self.pending_focus = Some(self.focus.get(RENAME, number(index), cx));
                }
            }
            Change::PresetDeleted => self.focus_preset_name(cx),
            Change::PresetKeys(index) => self.after_preset_keys(index, cx),
        }
    }

    /// Move the keyboard to the new preset's name once the frame is
    /// drawn.
    fn focus_preset_name(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(fields) = self.delay.fields.as_ref() {
            self.pending_focus = Some(fields.name.read(cx).focus_handle(cx));
        }
    }

    /// Keep the delay being edited as a preset under the typed name.
    pub(super) fn add_delay_preset(&mut self, cx: &mut Context<'_, Self>) {
        let (Some(saved), Some(fields)) = (self.delay.saved.clone(), self.delay.fields.as_ref())
        else {
            return;
        };
        if self.delay.saving || !self.delay.draft.is_valid() {
            return;
        }
        let name = fields.name.read(cx).text().to_owned();
        let delay = self.delay.draft.value();
        let mut next = saved;
        match next.add_preset(&name, delay) {
            Ok(()) => self.persist_delay(
                move |saved| saved.add_preset(&name, delay).map_err(Unmade::Preset),
                Change::PresetAdded,
                cx,
            ),
            Err(problem) => {
                self.delay.add_problem = Some(problem);
                cx.notify();
            }
        }
    }

    /// Put the delay of the preset at `index` in the fields.
    fn use_delay_preset(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let delay = self
            .delay
            .saved
            .as_ref()
            .and_then(|saved| saved.presets.get(index))
            .map(|preset| preset.delay);
        if let Some(delay) = delay {
            self.set_delay_draft(delay, cx);
        }
    }

    /// Open a field to rename the preset at `index`, its name selected.
    fn start_rename(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let Some(preset) = self
            .delay
            .saved
            .as_ref()
            .and_then(|saved| saved.presets.get(index))
            .cloned()
        else {
            return;
        };
        let language = locale::language(cx);
        let input = cx.new(|cx| {
            TextInput::plain(
                "",
                text(Key::DelayPresetRenameLabel, language),
                NAME_BYTES,
                cx,
            )
            .with_text(&preset.name)
            .with_all_selected()
        });
        let event = cx.subscribe(&input, |view, _, event: &TextInputEvent, cx| match event {
            TextInputEvent::Changed => {
                if let Some(rename) = view.delay.renaming.as_mut() {
                    rename.problem = None;
                }
                cx.notify();
            }
            TextInputEvent::Submitted => view.finish_rename(cx),
            TextInputEvent::Cancelled => view.cancel_rename(cx),
        });
        self.pending_focus = Some(input.read(cx).focus_handle(cx));
        self.delay.renaming = Some(Rename {
            index,
            input,
            problem: None,
            _event: event,
        });
        cx.notify();
    }

    /// Save the name typed in the rename field.
    fn finish_rename(&mut self, cx: &mut Context<'_, Self>) {
        let (Some(saved), Some(rename)) = (self.delay.saved.clone(), self.delay.renaming.as_ref())
        else {
            return;
        };
        if self.delay.saving {
            return;
        }
        let name = rename.input.read(cx).text().to_owned();
        let mut next = saved;
        let index = rename.index;
        match next.rename_preset(index, &name) {
            Ok(()) => self.persist_delay(
                move |saved| saved.rename_preset(index, &name).map_err(Unmade::Preset),
                Change::PresetRenamed,
                cx,
            ),
            Err(problem) => {
                if let Some(rename) = self.delay.renaming.as_mut() {
                    rename.problem = Some(problem);
                }
                cx.notify();
            }
        }
    }

    /// Close the rename field without saving; the keyboard goes back to
    /// the preset's Rename.
    fn cancel_rename(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(rename) = self.delay.renaming.take() {
            self.pending_focus = Some(self.focus.get(RENAME, number(rename.index), cx));
        }
        cx.notify();
    }

    /// Delete the preset at `index`.
    fn delete_delay_preset(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let Some(mut next) = self.delay.saved.clone() else {
            return;
        };
        if next.remove_preset(index).is_ok() {
            self.delay.renaming = None;
            self.delay.keys = None;
            self.persist_delay(
                move |saved| saved.remove_preset(index).map(drop).map_err(Unmade::Preset),
                Change::PresetDeleted,
                cx,
            );
        }
    }

    /// The presets section.
    pub(super) fn delay_presets_section(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let panel = glass_panel(palette).child(section_header(
            text(Key::DelayPresetsSection, language),
            None,
            palette,
        ));
        let (Some(saved), Some(name)) = (
            self.delay.saved.clone(),
            self.delay.fields.as_ref().map(|fields| fields.name.clone()),
        ) else {
            return panel;
        };
        let mut panel = panel;
        if saved.presets.is_empty() {
            panel = panel.child(note(text(Key::DelayPresetsNone, language), palette));
        }
        for (index, preset) in saved.presets.iter().enumerate() {
            let renaming = self
                .delay
                .renaming
                .as_ref()
                .filter(|rename| rename.index == index)
                .map(|rename| (rename.input.clone(), rename.problem));
            panel = panel.child(match renaming {
                Some((input, problem)) => self.rename_row(input, problem, language, palette, cx),
                None => self.preset_row(index, preset, saved.unit, language, palette, cx),
            });
        }
        panel.child(self.add_preset_row(name, language, palette, cx))
    }

    /// A preset: its name and delay, Use, Rename and Delete.
    fn preset_row(
        &mut self,
        index: usize,
        preset: &UserDelayPreset,
        unit: DelayUnit,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let delay = shown(preset.delay, unit, language);
        let name = preset.name.as_str();
        let idle = !self.delay.saving;
        let use_name = fill(
            Key::DelayPresetUseName,
            language,
            &[("name", name), ("delay", delay.as_str())],
        );
        let rename_name = fill(Key::DelayPresetRenameName, language, &[("name", name)]);
        let delete_name = fill(Key::DelayPresetDeleteName, language, &[("name", name)]);
        let use_button = self
            .preset_button(
                USE,
                index,
                Key::DelayPresetUse,
                use_name,
                ButtonKind::Secondary,
                true,
                palette,
                cx,
            )
            .on_click(cx.listener(move |view, _, _, cx| view.use_delay_preset(index, cx)));
        let rename = self.preset_button(
            RENAME,
            index,
            Key::DelayPresetRename,
            rename_name,
            ButtonKind::Quiet,
            idle,
            palette,
            cx,
        );
        let rename = if idle {
            rename.on_click(cx.listener(move |view, _, _, cx| view.start_rename(index, cx)))
        } else {
            rename
        };
        let delete = self.preset_button(
            DELETE,
            index,
            Key::DelayPresetDelete,
            delete_name,
            ButtonKind::Quiet,
            idle,
            palette,
            cx,
        );
        let delete = if idle {
            delete.on_click(cx.listener(move |view, _, _, cx| view.delete_delay_preset(index, cx)))
        } else {
            delete
        };
        let shortcut = self.preset_shortcut(index, preset, language, palette, cx);
        let row = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(spacing::S))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .gap(px(spacing::M))
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .child(preset.name.clone()),
                    )
                    .child(div().text_color(palette.text_muted).child(delay)),
            )
            .children(shortcut.keys)
            .child(use_button)
            .children(shortcut.buttons)
            .child(rename)
            .child(delete);
        div()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .child(row)
            .children(shortcut.said)
    }

    /// A button of a preset row, shown as `label` and named `name`; a
    /// disabled one takes no focus.
    #[allow(clippy::too_many_arguments)] // one button, each part named
    pub(super) fn preset_button(
        &mut self,
        kind_id: &'static str,
        index: usize,
        label: Key,
        name: String,
        kind: ButtonKind,
        enabled: bool,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Stateful<Div> {
        let element = button(
            (kind_id, index),
            text(label, locale::language(cx)),
            kind,
            !enabled,
            palette,
        )
        .aria_label(name);
        if !enabled {
            return element;
        }
        let focus = self.focus.get(kind_id, number(index), cx);
        self.focusable(element, &focus, radius::MD, palette)
    }

    /// The rename field of a preset, with Save and Cancel.
    fn rename_row(
        &mut self,
        input: Entity<TextInput>,
        problem: Option<PresetError>,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let message = match problem {
            Some(problem) => FieldMessage::Error(text(preset_error_key(problem), language).into()),
            None => FieldMessage::None,
        };
        let idle = !self.delay.saving;
        let save = self.delay_button(
            RENAME_SAVE,
            Key::CommonSave,
            ButtonKind::Primary,
            idle,
            palette,
            cx,
        );
        let save = if idle {
            save.on_click(cx.listener(|view, _, _, cx| view.finish_rename(cx)))
        } else {
            save
        };
        let cancel = self
            .delay_button(
                RENAME_CANCEL,
                Key::DelayPresetRenameCancel,
                ButtonKind::Quiet,
                true,
                palette,
                cx,
            )
            .on_click(cx.listener(|view, _, _, cx| view.cancel_rename(cx)));
        div()
            .flex()
            .flex_wrap()
            .items_end()
            .gap(px(spacing::S))
            .child(div().flex_1().min_w(px(200.0)).child(field(
                text(Key::DelayPresetRenameLabel, language),
                input,
                message,
                palette,
            )))
            .child(cancel)
            .child(save)
    }

    /// The new preset's name and Add preset.
    fn add_preset_row(
        &mut self,
        name: Entity<TextInput>,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let message = match self.delay.add_problem {
            Some(problem) => FieldMessage::Error(text(preset_error_key(problem), language).into()),
            None => FieldMessage::Help(text(Key::DelayPresetNameHelp, language).into()),
        };
        let can_add = !self.delay.saving && self.delay.draft.is_valid();
        let add = self.delay_button(
            ADD,
            Key::DelayPresetAdd,
            ButtonKind::Secondary,
            can_add,
            palette,
            cx,
        );
        let add = if can_add {
            add.on_click(cx.listener(|view, _, _, cx| view.add_delay_preset(cx)))
        } else {
            add
        };
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(spacing::S))
            .child(div().flex_1().min_w(px(200.0)).child(field(
                text(Key::DelayPresetNameLabel, language),
                name,
                message,
                palette,
            )))
            .child(add)
    }
}

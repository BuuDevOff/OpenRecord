//! The settings of one recording of a source: a copy changed here and saved
//! as a whole, or given up.

use std::rc::Rc;

use gpui::{
    div, prelude::*, AnyElement, Context, Div, Entity, KeyDownEvent, Role, SharedString, Window,
};
use openrecord_application::ports::source_recordings::SourceRecording;
use openrecord_domain::canvas::CanvasSet;
use openrecord_domain::ids::AudioTrackId;
use openrecord_domain::naming::{FileNameTemplate, TemplateError, MAX_TEMPLATE_CHARS};
use openrecord_domain::scene::{normalize_name, SceneCollection};
use openrecord_domain::source_recording::{SourceRecordingId, SourceTarget};

use super::model::{self, Offer, Sound};
use super::{caption, column, Look, SourceRecordingsView};
use crate::components::{
    button, choice, field, kept_focus, select, tab_stop, toggle, ButtonKind, FieldMessage,
    OnChange, TextInput, SWITCH_RADIUS,
};
use crate::locale::{self, text, Key, Language, Sentence};
use crate::native::file_dialog::{pick_path, OpenRequest, Picked};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{px, radius, spacing};
use crate::views::production::hotkeys::{
    captured, shortcut_label, shortcut_table, BackgroundShortcuts, Captured,
};
use crate::views::settings::{routed_tracks, template_error_key};

/// Room in the name's field: 100 characters of up to 4 bytes.
const NAME_BYTES: usize = 400;

/// What was typed and cannot be kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wrong {
    Name,
    FileName(TemplateError),
}

/// The settings open.
pub(super) struct Editor {
    /// The one changed; `None` for a new one.
    of: Option<SourceRecordingId>,
    /// The settings as they are here.
    pub(super) recording: SourceRecording,
    pub(super) name: Entity<TextInput>,
    file_name: Entity<TextInput>,
    canvases: CanvasSet,
    /// The recorded tracks of the routing.
    tracks: Vec<(AudioTrackId, String)>,
    wrong: Option<Wrong>,
    /// Waiting for the keys of its shortcut.
    capturing: bool,
    /// Why the last keys were refused.
    refused: Option<Sentence>,
}

impl Editor {
    pub(super) fn is_new(&self) -> bool {
        self.of.is_none()
    }

    pub(super) fn is_of(&self, id: SourceRecordingId) -> bool {
        self.of == Some(id)
    }
}

/// The scenes open now and the canvases.
fn scenes(cx: &gpui::App) -> Option<(std::sync::Arc<SceneCollection>, CanvasSet)> {
    let services = cx.try_global::<UiServices>()?;
    let canvases = services.preferences.canvas_set().ok().flatten();
    Some((
        services.scenes.service.snapshot(),
        canvases.unwrap_or_else(CanvasSet::standard),
    ))
}

impl SourceRecordingsView {
    /// Open the settings of `id`, or of a new one.
    pub(super) fn edit(&mut self, id: Option<SourceRecordingId>, cx: &mut Context<'_, Self>) {
        let language = locale::language(cx);
        let Some((collection, canvases)) = scenes(cx) else {
            return;
        };
        self.problem = None;
        let kept = id.and_then(|id| {
            let mut rows = self.rows.iter();
            rows.find(|row| row.listed.recording.id == id)
                .map(|row| row.listed.recording.clone())
        });
        let recording = kept.or_else(|| {
            let offers = model::targets(&collection, &canvases, None, language);
            let target = *offers.values.first()?;
            let name = model::name_of(target, &collection, &canvases, language);
            let id = SourceRecordingId::from_raw(0);
            Some(SourceRecording::new(id, name, target, None))
        });
        let Some(recording) = recording else {
            self.problem = Some(text(Key::SourceRecNothingToRecord, language).to_owned());
            cx.notify();
            return;
        };
        let routing = cx.try_global::<UiServices>().and_then(|services| {
            let routing = services.audio.routing.as_ref()?;
            Some(routed_tracks(&routing.document()))
        });
        let name = cx.new(|cx| {
            TextInput::named(Key::SourceRecName, Key::SourceRecName, NAME_BYTES, cx)
                .with_text(&recording.name)
        });
        let file_name = cx.new(|cx| {
            let most = MAX_TEMPLATE_CHARS * 4;
            TextInput::named(Key::SourceRecFileName, Key::SourceRecFileName, most, cx)
                .with_text(recording.file_name.as_str())
        });
        self.editor = Some(Editor {
            of: id,
            recording,
            name,
            file_name,
            canvases,
            tracks: routing.unwrap_or_default(),
            wrong: None,
            capturing: false,
            refused: None,
        });
        cx.notify();
    }

    /// Change the settings open.
    fn change(&mut self, change: impl FnOnce(&mut SourceRecording), cx: &mut Context<'_, Self>) {
        if let Some(editor) = self.editor.as_mut() {
            change(&mut editor.recording);
            cx.notify();
        }
    }

    /// Record `target`: a name and a pattern the user did not type follow it.
    pub(super) fn choose_target(&mut self, target: SourceTarget, cx: &mut Context<'_, Self>) {
        let language = locale::language(cx);
        let Some((collection, canvases)) = scenes(cx) else {
            return;
        };
        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let named = |target| model::name_of(target, &collection, &canvases, language);
        let (before, now) = (named(editor.recording.target), named(target));
        editor.recording.target = target;
        let typed = editor.file_name.read(cx).text().to_owned();
        if editor.name.read(cx).text() == before {
            let pattern = model::pattern_after(&typed, &before, &now);
            editor.name.update(cx, |name, cx| name.set_text(&now, cx));
            editor
                .file_name
                .update(cx, |file, cx| file.set_text(&pattern, cx));
        }
        cx.notify();
    }

    /// Give the settings up.
    fn close_editor(&mut self, cx: &mut Context<'_, Self>) {
        self.stop_capturing(cx);
        self.editor = None;
        cx.notify();
    }

    /// Save the settings open and close them, or say what cannot be kept.
    pub(super) fn save(&mut self, cx: &mut Context<'_, Self>) {
        self.stop_capturing(cx);
        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let name = normalize_name(editor.name.read(cx).text()).map_err(|_| Wrong::Name);
        let pattern = FileNameTemplate::parse(editor.file_name.read(cx).text());
        let (name, file_name) = match (name, pattern) {
            (Ok(name), Ok(pattern)) => (name, pattern),
            (Err(wrong), _) => return self.say_wrong(wrong, cx),
            (_, Err(error)) => return self.say_wrong(Wrong::FileName(error), cx),
        };
        let mut recording = editor.recording.clone();
        recording.name = name;
        recording.file_name = file_name;
        recording.collection = recording
            .target
            .is_of_a_collection()
            .then(|| {
                let services = cx.try_global::<UiServices>()?;
                services.scenes.service.keyed_snapshot().0
            })
            .flatten();
        let of = editor.of;
        self.editor = None;
        self.act(
            move |sources| match of {
                Some(_) => sources.update(recording),
                None => sources
                    .add(|id| SourceRecording { id, ..recording })
                    .map(drop),
            },
            cx,
        );
    }

    fn say_wrong(&mut self, wrong: Wrong, cx: &mut Context<'_, Self>) {
        if let Some(editor) = self.editor.as_mut() {
            editor.wrong = Some(wrong);
        }
        cx.notify();
    }

    /// The settings open; nothing when none are.
    pub(super) fn editor_form(
        &mut self,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let language = locale::language(cx);
        let Some(editor) = self.editor.as_ref() else {
            return div().into_any_element();
        };
        let say = |key| text(key, language);
        let wrong = editor.wrong;
        let name = match wrong {
            Some(Wrong::Name) => FieldMessage::Error(say(Key::SourceRecNameWrong).into()),
            _ => FieldMessage::None,
        };
        let file_name = match wrong {
            Some(Wrong::FileName(error)) => {
                FieldMessage::Error(say(template_error_key(error)).into())
            }
            _ => FieldMessage::Help(say(Key::SourceRecFileNameHelp).into()),
        };
        let name = field(say(Key::SourceRecName), editor.name.clone(), name, palette);
        let input = editor.file_name.clone();
        let file_name = field(say(Key::SourceRecFileName), input, file_name, palette);
        let target = self.target_field(language, palette, window, cx);
        let picture = self.picture_fields(language, palette, window, cx);
        let sound = self.sound_field(language, palette, window, cx);
        let folder = self.folder_field(language, palette, window, cx);
        let shortcut = self.shortcut_field(language, palette, window, cx);
        let with_main = self.main_switch(language, palette, window, cx);
        let save = Look::plain(
            "source-recording-save",
            say(Key::CommonSave),
            ButtonKind::Primary,
        );
        let cancel = Look::plain(
            "source-recording-cancel",
            say(Key::SourceRecCancel),
            ButtonKind::Quiet,
        );
        column()
            .gap(px(spacing::M))
            .child(target)
            .child(name)
            .child(picture)
            .child(sound)
            .child(folder)
            .child(file_name)
            .child(shortcut)
            .child(with_main)
            .child(
                div()
                    .flex()
                    .gap(px(spacing::S))
                    .child(save.on(palette, window, cx, Self::save))
                    .child(cancel.on(palette, window, cx, Self::close_editor)),
            )
            .into_any_element()
    }

    fn target_field(
        &self,
        language: Language,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let (Some(editor), Some((collection, canvases))) = (&self.editor, scenes(cx)) else {
            return div();
        };
        let chosen = Some(editor.recording.target);
        let offer = model::targets(&collection, &canvases, chosen, language);
        let (label, help) = (Key::SourceRecTarget, Key::SourceRecTargetHelp);
        let id = "source-recording-target";
        offered(
            id,
            label,
            offer,
            true,
            palette,
            window,
            cx,
            |view, target, cx| {
                view.choose_target(target, cx);
            },
        )
        .child(caption(text(help, language), palette))
    }

    /// The size, the rate, the codec, the encoder, the bitrate and the
    /// format.
    fn picture_fields(
        &self,
        language: Language,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let Some(editor) = &self.editor else {
            return div();
        };
        let recording = &editor.recording;
        let video = recording.video;
        let size = offered(
            "source-recording-size",
            Key::SourceRecSize,
            model::sizes(&editor.canvases, video.size),
            true,
            palette,
            window,
            cx,
            |view, size, cx| view.change(|recording| recording.video.size = size, cx),
        );
        let rate = offered(
            "source-recording-fps",
            Key::SourceRecFrameRate,
            model::rates(video.frame_rate),
            true,
            palette,
            window,
            cx,
            |view, rate, cx| view.change(|recording| recording.video.frame_rate = rate, cx),
        );
        let codec = offered(
            "source-recording-codec",
            Key::SourceRecCodec,
            model::codecs(video.codec),
            false,
            palette,
            window,
            cx,
            |view, codec, cx| {
                view.change(
                    |recording| *recording = model::with_codec(recording.clone(), codec),
                    cx,
                );
            },
        );
        let encoder = offered(
            "source-recording-encoder",
            Key::SourceRecEncoder,
            model::encoders(video.codec, video.encoder, language),
            false,
            palette,
            window,
            cx,
            |view, encoder, cx| view.change(|recording| recording.video.encoder = encoder, cx),
        );
        let bitrate = offered(
            "source-recording-bitrate",
            Key::SourceRecBitrate,
            model::bitrates(video.rate, language),
            true,
            palette,
            window,
            cx,
            |view, rate, cx| view.change(|recording| recording.video.rate = rate, cx),
        );
        let container = offered(
            "source-recording-container",
            Key::SourceRecContainer,
            model::containers(recording),
            true,
            palette,
            window,
            cx,
            |view, container, cx| view.change(|recording| recording.container = container, cx),
        );
        column()
            .gap(px(spacing::M))
            .child(size)
            .child(rate)
            .child(codec)
            .child(encoder.child(caption(text(Key::SourceRecEncoderHelp, language), palette)))
            .child(bitrate)
            .child(container)
    }

    fn sound_field(
        &self,
        language: Language,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let Some(editor) = &self.editor else {
            return div();
        };
        let tracks = editor.recording.tracks.clone();
        let sound = Sound::of(&tracks);
        let some = !editor.tracks.is_empty();
        let values: Vec<Sound> = Sound::ALL
            .into_iter()
            .filter(|offered| *offered != Sound::Some || some || sound == Sound::Some)
            .collect();
        let offer = Offer {
            labels: values
                .iter()
                .map(|sound| text(sound.key(), language).into())
                .collect(),
            chosen: values.iter().position(|value| *value == sound).unwrap_or(0),
            values,
        };
        let recorded = editor.tracks.clone();
        let choice = offered(
            "source-recording-sound",
            Key::SourceRecSound,
            offer,
            false,
            palette,
            window,
            cx,
            move |view, sound, cx| {
                let tracks = sound.tracks(&recorded);
                view.change(|recording| recording.tracks = tracks, cx);
            },
        );
        if sound != Sound::Some {
            return choice;
        }
        let switches: Vec<Div> = editor
            .tracks
            .clone()
            .into_iter()
            .map(|(id, name)| {
                let on = tracks.keeps(id);
                let key = SharedString::from(format!("source-recording-track-{}", id.get()));
                switch(
                    key,
                    name.into(),
                    on,
                    palette,
                    window,
                    cx,
                    move |view, cx| {
                        view.change(
                            |recording| {
                                recording.tracks = model::with_track(&recording.tracks, id, !on);
                            },
                            cx,
                        );
                    },
                )
            })
            .collect();
        choice.children(switches)
    }

    fn folder_field(
        &self,
        language: Language,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let Some(editor) = &self.editor else {
            return div();
        };
        let say = |key| text(key, language);
        let folder = editor.recording.folder.as_ref();
        let shown = folder.map_or_else(
            || SharedString::from(say(Key::SourceRecFolderMain)),
            |folder| folder.display().to_string().into(),
        );
        let choose = Look::plain(
            "source-recording-folder",
            say(Key::FolderChoose),
            ButtonKind::Secondary,
        );
        let mut buttons = div()
            .flex()
            .flex_wrap()
            .gap(px(spacing::S))
            .child(choose.on(palette, window, cx, |_, cx| Self::pick_folder(cx)));
        if folder.is_some() {
            let reset = Look::plain(
                "source-recording-folder-reset",
                say(Key::SourceRecFolderReset),
                ButtonKind::Quiet,
            );
            buttons = buttons.child(reset.on(palette, window, cx, |view, cx| {
                view.change(|recording| recording.folder = None, cx);
            }));
        }
        let shown = column().child(shown).child(buttons);
        field(
            say(Key::SourceRecFolder),
            shown,
            FieldMessage::None,
            palette,
        )
    }

    fn pick_folder(cx: &mut Context<'_, Self>) {
        let prompt = text(Key::FolderPrompt, locale::language(cx));
        let picked = pick_path(OpenRequest::folder(prompt), cx);
        cx.spawn(async move |this, cx| {
            if let Picked::Chosen(folder) = picked.await {
                let _ = this.update(cx, |view, cx| {
                    view.change(|recording| recording.folder = Some(folder), cx);
                });
            }
        })
        .detach();
    }

    fn shortcut_field(
        &self,
        language: Language,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let Some(editor) = &self.editor else {
            return div();
        };
        let say = |key| text(key, language);
        let keys = editor.recording.shortcut.as_deref();
        let shown = if editor.capturing {
            let id = "source-recording-keys";
            let waiting = button(
                id,
                say(Key::SourceRecShortcutPress),
                ButtonKind::Secondary,
                false,
                palette,
            )
            .role(Role::TextInput)
            .debug_selector(move || id.to_owned())
            .on_key_down(cx.listener(Self::key_pressed));
            let focus = kept_focus((gpui::ElementId::from(id), "focus"), window, cx);
            if !focus.is_focused(window) {
                window.defer(cx, move |window, cx| window.focus(&focus, cx));
            }
            div().child(tab_stop(waiting, id, radius::MD, palette, window, cx))
        } else {
            let label = keys.map_or_else(
                || say(Key::SourceRecShortcutNone).to_owned(),
                shortcut_label,
            );
            let set = Look::plain(
                "source-recording-keys-set",
                say(Key::SourceRecShortcutSet),
                ButtonKind::Secondary,
            );
            let mut row = div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(spacing::S))
                .child(SharedString::from(label))
                .child(set.on(palette, window, cx, Self::capture_keys));
            if keys.is_some() {
                let clear = Look::plain(
                    "source-recording-keys-clear",
                    say(Key::SourceRecShortcutClear),
                    ButtonKind::Quiet,
                );
                row = row.child(clear.on(palette, window, cx, |view, cx| {
                    view.change(|recording| recording.shortcut = None, cx);
                }));
            }
            row
        };
        let refused = editor.refused.as_ref().map(Sentence::said);
        let message = FieldMessage::error_or_help(refused, say(Key::SourceRecShortcutHelp));
        field(say(Key::SourceRecShortcut), shown, message, palette)
    }

    /// Wait for the keys of the shortcut: the system gives those it holds
    /// back meanwhile.
    fn capture_keys(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(editor) = self.editor.as_mut() {
            editor.capturing = true;
            editor.refused = None;
            BackgroundShortcuts::get(cx).update(cx, |keys, cx| keys.hold_back(true, cx));
            cx.notify();
        }
    }

    fn stop_capturing(&mut self, cx: &mut Context<'_, Self>) {
        let editor = self.editor.as_mut();
        if editor.is_some_and(|editor| std::mem::take(&mut editor.capturing)) {
            BackgroundShortcuts::get(cx).update(cx, |keys, cx| keys.hold_back(false, cx));
            cx.notify();
        }
    }

    fn key_pressed(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<'_, Self>) {
        let pressed = captured(&event.keystroke);
        if !matches!(pressed, Captured::Leave) {
            cx.stop_propagation();
        }
        match pressed {
            Captured::Waiting => {}
            Captured::Cancel | Captured::Leave => self.stop_capturing(cx),
            Captured::Keys(keys) => {
                let Some(editor) = self.editor.as_mut() else {
                    return;
                };
                match shortcut_table(cx).check_source(editor.of, &keys) {
                    Ok(keys) => {
                        editor.recording.shortcut = Some(keys);
                        editor.refused = None;
                        self.stop_capturing(cx);
                    }
                    Err(refusal) => {
                        editor.refused = Some(refusal.sentence(&keys));
                        cx.notify();
                    }
                }
            }
        }
    }

    fn main_switch(
        &self,
        language: Language,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let on = self
            .editor
            .as_ref()
            .is_some_and(|editor| editor.recording.with_main);
        let label = text(Key::SourceRecWithMain, language).into();
        let id = "source-recording-with-main".into();
        switch(id, label, on, palette, window, cx, move |view, cx| {
            view.change(|recording| recording.with_main = !on, cx);
        })
    }
}

/// A field that chooses among `offer`: a drop-down when `list`, side by side
/// otherwise. `choose` is called with another value picked.
#[allow(clippy::too_many_arguments)] // one field: what it is, what it offers, where it is drawn
fn offered<T: Clone + 'static>(
    id: &'static str,
    label: Key,
    offer: Offer<T>,
    list: bool,
    palette: &Palette,
    window: &mut Window,
    cx: &mut Context<'_, SourceRecordingsView>,
    choose: impl Fn(&mut SourceRecordingsView, T, &mut Context<'_, SourceRecordingsView>) + 'static,
) -> Div {
    let label = text(label, locale::language(cx));
    let focus = kept_focus((gpui::ElementId::from(id), "focus"), window, cx);
    let ringed = focus.is_focused(window) && window.last_input_was_keyboard();
    let view = cx.weak_entity();
    let Offer {
        values,
        labels,
        chosen,
    } = offer;
    let pick: OnChange<usize> = Rc::new(move |index, _, cx| {
        if let Some(value) = values.get(index).cloned() {
            let _ = view.update(cx, |view, cx| choose(view, value, cx));
        }
    });
    let made = if list {
        select(id, &labels, chosen, &focus, ringed, palette, &pick).filling()
    } else {
        choice(id, &labels, chosen, &focus, ringed, palette, &pick)
    };
    let made = made.aria_label(label);
    field(label, made, FieldMessage::None, palette)
}

/// A switch with its label on its left.
fn switch(
    id: SharedString,
    label: SharedString,
    on: bool,
    palette: &Palette,
    window: &mut Window,
    cx: &mut Context<'_, SourceRecordingsView>,
    flip: impl Fn(&mut SourceRecordingsView, &mut Context<'_, SourceRecordingsView>) + 'static,
) -> Div {
    let named = id.to_string();
    let made = toggle(id.clone(), on, palette)
        .aria_label(label.clone())
        .debug_selector(move || named);
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(spacing::S))
        .child(label)
        .child(
            tab_stop(made, id, SWITCH_RADIUS, palette, window, cx)
                .on_click(cx.listener(move |view, _, _, cx| flip(view, cx))),
        )
}

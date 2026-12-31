//! The recordings of sources (ADR-0465): what each records, what it does,
//! how long and how large its file is, its Start and Stop, and its settings.
//!
//! It is drawn at the top of the recordings' dock and in Settings >
//! Recording. Each draws a view of its own over the same recordings. It reads
//! them when one starts, ends or changes, and once a second while one runs;
//! while none does, nothing runs here. Every call that opens an encoder or
//! writes the settings is made on the background executor.

mod editor;
mod model;
#[cfg(test)]
mod tests;

use std::sync::Arc;
use std::time::Duration;

use gpui::{
    div, prelude::*, AnyElement, Context, Div, ElementId, FontWeight, Role, SharedString, Task,
    Window,
};
use openrecord_application::services::source_recordings::{
    ListedRecording, SourceRecordingError, SourceRecordingState, SourceRecordings,
};
use openrecord_domain::source_recording::{SourceRecordingId, MAX_SOURCE_RECORDINGS};

use self::editor::Editor;
use super::controls::elapsed;
use super::hotkeys::set_source_shortcuts;
use super::readout::bytes;
use crate::components::{button, tab_stop, ButtonKind};
use crate::locale::{self, fill, service_words, text, Key, Language};
use crate::services::UiServices;
use crate::theme::{Appearance, Palette};
use crate::tokens::{font_size, px, radius, spacing};

/// How often the time and the size are read while one runs.
const EVERY: Duration = Duration::from_secs(1);

/// One recording as it is shown.
#[derive(Debug, Clone, PartialEq)]
struct Row {
    listed: ListedRecording,
    /// How large its file is, while it records.
    size: Option<u64>,
}

/// The recordings of sources: the list, and the settings of one.
pub(in crate::views) struct SourceRecordingsView {
    /// `None` where this build records none.
    sources: Option<Arc<SourceRecordings>>,
    rows: Vec<Row>,
    /// The settings open.
    editor: Option<Editor>,
    /// Why the last change was not made.
    problem: Option<String>,
    /// Reads the recordings.
    _reading: Option<Task<()>>,
}

impl std::fmt::Debug for SourceRecordingsView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SourceRecordingsView")
            .field("rows", &self.rows.len())
            .field("editing", &self.editor.is_some())
            .finish_non_exhaustive()
    }
}

/// Every recording with the size of its file. Reads the disk.
fn read(sources: &SourceRecordings) -> Vec<Row> {
    let size = |listed: &ListedRecording| match &listed.state {
        SourceRecordingState::Recording { path, .. } => {
            std::fs::metadata(path).ok().map(|file| file.len())
        }
        _ => None,
    };
    let listed = sources.list().into_iter();
    listed
        .map(|listed| Row {
            size: size(&listed),
            listed,
        })
        .collect()
}

impl SourceRecordingsView {
    pub(in crate::views) fn new(cx: &mut Context<'_, Self>) -> Self {
        let sources = cx
            .try_global::<UiServices>()
            .and_then(|services| services.source_recordings.clone());
        let reading = sources.clone().map(|sources| Self::follow(sources, cx));
        Self {
            rows: Vec::new(),
            sources,
            editor: None,
            problem: None,
            _reading: reading,
        }
    }

    /// Whether this build records sources.
    pub(in crate::views) fn is_offered(&self) -> bool {
        self.sources.is_some()
    }

    /// Read the recordings now, at each change, and each second while one
    /// runs.
    fn follow(sources: Arc<SourceRecordings>, cx: &mut Context<'_, Self>) -> Task<()> {
        let mut changes = sources.changes();
        cx.spawn(async move |this, cx| loop {
            let from = Arc::clone(&sources);
            let rows = cx
                .background_executor()
                .spawn(async move { read(&from) })
                .await;
            let runs = rows.iter().any(|row| row.listed.state.runs());
            let shown = this.update(cx, |view, cx| {
                if view.rows != rows {
                    view.rows = rows;
                    cx.notify();
                }
            });
            if shown.is_err() {
                return;
            }
            let changed = Box::pin(changes.changed());
            let goes_on = if runs {
                let second = Box::pin(cx.background_executor().timer(EVERY));
                match futures::future::select(changed, second).await {
                    futures::future::Either::Left((changed, _)) => changed,
                    futures::future::Either::Right(_) => true,
                }
            } else {
                changed.await
            };
            if !goes_on {
                return;
            }
        })
    }

    /// Run `act` off the UI thread; what it refuses is said here, or in the
    /// row of a start or a stop, which say it themselves.
    fn act(
        &mut self,
        act: impl FnOnce(&Arc<SourceRecordings>) -> Result<(), SourceRecordingError> + Send + 'static,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(sources) = self.sources.clone() else {
            return;
        };
        self.problem = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let done = cx
                .background_executor()
                .spawn(async move { act(&sources) })
                .await;
            let _ = this.update(cx, |view, cx| view.acted(done, cx));
        })
        .detach();
    }

    fn acted(&mut self, done: Result<(), SourceRecordingError>, cx: &mut Context<'_, Self>) {
        match done {
            Ok(()) => set_source_shortcuts(cx),
            // Said in its row.
            Err(SourceRecordingError::Recorder(_)) => {}
            Err(error) => self.problem = Some(error.to_string()),
        }
        cx.notify();
    }

    fn start_or_stop(&mut self, id: SourceRecordingId, cx: &mut Context<'_, Self>) {
        self.act(move |sources| sources.toggle(id), cx);
    }

    /// The whole of it: the title, the list and the settings open.
    fn body(&mut self, palette: &Palette, window: &mut Window, cx: &mut Context<'_, Self>) -> Div {
        let language = locale::language(cx);
        let say = |key| text(key, language);
        let rows: Vec<AnyElement> = self
            .rows
            .clone()
            .iter()
            .map(|row| {
                self.row(row, language, palette, window, cx)
                    .into_any_element()
            })
            .collect();
        let empty = rows.is_empty() && self.editor.is_none();
        let problem = self.problem.as_deref().map(|problem| {
            div()
                .id("source-recordings-problem")
                .role(Role::Alert)
                .text_size(px(font_size::CAPTION))
                .text_color(palette.error_text)
                .child(service_words(problem))
        });
        let adding = self.editor.as_ref().is_some_and(Editor::is_new);
        let new = adding.then(|| self.editor_form(palette, window, cx));
        column()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(say(Key::SourceRecTitle)),
            )
            .child(caption(say(Key::SourceRecHelp), palette))
            .children(empty.then(|| caption(say(Key::SourceRecNone), palette)))
            .children(rows)
            .children(new)
            .children(problem)
            .children((!adding).then(|| self.controls(language, palette, window, cx)))
    }

    /// Add, Start all and Stop all.
    fn controls(
        &self,
        language: Language,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let runs = |row: &Row| row.listed.state.runs();
        let mut row = div().flex().flex_wrap().gap(px(spacing::S));
        if self.rows.len() < MAX_SOURCE_RECORDINGS {
            let label = text(Key::SourceRecAdd, language);
            let look = Look::plain("source-recordings-add", label, ButtonKind::Secondary);
            row = row.child(look.on(palette, window, cx, |view, cx| view.edit(None, cx)));
        }
        if self.rows.iter().filter(|row| !runs(row)).count() > 1 {
            let label = text(Key::SourceRecStartAll, language);
            let look = Look::plain("source-recordings-start", label, ButtonKind::Quiet);
            row = row.child(look.on(palette, window, cx, |view, cx| {
                view.act(
                    |sources| {
                        sources.start_all();
                        Ok(())
                    },
                    cx,
                );
            }));
        }
        if self.rows.iter().filter(|row| runs(row)).count() > 1 {
            let label = text(Key::SourceRecStopAll, language);
            let look = Look::plain("source-recordings-stop", label, ButtonKind::Quiet);
            row = row.child(look.on(palette, window, cx, |view, cx| {
                view.act(
                    |sources| {
                        sources.stop_all();
                        Ok(())
                    },
                    cx,
                );
            }));
        }
        row
    }

    /// One recording: its name, what it does and its buttons, with its
    /// settings under it when they are open.
    fn row(
        &mut self,
        row: &Row,
        language: Language,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let recording = &row.listed.recording;
        let (id, name) = (recording.id, recording.name.as_str());
        let runs = row.listed.state.runs();
        let busy = matches!(
            row.listed.state,
            SourceRecordingState::Starting | SourceRecordingState::Stopping
        );
        let (said, wrong) = state_text(row, language);
        let state = div()
            .id(at("source-recording-state", id))
            .role(Role::Status)
            .text_size(px(font_size::CAPTION))
            .text_color(if wrong {
                palette.error_text
            } else {
                palette.text_muted
            })
            .debug_selector(move || format!("source-recording-state-{}", id.get()))
            .child(said);
        let named = |key| fill(key, language, &[("name", name)]);
        let (key, spoken) = if runs {
            (Key::SourceRecStop, named(Key::SourceRecStopName))
        } else {
            (Key::SourceRecStart, named(Key::SourceRecStartName))
        };
        let toggle = Look {
            id: at("source-recording-toggle", id),
            label: text(key, language),
            spoken: spoken.into(),
            kind: ButtonKind::Secondary,
            off: busy,
        };
        let mut buttons = div()
            .flex()
            .flex_wrap()
            .gap(px(spacing::XS))
            .child(toggle.on(palette, window, cx, move |view, cx| {
                view.start_or_stop(id, cx);
            }));
        let edited = self.editor.as_ref().is_some_and(|editor| editor.is_of(id));
        if !edited {
            let edit = Look {
                id: at("source-recording-edit", id),
                label: text(Key::SourceRecEdit, language),
                spoken: named(Key::SourceRecEditName).into(),
                kind: ButtonKind::Quiet,
                off: runs,
            };
            let remove = Look {
                id: at("source-recording-remove", id),
                label: text(Key::SourceRecRemove, language),
                spoken: named(Key::SourceRecRemoveName).into(),
                kind: ButtonKind::Quiet,
                off: runs,
            };
            buttons = buttons
                .child(edit.on(palette, window, cx, move |view, cx| view.edit(Some(id), cx)))
                .child(remove.on(palette, window, cx, move |view, cx| {
                    view.act(move |sources| sources.remove(id), cx);
                }));
        }
        let form = edited.then(|| self.editor_form(palette, window, cx));
        column()
            .p(px(spacing::S))
            .rounded(px(radius::MD))
            .border_1()
            .border_color(palette.control_border)
            .child(div().truncate().child(SharedString::from(name.to_owned())))
            .child(state)
            .child(buttons)
            .children(form)
    }
}

/// What a recording does, in a line, and whether it says something wrong.
fn state_text(row: &Row, language: Language) -> (String, bool) {
    let say = |key| text(key, language).to_owned();
    match &row.listed.state {
        SourceRecordingState::Starting => (say(Key::SourceRecStarting), false),
        SourceRecordingState::Stopping => (say(Key::SourceRecStopping), false),
        SourceRecordingState::Recording { recorded, note, .. } => {
            let slots = [("time", elapsed(*recorded)), ("size", bytes(row.size))];
            let slots = [("time", slots[0].1.as_str()), ("size", slots[1].1.as_str())];
            let mut said = fill(Key::SourceRecRunning, language, &slots);
            if let Some(note) = note {
                said.push_str(" · ");
                said.push_str(&service_words(note));
            }
            (said, false)
        }
        SourceRecordingState::Idle {
            problem: Some(problem),
            ..
        } => (service_words(problem), true),
        SourceRecordingState::Idle {
            last: Some(last), ..
        } => {
            let file = last.path.file_name().unwrap_or_default().to_string_lossy();
            let time = elapsed(last.recorded);
            let slots = [("file", file.as_ref()), ("time", time.as_str())];
            (fill(Key::SourceRecLast, language, &slots), false)
        }
        SourceRecordingState::Idle { .. } => (say(Key::SourceRecReady), false),
    }
}

/// The identifier of the control `name` of the recording `id`.
fn at(name: &'static str, id: SourceRecordingId) -> ElementId {
    ElementId::from((name, id.get()))
}

fn column() -> Div {
    div().flex().flex_col().gap(px(spacing::S))
}

fn caption(said: impl Into<SharedString>, palette: &Palette) -> Div {
    div()
        .text_size(px(font_size::CAPTION))
        .text_color(palette.text_muted)
        .child(said.into())
}

/// A button of the view.
struct Look {
    id: ElementId,
    label: &'static str,
    /// What a screen reader says.
    spoken: SharedString,
    kind: ButtonKind,
    off: bool,
}

impl Look {
    fn plain(id: &'static str, label: &'static str, kind: ButtonKind) -> Self {
        Self {
            id: id.into(),
            label,
            spoken: label.into(),
            kind,
            off: false,
        }
    }

    /// The button, a Tab stop that calls `act`; neither while it is off.
    fn on(
        self,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, SourceRecordingsView>,
        act: impl Fn(&mut SourceRecordingsView, &mut Context<'_, SourceRecordingsView>) + 'static,
    ) -> AnyElement {
        let named = self.id.to_string();
        let button = button(self.id.clone(), self.label, self.kind, self.off, palette)
            .role(Role::Button)
            .aria_label(self.spoken)
            .debug_selector(move || named);
        if self.off {
            return button.into_any_element();
        }
        tab_stop(button, self.id, radius::MD, palette, window, cx)
            .on_click(cx.listener(move |view, _, _, cx| act(view, cx)))
            .into_any_element()
    }
}

impl Render for SourceRecordingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let palette = cx.global::<Appearance>().settings.palette();
        self.body(&palette, window, cx)
            .debug_selector(|| "source-recordings".to_owned())
    }
}

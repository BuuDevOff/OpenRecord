//! A track renamed from the matrix's header (ADR-0182): F2 on the
//! grid, or a double click on a track's name along the top, opens a
//! field under the grid with the track's name selected. Enter renames
//! the track, one undo step through the routing service: its name is the
//! name the next recording gives that track (the MP4 handler name and
//! the Matroska track name). Escape leaves it as it was; a name the
//! routing would refuse keeps the field open, with the reason. Either
//! way the focus goes back to the grid.

use gpui::{div, prelude::*, Context, Div, Entity, Focusable, SharedString, Subscription, Window};
use openrecord_domain::audio_routing::limits::{is_valid_name, MAX_NAME_CHARS};
use openrecord_domain::audio_routing::node_editor::edit::rename_node_command;
use openrecord_domain::audio_routing::NodeRef;
use openrecord_domain::ids::AudioTrackId;

use super::RoutingMatrixView;
use crate::components::{FieldState, TextInput, TextInputEvent};
use crate::locale::{self, fill, say, say_with, text, Key, Language};
use crate::theme::Palette;
use crate::tokens::{font_size, line_height, px, spacing};

/// What a refused name says.
pub(super) const BAD_NAME: Key = Key::MatrixBadName;

/// Bytes the field keeps: more than a valid name, so a paste that is too
/// long is refused with the reason rather than cut to a valid one.
const FIELD_BYTES: usize = MAX_NAME_CHARS * 4 + 16;

/// Width of the field.
const FIELD_WIDTH: f32 = 240.0;

/// The open field.
pub(super) struct Field {
    /// The track it renames.
    pub(super) track: AudioTrackId,
    /// The track's name as the field opened, which the title says.
    pub(super) name: SharedString,
    pub(super) input: Entity<TextInput>,
    /// The name was refused.
    pub(super) refused: bool,
    _events: Subscription,
}

impl Field {
    /// What stands before the field, such as "Rename Track 2".
    pub(super) fn title(&self, language: Language) -> String {
        fill(
            Key::MatrixRenameTitle,
            language,
            &[("name", self.name.as_ref())],
        )
    }
}

/// The rename field and the renames on their way.
#[derive(Default)]
pub(super) struct RenameState {
    pub(super) field: Option<Field>,
    /// Renames sent and not answered yet.
    in_flight: usize,
}

impl RenameState {
    /// Whether a rename is on its way.
    pub(super) fn busy(&self) -> bool {
        self.in_flight > 0
    }
}

impl RoutingMatrixView {
    /// Open the field on the track of `column`, its name selected.
    pub(super) fn start_rename(
        &mut self,
        column: usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(track) = self.grid.columns.get(column) else {
            return;
        };
        let (id, name) = (track.track, track.name.clone());
        let track_name = name.clone();
        let words = move || {
            let label = say_with(Key::MatrixRenameField, &[("name", track_name.as_ref())]);
            [say(Key::MatrixTrackName).into(), label.into()]
        };
        let input = cx.new(|cx| {
            TextInput::following(words, FIELD_BYTES, cx)
                .with_text(&name)
                .with_all_selected()
        });
        let events = cx.subscribe_in(
            &input,
            window,
            |view, _, event: &TextInputEvent, window, cx| match event {
                TextInputEvent::Submitted => view.submit_rename(window, cx),
                TextInputEvent::Cancelled => view.stop_rename(window, cx),
                TextInputEvent::Changed => view.allow_rename(cx),
            },
        );
        window.focus(&input.read(cx).focus_handle(cx), cx);
        self.rename.field = Some(Field {
            track: id,
            name,
            input,
            refused: false,
            _events: events,
        });
        cx.notify();
    }

    /// Close the field without renaming; the grid takes the focus back.
    pub(super) fn stop_rename(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.rename.field.take().is_some() {
            window.focus(&self.focus, cx);
            cx.notify();
        }
    }

    fn allow_rename(&mut self, cx: &mut Context<'_, Self>) {
        let Some(field) = self.rename.field.as_mut() else {
            return;
        };
        if field.refused {
            field.refused = false;
            let input = field.input.clone();
            input.update(cx, |input, cx| input.set_state(FieldState::Normal, cx));
            cx.notify();
        }
    }

    /// Rename the field's track to the name typed, trimmed, shown at once.
    fn submit_rename(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(field) = self.rename.field.as_mut() else {
            return;
        };
        let name = field.input.read(cx).text().trim().to_owned();
        if !is_valid_name(&name) {
            field.refused = true;
            let input = field.input.clone();
            input.update(cx, |input, cx| input.set_state(FieldState::Invalid, cx));
            cx.notify();
            return;
        }
        let track = field.track;
        self.stop_rename(window, cx);
        let Some(column) = self.grid.columns.iter_mut().find(|c| c.track == track) else {
            return;
        };
        if column.name.as_ref() == name {
            return;
        }
        column.name = name.clone().into();
        self.error = None;
        let Some(routing) = self.routing.clone() else {
            return;
        };
        self.rename.in_flight += 1;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    routing
                        .edit_with(|draft| {
                            rename_node_command(draft, NodeRef::Track(track), &name).ok()
                        })
                        .map(|_| ())
                        .map_err(|error| error.to_string())
                })
                .await;
            this.update(cx, |view, cx| {
                view.rename.in_flight -= 1;
                if let Err(error) = result {
                    let language = locale::language(cx);
                    let said = fill(Key::MatrixNotRenamed, language, &[("error", &error)]);
                    view.error = Some(said.into());
                }
                view.reload(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The field under the grid, while open.
    pub(super) fn rename_row(&self, language: Language, palette: &Palette) -> Option<Div> {
        let field = self.rename.field.as_ref()?;
        let caption = |text: SharedString, color| {
            div()
                .flex_none()
                .text_size(px(font_size::CAPTION))
                .line_height(px(line_height::CAPTION))
                .text_color(color)
                .child(text)
        };
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(spacing::XS))
                .debug_selector(|| "matrix-rename".to_owned())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(spacing::S))
                        .child(caption(field.title(language).into(), palette.text))
                        .child(div().w(px(FIELD_WIDTH)).child(field.input.clone())),
                )
                .children(
                    field
                        .refused
                        .then(|| caption(text(BAD_NAME, language).into(), palette.error_text)),
                ),
        )
    }
}

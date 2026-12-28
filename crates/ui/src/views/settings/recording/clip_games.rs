//! The games of the Saved clips section (`TASK.md` 18.3, ADR-0389): clips
//! that start with a game, one folder per game, and the programs seen in
//! full screen, which the user names and sorts into games and others.
//!
//! The programs come from the clip book and go back to it on the
//! background executor. A name is kept with Enter or when its game switch
//! is flipped; a program the user corrected is never guessed again.

use std::sync::Arc;

use gpui::{
    div, prelude::*, App, Context, Div, Entity, FontWeight, Role, SharedString, Subscription,
};
use openrecord_application::ports::clip_book::{ClipBook, KnownProgram, MAX_NAME};
use openrecord_application::ports::preferences::ClipPreferences;

use crate::components::{button, field, ButtonKind, FieldMessage, TextInput, TextInputEvent};
use crate::locale::{self, fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{px, radius, spacing};
use crate::views::production::hotkeys::BackgroundShortcuts;
use crate::views::settings::page::{error_note, note};
use crate::views::settings::SettingsView;

/// The focus names of the controls, in Tab order.
pub(in crate::views::settings) const WITH_GAMES: &str = "recording-clips-with-games";
/// One folder per game.
pub(in crate::views::settings) const GAME_FOLDERS: &str = "recording-clips-game-folders";
/// Whether a program is a game; its index is its place in the list.
pub(in crate::views::settings) const IS_GAME: &str = "recording-clips-is-game";
/// Forgets a program.
pub(in crate::views::settings) const FORGET: &str = "recording-clips-forget";

/// Room in a name's field: [`MAX_NAME`] characters of up to 4 bytes.
const NAME_BYTES: usize = MAX_NAME * 4;

/// What is done to the book, and whether it was kept.
type Change = Box<dyn FnOnce(&dyn ClipBook) -> bool + Send>;

/// A program and the field of its name.
#[derive(Debug)]
struct Row {
    known: KnownProgram,
    name: Entity<TextInput>,
    _events: Subscription,
}

/// The state of the list.
#[derive(Debug, Default)]
pub(in crate::views::settings) struct GamesPart {
    /// The programs, last seen first; `None` until they are read.
    rows: Option<Vec<Row>>,
    /// The language the fields are named in.
    language: Language,
    reading: bool,
    stale: bool,
    /// The last change was not written.
    failed: bool,
}

impl GamesPart {
    /// The page is left: programs may be seen meanwhile.
    pub(in crate::views::settings) fn leave(&mut self) {
        self.stale = true;
    }

    /// The field of the name at `at`.
    #[cfg(test)]
    pub(in crate::views::settings) fn name(&self, at: usize) -> Option<&Entity<TextInput>> {
        self.rows.as_ref()?.get(at).map(|row| &row.name)
    }
}

fn book(cx: &App) -> Option<Arc<dyn ClipBook>> {
    let media = &cx.try_global::<UiServices>()?.media;
    media.book.clone().filter(|_| media.knows_games)
}

/// `known` as the user corrected it: an empty name leaves the one it had.
pub(in crate::views::settings) fn corrected(
    known: &KnownProgram,
    typed: &str,
    game: bool,
) -> KnownProgram {
    let typed: String = typed.trim().chars().take(MAX_NAME).collect();
    KnownProgram {
        program: known.program.clone(),
        name: if typed.is_empty() {
            known.name.clone()
        } else {
            typed
        },
        game,
        corrected: true,
    }
}

impl SettingsView {
    /// Make `change` to the book, if any, then read the programs again.
    fn follow_programs(&mut self, change: Option<Change>, cx: &mut Context<'_, Self>) {
        let Some(book) = book(cx) else { return };
        let games = &mut self.recording.games;
        games.reading = true;
        games.stale = false;
        cx.spawn(async move |this, cx| {
            let (kept, programs) = cx
                .background_executor()
                .spawn(async move {
                    let kept = change.is_none_or(|change| change(&*book));
                    (kept, book.programs())
                })
                .await;
            this.update(cx, |view, cx| {
                view.show_programs(programs, cx);
                view.recording.games.reading = false;
                view.recording.games.failed = !kept;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Show `programs`, keeping the field of each one already there.
    fn show_programs(&mut self, programs: Vec<KnownProgram>, cx: &mut Context<'_, Self>) {
        let language = locale::language(cx);
        let mut old = self.recording.games.rows.take().unwrap_or_default();
        let rows = programs
            .into_iter()
            .rev()
            .map(|known| {
                // The field stays, with what is typed and the focus.
                let same = |row: &Row| row.known.program == known.program;
                if let Some(at) = old.iter().position(same) {
                    let mut row = old.swap_remove(at);
                    if row.name.read(cx).text().trim().is_empty() {
                        row.name
                            .update(cx, |name, cx| name.set_text(&known.name, cx));
                    }
                    row.known = known;
                    return row;
                }
                let label = name_label(&known, language);
                let name = cx
                    .new(|cx| TextInput::plain("", &label, NAME_BYTES, cx).with_text(&known.name));
                let program = known.program.clone();
                let events = cx.subscribe(&name, move |view, _, event: &TextInputEvent, cx| {
                    if matches!(event, TextInputEvent::Submitted) {
                        view.correct_program(&program, None, cx);
                    }
                });
                Row {
                    known,
                    name,
                    _events: events,
                }
            })
            .collect();
        self.recording.games.rows = Some(rows);
        self.recording.games.language = language;
    }

    /// Keep the name typed for `program`, and whether it is a game when
    /// `game` says so.
    fn correct_program(&mut self, program: &str, game: Option<bool>, cx: &mut Context<'_, Self>) {
        let rows = self.recording.games.rows.as_ref();
        let Some(row) = rows.and_then(|rows| rows.iter().find(|row| row.known.program == program))
        else {
            return;
        };
        let next = corrected(
            &row.known,
            row.name.read(cx).text(),
            game.unwrap_or(row.known.game),
        );
        self.follow_programs(Some(Box::new(move |book| book.remember(next).is_ok())), cx);
    }

    /// The part about games; `None` where the system does not tell which
    /// program is in front.
    pub(super) fn clip_games(
        &mut self,
        clips: &ClipPreferences,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Option<Div> {
        book(cx)?;
        let games = &self.recording.games;
        if (games.rows.is_none() || games.stale) && !games.reading {
            self.follow_programs(None, cx);
        }
        let language = locale::language(cx);
        let say = |key| text(key, language);
        let (with_games, folders) = (clips.with_games, clips.game_folders);
        let start = self.selection_switch(
            WITH_GAMES,
            0,
            say(Key::ClipWithGames).into(),
            with_games,
            palette,
            cx,
            move |view, cx| {
                view.save_clips(move |clips| clips.with_games = !with_games, cx);
                if !with_games {
                    // The key is pressed with the game in front.
                    BackgroundShortcuts::get(cx).update(cx, BackgroundShortcuts::set_clips);
                }
            },
        );
        let folders = self.selection_switch(
            GAME_FOLDERS,
            0,
            say(Key::ClipGameFolders).into(),
            folders,
            palette,
            cx,
            move |view, cx| view.save_clips(move |clips| clips.game_folders = !folders, cx),
        );
        let title = |key| div().font_weight(FontWeight::MEDIUM).child(say(key));
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(spacing::S))
                .child(title(Key::ClipGames))
                .child(start)
                .child(note(say(Key::ClipWithGamesHelp), palette))
                .child(folders)
                .child(note(say(Key::ClipGameFoldersHelp), palette))
                .child(title(Key::ClipPrograms))
                .child(note(say(Key::ClipProgramsHelp), palette))
                .child(self.program_rows(palette, cx)),
        )
    }

    fn program_rows(&mut self, palette: &Palette, cx: &mut Context<'_, Self>) -> Div {
        let language = locale::language(cx);
        let games = &mut self.recording.games;
        let relabel = games.language != language;
        games.language = language;
        let rows: Vec<_> = games
            .rows
            .iter()
            .flatten()
            .map(|row| (row.known.clone(), row.name.clone()))
            .collect();
        let read = games.rows.is_some();
        let failed = games.failed.then(|| {
            error_note(
                "recording-clips-programs-problem",
                text(Key::ClipProgramsNotKept, language).to_owned(),
                palette,
            )
        });
        let mut column = div().flex().flex_col().gap(px(spacing::S));
        if read && rows.is_empty() {
            column = column.child(note(text(Key::ClipProgramsNone, language), palette));
        }
        for (at, (known, name)) in (0_u64..).zip(rows) {
            let label = name_label(&known, language);
            if relabel {
                name.update(cx, |input, cx| input.set_labels("", &label, cx));
            }
            column = column.child(self.program_row(at, &known, name, label, palette, cx));
        }
        column.children(failed)
    }

    fn program_row(
        &mut self,
        at: u64,
        known: &KnownProgram,
        name: Entity<TextInput>,
        label: String,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let about = |key| fill(key, language, &[("program", &known.program)]);
        let game = known.game;
        let program = known.program.clone();
        let switch = self.selection_switch(
            IS_GAME,
            at,
            about(Key::ClipProgramGame).into(),
            game,
            palette,
            cx,
            move |view, cx| view.correct_program(&program, Some(!game), cx),
        );
        let focus = self.focus.get(FORGET, at, cx);
        let program = known.program.clone();
        let forget = button(
            SharedString::from(format!("{FORGET}-{at}")),
            text(Key::ClipProgramForget, language),
            ButtonKind::Quiet,
            false,
            palette,
        )
        .role(Role::Button)
        .aria_label(SharedString::from(about(Key::ClipProgramForgetName)));
        let forget = self
            .focusable(forget, &focus, radius::MD, palette)
            .on_click(cx.listener(move |view, _, _, cx| {
                let program = program.clone();
                view.follow_programs(
                    Some(Box::new(move |book| book.forget_program(&program).is_ok())),
                    cx,
                );
            }));
        div()
            .flex()
            .flex_col()
            .gap(px(spacing::S))
            .child(field(
                SharedString::from(label),
                name,
                FieldMessage::None,
                palette,
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(spacing::S))
                    .child(switch)
                    .child(forget),
            )
    }
}

fn name_label(known: &KnownProgram, language: Language) -> String {
    fill(
        Key::ClipProgramName,
        language,
        &[("program", &known.program)],
    )
}

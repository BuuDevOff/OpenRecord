//! The Saved clips section of the Recording page (`TASK.md` 18.1,
//! ADR-0364): whether clips are kept ready, the three shorter lengths and their shortcuts, the audio
//! tracks a clip holds, and what tells the user a clip was saved. Its
//! parts about games and about space (ADR-0389) are `clip_games.rs` and
//! `clip_space.rs`, the one about clips without the window
//! `clip_background.rs`, the canvases of a clip `clip_canvases.rs`, and
//! where the content waits `clip_disk.rs`.
//!
//! The choices come from the preferences port and are saved through it on
//! the background executor, one save at a time: a switch as it is flipped,
//! the lengths with Save or Enter. The next clip reads them.

use crate::views::settings::page::{section_title, settings_panel};
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    div, prelude::*, App, Context, Div, Entity, Focusable, FontWeight, SharedString, Subscription,
};
use openrecord_application::ports::preferences::{ClipPreferences, CLIP_LENGTHS};
use openrecord_application::ports::recorder::RecordedTracks;
use openrecord_domain::ids::AudioTrackId;

use super::selection::routed_tracks;
use crate::components::{
    button, field, ButtonKind, FieldMessage, FieldState, TextInput, TextInputEvent,
};
use crate::locale::{self, fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{px, radius, spacing};
use crate::views::production::actions::{Shortcut, SAVE_CLIP_1, SAVE_CLIP_2, SAVE_CLIP_3};
use crate::views::production::hotkeys::shown_shortcut;
use crate::views::settings::page::{error_note, note};
use crate::views::settings::SettingsView;

/// Room in a length field; see `output.rs`.
const FIELD_BYTES: usize = 16;

/// The focus names of the section's controls, in Tab order.
pub(in crate::views::settings) const LENGTHS_SAVE: &str = "recording-clips-lengths-save";
/// The Every track switch.
pub(in crate::views::settings) const CLIP_EVERY_TRACK: &str = "recording-clips-every-track";
/// A track's switch; its index is the track's place in the list.
pub(in crate::views::settings) const CLIP_TRACK: &str = "recording-clips-track";
/// The full-screen game's switch.
pub(in crate::views::settings) const CLIP_GAME: &str = "recording-clips-game";
/// The notice's switch.
pub(in crate::views::settings) const CLIP_NOTICE: &str = "recording-clips-notice";
/// The sound's switch.
pub(in crate::views::settings) const CLIP_SOUND: &str = "recording-clips-sound";

/// The shortcut of each length, in their order.
const SHORTCUTS: [Shortcut; CLIP_LENGTHS] = [SAVE_CLIP_1, SAVE_CLIP_2, SAVE_CLIP_3];

/// The lengths typed as `typed`, or the place of the first that cannot be
/// used and why.
pub(in crate::views::settings) fn parse_lengths(
    typed: &[String; CLIP_LENGTHS],
) -> Result<[u32; CLIP_LENGTHS], (usize, Key)> {
    let mut lengths = [0; CLIP_LENGTHS];
    for (at, typed) in typed.iter().enumerate() {
        let typed = typed.trim();
        if typed.is_empty() || !typed.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err((at, Key::ReplayNotANumber));
        }
        lengths[at] = typed
            .parse()
            .ok()
            .filter(|seconds| (1..=ClipPreferences::MAX_SECONDS).contains(seconds))
            .ok_or((at, Key::ReplaySecondsOutOfRange))?;
    }
    Ok(lengths)
}

/// `chosen` with track `id` in (`on`) or out, among `tracks`, the
/// routing's: a track removed from the routing leaves the choice.
pub(in crate::views::settings) fn with_clip_track(
    chosen: &RecordedTracks,
    id: AudioTrackId,
    on: bool,
    tracks: &[AudioTrackId],
) -> RecordedTracks {
    RecordedTracks::only(tracks.iter().copied().filter(|track| {
        if *track == id {
            on
        } else {
            chosen.keeps(*track)
        }
    }))
}

/// The length fields and their subscriptions, which live and die with
/// them.
#[derive(Debug)]
struct LengthFields {
    inputs: [Entity<TextInput>; CLIP_LENGTHS],
    /// The language their accessible names are in.
    language: Language,
    _events: Vec<Subscription>,
}

/// What the section reads.
#[derive(Debug, Clone)]
struct ClipsRead {
    clips: ClipPreferences,
    /// The routing's recorded tracks, `None` when it did not load.
    tracks: Option<Vec<(AudioTrackId, String)>>,
}

/// The section's state.
#[derive(Debug, Default)]
pub(in crate::views::settings) struct ClipsSection {
    read: Option<ClipsRead>,
    fields: Option<LengthFields>,
    /// The page was left since the last read: the mixer may have changed
    /// the tracks.
    stale: bool,
    reading: bool,
    saving: bool,
    /// What the last save answered.
    outcome: Option<Result<(), String>>,
}

impl ClipsSection {
    fn needs_read(&self) -> bool {
        (self.read.is_none() || self.stale) && !self.reading && !self.saving
    }

    /// The page is left: read again when it comes back.
    pub(in crate::views::settings) fn leave(&mut self) {
        self.stale = true;
    }

    /// The choices as last read or saved.
    #[cfg(test)]
    pub(in crate::views::settings) fn clips(&self) -> Option<&ClipPreferences> {
        self.read.as_ref().map(|read| &read.clips)
    }

    /// The length fields, once made.
    #[cfg(test)]
    pub(in crate::views::settings) fn inputs(&self) -> Option<&[Entity<TextInput>; CLIP_LENGTHS]> {
        self.fields.as_ref().map(|fields| &fields.inputs)
    }
}

/// What a length field is called: its shortcut as the user reads it.
fn length_label(place: usize, language: Language, cx: &App) -> String {
    fill(
        Key::ClipLengthLabel,
        language,
        &[("shortcut", &shown_shortcut(cx, SHORTCUTS[place]).label)],
    )
}

impl SettingsView {
    /// Read the choices and the routing on the background executor.
    fn read_clips(&mut self, cx: &mut Context<'_, Self>) {
        let Some(services) = cx.try_global::<UiServices>() else {
            return;
        };
        let preferences = Arc::clone(&services.preferences);
        let routing = services.audio.routing.clone();
        self.recording.clips.reading = true;
        self.recording.clips.stale = false;
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move {
                    ClipsRead {
                        clips: preferences.clip_preferences().unwrap_or_default(),
                        tracks: routing.map(|routing| routed_tracks(&routing.document())),
                    }
                })
                .await;
            this.update(cx, |view, cx| {
                let section = &mut view.recording.clips;
                section.reading = false;
                // An answer older than a saved choice is not shown.
                if !section.stale || section.read.is_none() {
                    let lengths = read.clips.lengths;
                    let typed_over = section.fields.is_some();
                    section.read = Some(read);
                    if !typed_over {
                        view.make_length_fields(lengths, cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn make_length_fields(&mut self, lengths: [u32; CLIP_LENGTHS], cx: &mut Context<'_, Self>) {
        let language = locale::language(cx);
        let inputs: [Entity<TextInput>; CLIP_LENGTHS] = std::array::from_fn(|at| {
            let label = length_label(at, language, cx);
            cx.new(|cx| {
                TextInput::plain("", &label, FIELD_BYTES, cx).with_text(&lengths[at].to_string())
            })
        });
        let events = inputs
            .iter()
            .map(|input| {
                cx.subscribe(input, |view, _, event: &TextInputEvent, cx| match event {
                    TextInputEvent::Submitted => view.save_typed_lengths(cx),
                    TextInputEvent::Changed => {
                        view.recording.clips.outcome = None;
                        view.mark_length_fields(cx);
                        cx.notify();
                    }
                    TextInputEvent::Cancelled => {}
                })
            })
            .collect();
        self.recording.clips.fields = Some(LengthFields {
            inputs,
            language,
            _events: events,
        });
    }

    fn typed_lengths(&self, cx: &App) -> Option<[String; CLIP_LENGTHS]> {
        let fields = self.recording.clips.fields.as_ref()?;
        Some(std::array::from_fn(|at| {
            fields.inputs[at].read(cx).text().to_owned()
        }))
    }

    /// Show which length field holds a problem.
    fn mark_length_fields(&mut self, cx: &mut Context<'_, Self>) {
        let Some(typed) = self.typed_lengths(cx) else {
            return;
        };
        let wrong = parse_lengths(&typed).err().map(|(at, _)| at);
        let Some(fields) = self.recording.clips.fields.as_ref() else {
            return;
        };
        for (at, input) in fields.inputs.iter().enumerate() {
            let state = if wrong == Some(at) {
                FieldState::Invalid
            } else {
                FieldState::Normal
            };
            input.update(cx, |input, cx| input.set_state(state, cx));
        }
    }

    /// Save the typed lengths, if they can be used.
    fn save_typed_lengths(&mut self, cx: &mut Context<'_, Self>) {
        let lengths = self
            .typed_lengths(cx)
            .and_then(|typed| parse_lengths(&typed).ok());
        // The fields already show why values are refused.
        if let Some(lengths) = lengths {
            self.save_clips(move |clips| clips.lengths = lengths, cx);
        }
    }

    /// Save the choices with `change` made to them.
    pub(super) fn save_clips(
        &mut self,
        change: impl FnOnce(&mut ClipPreferences),
        cx: &mut Context<'_, Self>,
    ) {
        let Some(preferences) = cx
            .try_global::<UiServices>()
            .map(|services| Arc::clone(&services.preferences))
        else {
            return;
        };
        let section = &mut self.recording.clips;
        let Some(read) = section.read.as_ref() else {
            return;
        };
        let mut next = read.clips.clone();
        change(&mut next);
        if section.saving || next == read.clips {
            return;
        }
        section.saving = true;
        section.stale |= section.reading;
        section.outcome = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let kept = next.clone();
            let result = cx
                .background_executor()
                .spawn(async move { preferences.save_clip_preferences(&kept) })
                .await
                .map_err(|error| error.to_string());
            this.update(cx, |view, cx| {
                let section = &mut view.recording.clips;
                section.saving = false;
                if let (true, Some(read)) = (result.is_ok(), section.read.as_mut()) {
                    read.clips = next;
                }
                section.outcome = Some(result);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The Saved clips section; `None` where this build saves none.
    pub(super) fn clips_section(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Option<Div> {
        cx.try_global::<UiServices>()?.media.replay.as_ref()?;
        if self.recording.clips.needs_read() {
            self.read_clips(cx);
        }
        let language = locale::language(cx);
        let say = |key| text(key, language);
        let panel =
            settings_panel(palette).child(section_title(say(Key::ClipsSection), None, palette));
        let Some(read) = self.recording.clips.read.clone() else {
            return Some(panel.child(note(say(Key::OutputReading), palette)));
        };
        let kept = self.clips_choice(palette, cx);
        let canvases = self.clip_canvases(read.clips.canvases, palette, cx);
        let lengths = self.length_fields(&read.clips, palette, cx);
        let disk = self.clip_disk(&read.clips, palette, cx);
        let tracks = self.clip_tracks(&read, palette, cx);
        let (game, notice, sound) = (read.clips.game, read.clips.notice, read.clips.sound);
        let game = self.selection_switch(
            CLIP_GAME,
            0,
            say(Key::ClipGame).into(),
            game,
            palette,
            cx,
            move |view, cx| view.save_clips(move |clips| clips.game = !game, cx),
        );
        let notice = self.selection_switch(
            CLIP_NOTICE,
            0,
            say(Key::ClipNotice).into(),
            notice,
            palette,
            cx,
            move |view, cx| view.save_clips(move |clips| clips.notice = !notice, cx),
        );
        let sound = self.selection_switch(
            CLIP_SOUND,
            0,
            say(Key::ClipSound).into(),
            sound,
            palette,
            cx,
            move |view, cx| view.save_clips(move |clips| clips.sound = !sound, cx),
        );
        let games = self.clip_games(&read.clips, palette, cx);
        let background = self.clip_background(&read.clips, palette, cx);
        let limit = self.clip_limit(&read.clips, palette, cx);
        let outcome = self
            .recording
            .clips
            .outcome
            .as_ref()
            .map(|outcome| match outcome {
                Ok(()) => note(say(Key::OutputSaved), palette).into_any_element(),
                Err(reason) => error_note(
                    "recording-clips-problem",
                    fill(Key::OutputNotSaved, language, &[("reason", reason)]),
                    palette,
                )
                .into_any_element(),
            });
        Some(
            panel
                .children(kept)
                .children(canvases)
                .child(game)
                .child(note(say(Key::ClipGameHelp), palette))
                .children(games)
                .child(lengths)
                .children(disk)
                .child(tracks)
                .child(notice)
                .child(note(say(Key::ClipNoticeHelp), palette))
                .child(sound)
                .child(note(say(Key::ClipSoundHelp), palette))
                .children(limit)
                .children(background)
                .children(outcome),
        )
    }

    fn length_fields(
        &mut self,
        clips: &ClipPreferences,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let labels: [String; CLIP_LENGTHS] =
            std::array::from_fn(|at| length_label(at, language, cx));
        let Some(fields) = self.recording.clips.fields.as_mut() else {
            return div();
        };
        let inputs = fields.inputs.clone();
        if fields.language != language {
            fields.language = language;
            for (input, label) in inputs.iter().zip(&labels) {
                input.update(cx, |input, cx| input.set_labels("", label, cx));
            }
        }
        let typed = self.typed_lengths(cx).unwrap_or_default();
        let parsed = parse_lengths(&typed);
        let can_save =
            !self.recording.clips.saving && parsed.is_ok_and(|lengths| lengths != clips.lengths);
        let save = button(
            LENGTHS_SAVE,
            text(Key::CommonSave, language),
            ButtonKind::Secondary,
            !can_save,
            palette,
        );
        let save = if can_save {
            let focus = self.focus.get(LENGTHS_SAVE, 0, cx);
            self.focusable(save, &focus, radius::MD, palette)
                .on_click(cx.listener(|view, _, window, cx| {
                    // The button goes once it is saved.
                    if let Some(fields) = view.recording.clips.fields.as_ref() {
                        let first = fields.inputs[0].read(cx).focus_handle(cx);
                        window.focus(&first, cx);
                    }
                    view.save_typed_lengths(cx);
                }))
        } else {
            save
        };
        div()
            .flex()
            .flex_col()
            .gap(px(spacing::S))
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .child(text(Key::ClipLengths, language)),
            )
            .child(note(text(Key::ClipLengthsHelp, language), palette))
            .children(
                inputs
                    .into_iter()
                    .zip(labels)
                    .enumerate()
                    .map(|(at, (input, label))| {
                        let message = match parsed {
                            Err((wrong, why)) if wrong == at => {
                                FieldMessage::Error(text(why, language).into())
                            }
                            _ => FieldMessage::Help(text(Key::ClipLengthHelp, language).into()),
                        };
                        field(SharedString::from(label), input, message, palette)
                    }),
            )
            .child(div().flex().justify_end().child(save))
    }

    /// The Every track switch, then one switch per track when tracks are
    /// chosen one by one.
    fn clip_tracks(
        &mut self,
        read: &ClipsRead,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let say = |key| text(key, language);
        let column = div().flex().flex_col().gap(px(spacing::S)).child(
            div()
                .font_weight(FontWeight::MEDIUM)
                .child(say(Key::ClipTracks)),
        );
        let Some(tracks) = read.tracks.clone() else {
            return column.child(note(say(Key::SelectionNoRouting), palette));
        };
        let ids: Rc<[AudioTrackId]> = tracks.iter().map(|(id, _)| *id).collect();
        let chosen = read.clips.tracks.clone();
        let every = chosen.is_all();
        let every_switch = {
            let ids = Rc::clone(&ids);
            self.selection_switch(
                CLIP_EVERY_TRACK,
                0,
                say(Key::ClipEveryTrack).into(),
                every,
                palette,
                cx,
                move |view, cx| {
                    let next = if every {
                        RecordedTracks::only(ids.iter().copied())
                    } else {
                        RecordedTracks::All
                    };
                    view.save_clips(move |clips| clips.tracks = next, cx);
                },
            )
        };
        let mut column = column.child(every_switch);
        if every {
            return column.child(note(say(Key::ClipTracksHelp), palette));
        }
        for (at, (id, name)) in (0_u64..).zip(tracks) {
            let on = chosen.keeps(id);
            let chosen = chosen.clone();
            let ids = Rc::clone(&ids);
            column = column.child(self.selection_switch(
                CLIP_TRACK,
                at,
                name.into(),
                on,
                palette,
                cx,
                move |view, cx| {
                    let next = with_clip_track(&chosen, id, !on, &ids);
                    view.save_clips(move |clips| clips.tracks = next, cx);
                },
            ));
        }
        if ids.iter().all(|id| !chosen.keeps(*id)) {
            column = column.child(note(say(Key::ClipNoTrack), palette));
        }
        column.child(note(say(Key::ClipTracksHelp), palette))
    }
}

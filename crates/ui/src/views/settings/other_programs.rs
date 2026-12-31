//! What other programs keep on this computer and Open Record can bring
//! (ADR-0428), on the Advanced page: scene collections, the settings of
//! OBS Studio's profiles, the clips of Medal.
//!
//! A collection is added as Import collection adds a file. The settings of
//! a profile are shown first, now and after, and changed once the user
//! agrees; so are the clips, counted before they are copied. Every read
//! and every copy runs on the background executor. Names are shown, never
//! logged; no path is shown.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;
use std::time::Duration;

use gpui::{div, prelude::*, AnyElement, Context, KeyDownEvent, Role, SharedString};
use openrecord_application::cancellation::{cancellation_pair, Canceller};
use openrecord_application::ports::clip_import::{ClipImportError, ClipsBrought, ClipsFound};
use openrecord_application::ports::profile_import::{FoundProfile, LeftOut, ProfileReadError};
use openrecord_application::ports::recorder::RecordingContainer;
use openrecord_application::ports::recovery::plain_bytes;
use openrecord_application::ports::scene_import::FoundCollection;
use openrecord_application::services::profile_import::{ProfileChange, ProfilePlan};

use super::page::{error_note, note, row, section_title, settings_panel};
use super::{delay, output_encoder, video, SettingsCategory, SettingsView};
use crate::components::{button, ButtonKind};
use crate::locale::{current, say, say_with, service_words, Key};
use crate::native::file_dialog::{pick_path, OpenRequest, Picked};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{px, radius, spacing};
use crate::views::import_report;
use crate::views::production::add_from_file;

/// Focus names of the section's controls; those of a list are numbered.
const COLLECTION_FOCUS: &str = "other-collection";
const REPORT_FOCUS: &str = "other-report";
const PROFILE_FOCUS: &str = "other-profile";
const LOOK_FOCUS: &str = "other-look";
const PICK_FOCUS: &str = "other-pick";
const KEEP_FOCUS: &str = "other-keep";
const CONFIRM_FOCUS: &str = "other-confirm";
const STOP_FOCUS: &str = "other-stop";

/// Most collections listed: any other opens from the Scenes panel.
const MOST_LISTED: usize = 12;
/// Longest name shown, in characters.
const MOST_NAME: usize = 60;
/// How often the progress of a copy is read.
const PROGRESS_POLL: Duration = Duration::from_millis(250);

/// A control: its focus name and its number.
type Stop = (&'static str, u64);

/// What was found on this computer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Found {
    collections: Vec<FoundCollection>,
    profiles: Vec<FoundProfile>,
    /// Medal's folder, when it is in a usual place.
    clips: Option<PathBuf>,
}

/// Whether the computer was looked at.
#[derive(Debug, Default)]
enum Read {
    #[default]
    NotAsked,
    Asked,
    Answered(Found),
}

/// What the section asks before it changes or copies anything.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Question {
    /// Change the settings to those of a profile.
    Profile { name: String, plan: ProfilePlan },
    /// Copy the clips found.
    Clips(ClipsFound),
}

/// What the section is doing.
#[derive(Debug)]
enum Busy {
    /// Waiting for the control numbered so.
    On(Stop),
    /// Copying clips.
    Copying {
        percent: Arc<AtomicU8>,
        /// Cancels the copy; gone once it was asked to stop.
        canceller: Option<Canceller>,
    },
}

/// The line under the section.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Said {
    text: String,
    /// Whether something failed.
    failed: bool,
}

impl Said {
    fn done(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            failed: false,
        }
    }

    fn failed(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            failed: true,
        }
    }
}

/// The state of the section.
#[derive(Debug, Default)]
pub(super) struct OtherProgramsSection {
    read: Read,
    busy: Option<Busy>,
    question: Option<Question>,
    /// The control the question came from, which takes the focus back.
    asked_from: Option<Stop>,
    said: Option<Said>,
}

impl OtherProgramsSection {
    /// The page is left: the computer is looked at again when it comes
    /// back. A copy goes on.
    pub(super) fn forget(&mut self) {
        if matches!(self.read, Read::Answered(_)) {
            self.read = Read::NotAsked;
        }
        self.question = None;
        if self.busy.is_none() {
            self.said = None;
        }
    }
}

/// `name` short enough for a row.
fn short(name: &str) -> String {
    let mut short: String = name.chars().take(MOST_NAME).collect();
    if name.chars().nth(MOST_NAME).is_some() {
        short.push('…');
    }
    short
}

/// The name of a container, as the Recording page offers it.
fn container_name(container: RecordingContainer) -> &'static str {
    match container {
        RecordingContainer::ClassicMp4 => say(Key::RemuxClassicMp4),
        other => other.choice_name(),
    }
}

/// `change` as a line: the setting, now, after.
fn change_line(change: &ProfileChange) -> String {
    let kbps = |count: u32| say_with(Key::OtherKbps, &[("count", &count.to_string())]);
    let seconds = |count: u32| say_with(Key::OtherSeconds, &[("count", &count.to_string())]);
    let rate = |rate| say_with(Key::OtherFps, &[("rate", &video::rate_text(rate))]);
    let (key, before, after) = match *change {
        ProfileChange::Container(before, after) => (
            Key::OtherContainer,
            container_name(before).to_owned(),
            container_name(after).to_owned(),
        ),
        ProfileChange::Bitrate(before, after) => (Key::OtherBitrate, kbps(before), kbps(after)),
        ProfileChange::Size(before, after) => (
            Key::OtherSize,
            format!("{} × {}", before.width, before.height),
            format!("{} × {}", after.width, after.height),
        ),
        ProfileChange::FrameRate(before, after) => (Key::OtherRate, rate(before), rate(after)),
        ProfileChange::ClipLength(before, after) => {
            (Key::OtherClips, seconds(before), seconds(after))
        }
        ProfileChange::Delay(before, after) => (Key::OtherDelay, seconds(before), seconds(after)),
    };
    say_with(
        Key::OtherChange,
        &[
            ("setting", say(key)),
            ("before", &before),
            ("after", &after),
        ],
    )
}

/// What a profile holds and is not brought, in one line.
fn left_out_line(left_out: &[LeftOut]) -> Option<String> {
    let names: Vec<&str> = LeftOut::ALL
        .into_iter()
        .filter(|left| left_out.contains(left))
        .map(|left| {
            say(match left {
                LeftOut::Container => Key::OtherLeftContainer,
                LeftOut::RecordingQuality => Key::OtherLeftQuality,
                LeftOut::Bitrate => Key::OtherLeftBitrate,
                LeftOut::Size => Key::OtherLeftSize,
                LeftOut::FrameRate => Key::OtherLeftRate,
                LeftOut::ClipLength => Key::OtherLeftClips,
                LeftOut::Delay => Key::OtherLeftDelay,
                LeftOut::SoundBitrate => Key::OtherLeftSound,
                LeftOut::Splitting => Key::OtherLeftSplit,
                LeftOut::Reconnect => Key::OtherLeftReconnect,
            })
        })
        .collect();
    (!names.is_empty()).then(|| say_with(Key::OtherLeftOut, &[("names", &names.join(", "))]))
}

/// Why a profile was not read.
fn why_profile(error: ProfileReadError) -> &'static str {
    say(match error {
        ProfileReadError::Unreadable => Key::OtherWhyProfileUnreadable,
        ProfileReadError::TooLarge => Key::OtherWhyProfileLarge,
        ProfileReadError::NotProfile => Key::OtherWhyProfileNone,
    })
}

/// Why clips were not brought.
fn why_clips(error: ClipImportError) -> &'static str {
    say(match error {
        ClipImportError::Unreadable => Key::OtherWhyFolder,
        ClipImportError::OwnFolder => Key::OtherWhyOwnFolder,
        ClipImportError::NoRecordingsFolder => Key::OtherWhyNoRecordings,
        ClipImportError::NoSpace => Key::OtherWhyNoSpace,
        ClipImportError::Cancelled => Key::OtherWhyCancelled,
        ClipImportError::ClipUnreadable => Key::OtherWhyClip,
        ClipImportError::NotWritten => Key::OtherWhyWrite,
    })
}

/// What an import of clips did.
fn clips_said(result: Result<ClipsBrought, ClipImportError>) -> Said {
    let brought = match result {
        Ok(brought) => brought,
        Err(error) => return Said::failed(why_clips(error)),
    };
    let mut parts = Vec::new();
    if let Some(stopped) = brought.stopped {
        parts.push(why_clips(stopped).to_owned());
    }
    let count = |key, count: usize| say_with(key, &[("count", &count.to_string())]);
    if brought.copied > 0 || (brought.stopped.is_none() && brought.failed == 0) {
        parts.push(count(Key::OtherMedalDone, brought.copied));
    }
    if brought.failed > 0 {
        parts.push(count(Key::OtherMedalFailed, brought.failed));
    }
    Said {
        text: parts.join(" "),
        failed: brought.failed > 0
            || brought
                .stopped
                .is_some_and(|why| why != ClipImportError::Cancelled),
    }
}

/// `done` of `all` bytes, in percent.
fn percent(done: u64, all: u64) -> u8 {
    let percent = u128::from(done) * 100 / u128::from(all.max(1));
    u8::try_from(percent.min(100)).unwrap_or(100)
}

impl SettingsView {
    /// Look at what other programs keep here, once per showing of the
    /// page.
    fn read_other_programs(&mut self, services: &UiServices, cx: &mut Context<'_, Self>) {
        if !matches!(self.other_programs.read, Read::NotAsked) {
            return;
        }
        self.other_programs.read = Read::Asked;
        let files = Arc::clone(&services.scenes.files);
        let other = services.other_programs.clone();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move {
                    Found {
                        collections: files.found(),
                        profiles: other.profiles.map_or_else(Vec::new, |all| all.found()),
                        clips: other.clips.and_then(|clips| clips.found()),
                    }
                })
                .await;
            this.update(cx, |view, cx| {
                view.other_programs.read = Read::Answered(found);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Begin what `stop` asked for. Returns `false` while something else
    /// runs.
    fn begin_other(&mut self, stop: Stop, cx: &mut Context<'_, Self>) -> bool {
        if self.other_programs.busy.is_some() {
            return false;
        }
        self.other_programs.busy = Some(Busy::On(stop));
        self.other_programs.question = None;
        self.other_programs.said = None;
        cx.notify();
        true
    }

    /// What ran ended, and `said` is how. A keyboard left on a button that
    /// goes away returns to the control everything began with.
    fn end_other(&mut self, said: Option<Said>, cx: &mut Context<'_, Self>) {
        self.other_programs.busy = None;
        if self.other_programs.question.is_none() {
            let from = self.other_programs.asked_from.take();
            let on_stop = self.visible_focus.is_some()
                && self.visible_focus == self.focus.existing(STOP_FOCUS, 0);
            if let (Some((name, index)), true) = (from, on_stop) {
                self.pending_focus = Some(self.focus.get(name, index, cx));
            }
        }
        self.other_programs.said = said;
        cx.notify();
    }

    /// Ask `question`, raised by `stop`; the focus goes to Cancel. Nothing
    /// is asked once the page was left.
    fn ask_other(&mut self, question: Question, stop: Stop, cx: &mut Context<'_, Self>) {
        if self.category != SettingsCategory::Advanced {
            return self.end_other(None, cx);
        }
        self.other_programs.question = Some(question);
        self.other_programs.asked_from = Some(stop);
        self.pending_focus = Some(self.focus.get(KEEP_FOCUS, 0, cx));
        self.end_other(None, cx);
    }

    /// Drop the question; nothing changes.
    fn keep_other(&mut self, cx: &mut Context<'_, Self>) {
        self.other_programs.question = None;
        if let Some((name, index)) = self.other_programs.asked_from.take() {
            self.pending_focus = Some(self.focus.get(name, index, cx));
        }
        cx.notify();
    }

    /// Add the collection `found`, as Import collection does.
    fn import_found(&mut self, index: u64, found: &FoundCollection, cx: &mut Context<'_, Self>) {
        let services = cx.global::<UiServices>();
        let files = Arc::clone(&services.scenes.files);
        let library = services.scenes.library().cloned();
        if !self.begin_other((COLLECTION_FOCUS, index), cx) {
            return;
        }
        let Some(library) = library else {
            return self.end_other(Some(Said::failed(say(Key::OtherNoLibrary))), cx);
        };
        let path = found.path.clone();
        let language = current();
        cx.spawn(async move |this, cx| {
            let added = cx
                .background_executor()
                .spawn(async move { add_from_file(&library, files.as_ref(), &path, language) })
                .await;
            this.update(cx, |view, cx| {
                let said = match added {
                    Ok(added) => {
                        import_report::show(added.lines, cx);
                        let mut text = say(Key::OtherCollectionAdded).to_owned();
                        if let Some(left) = added.left {
                            text.push(' ');
                            text.push_str(&left);
                        }
                        Said::done(text)
                    }
                    Err(why) => Said::failed(why),
                };
                view.end_other(Some(said), cx);
            })
            .ok();
        })
        .detach();
    }

    /// Compare the settings of `profile` with ours, and ask about them.
    fn compare_profile(&mut self, index: u64, profile: FoundProfile, cx: &mut Context<'_, Self>) {
        let services = cx.global::<UiServices>();
        let Some(profiles) = services.other_programs.profiles.clone() else {
            return;
        };
        let encoder = services.output_encoder.output_encoder();
        let stop = (PROFILE_FOCUS, index);
        if !self.begin_other(stop, cx) {
            return;
        }
        let name = short(&profile.name);
        cx.spawn(async move |this, cx| {
            let plan = cx
                .background_executor()
                .spawn(async move { profiles.plan(&profile, encoder.as_ref()) })
                .await;
            this.update(cx, |view, cx| match plan {
                Ok(plan) if plan.changes.is_empty() => {
                    let mut text = say(Key::OtherProfileSame).to_owned();
                    if let Some(left_out) = left_out_line(&plan.left_out) {
                        text.push(' ');
                        text.push_str(&left_out);
                    }
                    view.end_other(Some(Said::done(text)), cx);
                }
                Ok(plan) => view.ask_other(Question::Profile { name, plan }, stop, cx),
                Err(error) => view.end_other(Some(Said::failed(why_profile(error))), cx),
            })
            .ok();
        })
        .detach();
    }

    /// Change the settings the dry run showed.
    fn apply_profile(&mut self, plan: ProfilePlan, cx: &mut Context<'_, Self>) {
        let services = cx.global::<UiServices>();
        let Some(profiles) = services.other_programs.profiles.clone() else {
            return;
        };
        let encoder = services.output_encoder.output_encoder();
        if !self.begin_other((CONFIRM_FOCUS, 0), cx) {
            return;
        }
        // Confirm goes away with the question.
        if let Some((name, index)) = self.other_programs.asked_from.take() {
            self.pending_focus = Some(self.focus.get(name, index, cx));
        }
        cx.spawn(async move |this, cx| {
            let count = plan.changes.len();
            let applied = cx
                .background_executor()
                .spawn(async move { profiles.apply(&plan, encoder.as_ref()) })
                .await;
            this.update(cx, |view, cx| {
                let said = match applied {
                    Ok(()) => Said::done(say(Key::OtherProfileDone)),
                    Err(stopped) => Said::failed(say_with(
                        Key::OtherProfileFailed,
                        &[
                            ("saved", &stopped.saved.to_string()),
                            ("count", &count.to_string()),
                            ("reason", &service_words(&stopped.error.to_string())),
                        ],
                    )),
                };
                view.read_settings_again(cx);
                view.end_other(Some(said), cx);
            })
            .ok();
        })
        .detach();
    }

    /// Settings were saved from outside their pages: each page that keeps
    /// a copy reads them again, so that none writes an old one back.
    fn read_settings_again(&mut self, cx: &mut Context<'_, Self>) {
        self.canvases = video::CanvasSection::default();
        self.encoder = output_encoder::EncoderSection::default();
        self.recording_choices_changed(cx);
        self.delay.leave();
        delay::note_saved(cx);
    }

    /// Ask for the folder of the clips, then look at it.
    fn pick_clips(&mut self, cx: &mut Context<'_, Self>) {
        if !self.begin_other((PICK_FOCUS, 0), cx) {
            return;
        }
        let picked = pick_path(OpenRequest::folder(say(Key::OtherMedalPick)), cx);
        cx.spawn(async move |this, cx| {
            let picked = picked.await;
            this.update(cx, |view, cx| match picked {
                Picked::Chosen(folder) => view.look_at_clips(folder, (PICK_FOCUS, 0), cx),
                Picked::Cancelled => view.end_other(None, cx),
                Picked::Failed => {
                    view.end_other(Some(Said::failed(say(Key::OtherNoDialog))), cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Count the clips of `folder`, and ask about them.
    fn look_at_clips(&mut self, folder: PathBuf, stop: Stop, cx: &mut Context<'_, Self>) {
        let Some(clips) = cx.global::<UiServices>().other_programs.clips.clone() else {
            return self.end_other(None, cx);
        };
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move { clips.look(&folder) })
                .await;
            this.update(cx, |view, cx| match found {
                Ok(found) if found.count > 0 => view.ask_other(Question::Clips(found), stop, cx),
                Ok(found) => {
                    let key = if found.already > 0 {
                        Key::OtherMedalNoNew
                    } else {
                        Key::OtherMedalNone
                    };
                    view.end_other(Some(Said::done(say(key))), cx);
                }
                Err(error) => view.end_other(Some(Said::failed(why_clips(error))), cx),
            })
            .ok();
        })
        .detach();
    }

    /// Copy the clips of `folder`.
    fn copy_clips(&mut self, folder: PathBuf, cx: &mut Context<'_, Self>) {
        let Some(clips) = cx.global::<UiServices>().other_programs.clips.clone() else {
            return;
        };
        if self.other_programs.busy.is_some() {
            return;
        }
        let (canceller, cancel) = cancellation_pair();
        let shown = Arc::new(AtomicU8::new(0));
        self.other_programs.busy = Some(Busy::Copying {
            percent: Arc::clone(&shown),
            canceller: Some(canceller),
        });
        self.other_programs.question = None;
        self.other_programs.said = None;
        self.pending_focus = Some(self.focus.get(STOP_FOCUS, 0, cx));
        Self::watch_copy(Arc::clone(&shown), cx);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let brought = cx
                .background_executor()
                .spawn(async move {
                    clips.bring(
                        &folder,
                        &|done, all| shown.store(percent(done, all), Ordering::Relaxed),
                        &cancel,
                    )
                })
                .await;
            this.update(cx, |view, cx| {
                view.end_other(Some(clips_said(brought)), cx);
            })
            .ok();
        })
        .detach();
    }

    /// Draw the progress of the copy whose percent is `shown`, for as long
    /// as it runs.
    fn watch_copy(shown: Arc<AtomicU8>, cx: &mut Context<'_, Self>) {
        cx.spawn(async move |this, cx| {
            let mut drawn = 0;
            loop {
                cx.background_executor().timer(PROGRESS_POLL).await;
                let runs = this.update(cx, |view, cx| {
                    let now = shown.load(Ordering::Relaxed);
                    if now != drawn {
                        drawn = now;
                        cx.notify();
                    }
                    matches!(
                        &view.other_programs.busy,
                        Some(Busy::Copying { percent, .. }) if Arc::ptr_eq(percent, &shown)
                    )
                });
                if !runs.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    /// Stop the copy that runs.
    fn stop_copy(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(Busy::Copying { canceller, .. }) = &mut self.other_programs.busy {
            if let Some(canceller) = canceller.take() {
                canceller.cancel();
            }
            cx.notify();
        }
    }

    /// Do what the question asked.
    fn confirm_other(&mut self, cx: &mut Context<'_, Self>) {
        match self.other_programs.question.take() {
            Some(Question::Profile { plan, .. }) => self.apply_profile(plan, cx),
            Some(Question::Clips(found)) => self.copy_clips(found.folder, cx),
            None => {}
        }
    }

    /// The panel, when this build brings anything from other programs.
    pub(super) fn other_programs_panel(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Option<AnyElement> {
        let services = cx.try_global::<UiServices>()?.clone();
        let offered = &services.other_programs;
        if offered.profiles.is_none() && offered.clips.is_none() {
            return None;
        }
        self.read_other_programs(&services, cx);
        let mut panel = settings_panel(palette)
            .child(section_title(say(Key::OtherTitle), None, palette))
            .child(note(say(Key::OtherIntro), palette));
        if let Read::Answered(found) = &self.other_programs.read {
            let found = found.clone();
            let free = self.other_programs.busy.is_none() && self.other_programs.question.is_none();
            panel = panel.children(self.found_rows(&found, free, palette, cx));
            if import_report::has_last(cx) {
                let again = self.other_button(
                    (REPORT_FOCUS, 0),
                    say(Key::ImportReportAgain),
                    ButtonKind::Quiet,
                    free,
                    palette,
                    cx,
                    |_, cx| import_report::show_last(cx),
                );
                panel = panel.child(div().flex().child(again));
            }
            if services.other_programs.clips.is_some() {
                panel = panel.child(self.medal_row(found.clips, free, palette, cx));
            }
        } else {
            panel = panel.child(note(say(Key::OtherLooking), palette));
        }
        if let Some(question) = self.other_programs.question.clone() {
            panel = panel.child(self.other_question(&question, palette, cx));
        }
        if let Some(said) = &self.other_programs.said {
            panel = panel.child(if said.failed {
                error_note("other-said", said.text.clone(), palette).into_any_element()
            } else {
                div()
                    .id("other-said")
                    .role(Role::Status)
                    .child(said.text.clone())
                    .into_any_element()
            });
        }
        Some(panel.into_any_element())
    }

    /// A row for each collection and each profile found.
    fn found_rows(
        &mut self,
        found: &Found,
        free: bool,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Vec<AnyElement> {
        let mut rows = Vec::new();
        for (index, collection) in (0..).zip(found.collections.iter().take(MOST_LISTED)) {
            let stop = (COLLECTION_FOCUS, index);
            let of = collection.clone();
            let label = self.other_label(stop, Key::OtherImport, Key::OtherImporting);
            let import =
                self.other_button(stop, label, ButtonKind::Secondary, free, palette, cx, {
                    move |view, cx| view.import_found(index, &of, cx)
                });
            let name = collection.path.file_stem().unwrap_or_default();
            let about = [("program", collection.program.name())];
            rows.push(
                row(
                    short(&name.to_string_lossy()),
                    say_with(Key::OtherCollectionAbout, &about),
                    Some(import),
                    palette,
                )
                .into_any_element(),
            );
        }
        let more = found.collections.len().saturating_sub(MOST_LISTED);
        if more > 0 {
            let count = [("count", more.to_string())];
            let count = count
                .each_ref()
                .map(|(name, count)| (*name, count.as_str()));
            rows.push(note(say_with(Key::OtherMore, &count), palette).into_any_element());
        }
        for (index, profile) in (0..).zip(&found.profiles) {
            let stop = (PROFILE_FOCUS, index);
            let of = profile.clone();
            let label = self.other_label(stop, Key::OtherSee, Key::OtherReading);
            let see = self.other_button(stop, label, ButtonKind::Secondary, free, palette, cx, {
                move |view, cx| view.compare_profile(index, of.clone(), cx)
            });
            rows.push(
                row(
                    short(&profile.name),
                    say(Key::OtherProfileAbout),
                    Some(see),
                    palette,
                )
                .into_any_element(),
            );
        }
        if rows.is_empty() {
            rows.push(note(say(Key::OtherNothing), palette).into_any_element());
        }
        rows
    }

    /// The row of Medal's clips: its buttons, or the copy that runs.
    fn medal_row(
        &mut self,
        folder: Option<PathBuf>,
        free: bool,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let copying = match &self.other_programs.busy {
            Some(Busy::Copying { percent, canceller }) => {
                Some((percent.load(Ordering::Relaxed), canceller.is_some()))
            }
            _ => None,
        };
        let about = match (copying, &folder) {
            (Some((percent, _)), _) => {
                say_with(Key::OtherMedalCopying, &[("percent", &percent.to_string())])
            }
            (None, Some(_)) => say(Key::OtherMedalFound).to_owned(),
            (None, None) => say(Key::OtherMedalChoose).to_owned(),
        };
        let mut controls = div().flex().flex_wrap().gap(px(spacing::S));
        if let Some((_, stoppable)) = copying {
            controls = controls.child(self.other_button(
                (STOP_FOCUS, 0),
                say(Key::OtherCancel),
                ButtonKind::Secondary,
                stoppable,
                palette,
                cx,
                Self::stop_copy,
            ));
        } else {
            if let Some(folder) = folder {
                let stop = (LOOK_FOCUS, 0);
                let label = self.other_label(stop, Key::OtherMedalLook, Key::OtherReading);
                controls = controls.child(self.other_button(
                    stop,
                    label,
                    ButtonKind::Secondary,
                    free,
                    palette,
                    cx,
                    move |view, cx| {
                        if view.begin_other(stop, cx) {
                            view.look_at_clips(folder.clone(), stop, cx);
                        }
                    },
                ));
            }
            let stop = (PICK_FOCUS, 0);
            let label = self.other_label(stop, Key::OtherMedalPick, Key::OtherReading);
            controls = controls.child(self.other_button(
                stop,
                label,
                ButtonKind::Secondary,
                free,
                palette,
                cx,
                Self::pick_clips,
            ));
        }
        row(
            say(Key::OtherMedal),
            about,
            Some(controls.into_any_element()),
            palette,
        )
        .into_any_element()
    }

    /// The label of `stop`: `busy` while what it asked for runs.
    fn other_label(&self, stop: Stop, idle: Key, busy: Key) -> &'static str {
        match &self.other_programs.busy {
            Some(Busy::On(on)) if *on == stop => say(busy),
            _ => say(idle),
        }
    }

    /// A button of the section, focusable, clicking `on_click` when
    /// enabled.
    #[allow(clippy::too_many_arguments)] // one place draws them all
    fn other_button(
        &mut self,
        (name, index): Stop,
        label: &'static str,
        kind: ButtonKind,
        enabled: bool,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
        on_click: impl Fn(&mut Self, &mut Context<'_, Self>) + 'static,
    ) -> AnyElement {
        let focus = self.focus.get(name, index, cx);
        let id = SharedString::from(format!("{name}-{index}"));
        let control = self.focusable(
            button(id.clone(), label, kind, !enabled, palette)
                .debug_selector(move || id.to_string()),
            &focus,
            radius::MD,
            palette,
        );
        if enabled {
            control
                .on_click(cx.listener(move |view, _, _, cx| on_click(view, cx)))
                .into_any_element()
        } else {
            control.into_any_element()
        }
    }

    /// The question, with what it would do above it.
    fn other_question(
        &mut self,
        question: &Question,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let (lines, asked, confirm) = question_text(question);
        let keep = self.other_button(
            (KEEP_FOCUS, 0),
            say(Key::OtherCancel),
            ButtonKind::Quiet,
            true,
            palette,
            cx,
            Self::keep_other,
        );
        let confirm = self.other_button(
            (CONFIRM_FOCUS, 0),
            say(confirm),
            ButtonKind::Primary,
            self.other_programs.busy.is_none(),
            palette,
            cx,
            Self::confirm_other,
        );
        div()
            .id("other-question")
            .flex()
            .flex_col()
            .gap(px(spacing::M))
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                    cx.stop_propagation();
                    view.keep_other(cx);
                }
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(spacing::XS))
                    .children(lines.into_iter().map(|line| div().child(line))),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(spacing::M))
                    .child(
                        div()
                            .id("other-asked")
                            .debug_selector(|| "other-asked".to_owned())
                            .role(Role::Alert)
                            .flex_1()
                            .min_w_0()
                            .child(asked),
                    )
                    .child(keep)
                    .child(confirm),
            )
            .into_any_element()
    }
}

/// The lines above `question`, its sentence and the label of its button.
fn question_text(question: &Question) -> (Vec<String>, String, Key) {
    match question {
        Question::Profile { name, plan } => {
            let mut lines: Vec<String> = plan.changes.iter().map(change_line).collect();
            lines.extend(left_out_line(&plan.left_out));
            let asked = say_with(Key::OtherProfileQuestion, &[("name", name)]);
            (lines, asked, Key::OtherApply)
        }
        Question::Clips(found) => {
            let mut lines = Vec::new();
            if found.already > 0 {
                let count = found.already.to_string();
                lines.push(say_with(Key::OtherMedalAlready, &[("count", &count)]));
            }
            if found.more {
                lines.push(say(Key::OtherMedalMore).to_owned());
            }
            let key = if found.count == 1 {
                Key::OtherMedalQuestionOne
            } else {
                Key::OtherMedalQuestion
            };
            let size = plain_bytes(found.bytes);
            let values = [("count", &*found.count.to_string()), ("size", &size)];
            (lines, say_with(key, &values), Key::OtherMedalCopy)
        }
    }
}

#[cfg(test)]
#[path = "other_programs_tests.rs"]
pub(super) mod tests;

//! A media playlist's and an audio file's settings in their item's menu
//! (ADR-0274).
//!
//! A playlist's menu adds videos through the system dialog, lists its
//! files (choosing one plays it), and has Play or Pause, Previous and
//! Next, what happens at the end, the order and what happens when its
//! scene is shown again; the file playing, read from the playlist board,
//! comes first. Next, Previous and choosing a file cue a position of the
//! play order, so the preview and the program canvas both follow. An
//! audio file's menu chooses its file and has its two switches. Each
//! entry is one undo step through the scene service.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use gpui::Context;
use openrecord_application::services::scene::playlists::NowPlaying;
use openrecord_domain::ids::{SceneItemId, SourceId};
use openrecord_domain::scene::ItemContent;
use openrecord_domain::source::{AudioFile, MediaPlaylist, PlaylistOrder, SourceKind};

use super::menus::{entry, entry_unless, hinted, Command, MenuLine};
use super::{Pane, ScenesRail};
use crate::native::file_dialog::{pick_path, pick_paths, OpenRequest, Picked};

/// Most files the menu lists; the others play through Next.
const LISTED: usize = 30;

/// A change to a media playlist.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PlaylistEdit {
    /// Pause the playlist, or play it again.
    Paused(bool),
    /// Start the list again after its last file, or stop there.
    Looping(bool),
    /// Play each pass in a shuffled order, or in the list's order.
    Shuffled(bool),
    /// Start from the first position when shown, or go on.
    Restart(bool),
    /// Play the next position.
    Next,
    /// Play the position before.
    Previous,
    /// Play the file at this index of the list.
    Play(usize),
    /// Remove the file playing from the list.
    RemovePlaying,
    /// Move the file playing one place earlier in the list.
    PlayingEarlier,
    /// Move the file playing one place later in the list.
    PlayingLater,
}

/// A change to an audio file source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AudioFileEdit {
    /// Start again at the end, or go silent.
    Looping(bool),
    /// Play from the start when its scene is shown, or play on.
    Restart(bool),
}

/// The last component of `path`.
fn file_name(path: &str) -> String {
    Path::new(path).file_name().map_or_else(
        || path.to_owned(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// The settings lines of the media playlist `source`.
pub(super) fn playlist_lines(source: SourceId, playlist: &MediaPlaylist) -> Vec<MenuLine> {
    let command = |edit| Command::Playlist(source, edit);
    let empty = playlist.is_empty().then(|| "Add videos first".to_owned());
    let mut lines = vec![
        entry("Add videos…", &[], Command::AddPlaylistVideos(source)),
        hinted(
            entry_unless(
                if playlist.paused { "Play" } else { "Pause" },
                &[],
                command(PlaylistEdit::Paused(!playlist.paused)),
                empty.clone(),
            ),
            Some(if playlist.paused { "Paused" } else { "Playing" }),
        ),
        entry_unless(
            "Previous",
            &[],
            command(PlaylistEdit::Previous),
            empty.clone(),
        ),
        entry_unless("Next", &[], command(PlaylistEdit::Next), empty.clone()),
        hinted(
            entry(
                "At the end",
                &[],
                command(PlaylistEdit::Looping(!playlist.looping)),
            ),
            Some(if playlist.looping { "Loop" } else { "Stop" }),
        ),
        hinted(
            entry(
                "Order",
                &[],
                command(PlaylistEdit::Shuffled(
                    playlist.order == PlaylistOrder::InOrder,
                )),
            ),
            Some(match playlist.order {
                PlaylistOrder::InOrder => "In order",
                PlaylistOrder::Shuffled { .. } => "Shuffled",
            }),
        ),
        hinted(
            entry(
                "When shown",
                &[],
                command(PlaylistEdit::Restart(!playlist.restart_on_activate)),
            ),
            Some(if playlist.restart_on_activate {
                "Restart"
            } else {
                "Resume"
            }),
        ),
    ];
    if playlist.is_empty() {
        lines.push(MenuLine::Caption("No video chosen.".to_owned()));
        return lines;
    }
    lines.push(MenuLine::Section("Videos"));
    lines.extend(
        playlist
            .files
            .iter()
            .take(LISTED)
            .enumerate()
            .map(|(index, file)| {
                entry(
                    format!("{}. {}", index + 1, file_name(file)),
                    &[],
                    command(PlaylistEdit::Play(index)),
                )
            }),
    );
    if playlist.len() > LISTED {
        lines.push(MenuLine::Caption(format!(
            "And {} more.",
            playlist.len() - LISTED
        )));
    }
    let alone = (playlist.len() < 2).then(|| "The list has one video".to_owned());
    lines.push(MenuLine::Separator);
    lines.push(entry_unless(
        "Move the video playing earlier",
        &[],
        command(PlaylistEdit::PlayingEarlier),
        alone.clone(),
    ));
    lines.push(entry_unless(
        "Move the video playing later",
        &[],
        command(PlaylistEdit::PlayingLater),
        alone,
    ));
    lines.push(entry(
        "Remove the video playing",
        &[],
        command(PlaylistEdit::RemovePlaying),
    ));
    lines
}

/// What the playlist plays, for the top of its menu.
pub(super) fn playing_caption(playlist: &MediaPlaylist, playing: Option<NowPlaying>) -> String {
    match playing.and_then(|playing| {
        let file = playlist.files.get(playing.item)?;
        Some((playing.item, file))
    }) {
        Some((item, file)) => format!(
            "Playing {} of {}: {}",
            item + 1,
            playlist.len(),
            file_name(file)
        ),
        None if playlist.is_empty() => "No video chosen.".to_owned(),
        None => "Not playing: the playlist plays while its scene is shown.".to_owned(),
    }
}

/// `kind` with `edit` applied, if it is a media playlist and `edit`
/// changes it. `playing` is what plays now; `seed` draws a new shuffled
/// order.
pub(super) fn edited_playlist(
    kind: &SourceKind,
    edit: PlaylistEdit,
    playing: Option<NowPlaying>,
    seed: u64,
) -> Option<SourceKind> {
    let SourceKind::MediaPlaylist(playlist) = kind else {
        return None;
    };
    let at = playing.map_or(playlist.cue.position, |playing| playing.position);
    let item = playing.map(|playing| playing.item);
    let mut edited = playlist.clone();
    match edit {
        PlaylistEdit::Paused(paused) => edited.paused = paused,
        PlaylistEdit::Looping(looping) => edited.looping = looping,
        PlaylistEdit::Shuffled(true) => edited.order = PlaylistOrder::Shuffled { seed },
        PlaylistEdit::Shuffled(false) => edited.order = PlaylistOrder::InOrder,
        PlaylistEdit::Restart(restart) => edited.restart_on_activate = restart,
        PlaylistEdit::Next => edited.cue = playlist.next_cue(at)?,
        PlaylistEdit::Previous => edited.cue = playlist.previous_cue(at)?,
        PlaylistEdit::Play(index) => edited.cue = playlist.cue_item(at, index)?,
        PlaylistEdit::RemovePlaying => edited = playlist.without_file(item?)?,
        PlaylistEdit::PlayingEarlier => edited = playlist.with_file_moved(item?, true)?,
        PlaylistEdit::PlayingLater => edited = playlist.with_file_moved(item?, false)?,
    }
    (edited != *playlist).then_some(SourceKind::MediaPlaylist(edited))
}

/// `kind` with the files the dialog gave added, if it is a media
/// playlist. Why not, for the user, when a path is not UTF-8.
pub(super) fn with_playlist_videos(
    kind: &SourceKind,
    paths: Vec<PathBuf>,
) -> Result<Option<SourceKind>, String> {
    let SourceKind::MediaPlaylist(playlist) = kind else {
        return Ok(None);
    };
    let files = paths
        .into_iter()
        .map(|path| path.into_os_string().into_string())
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| "A file's path cannot be used.".to_owned())?;
    match playlist.with_files_added(files) {
        Some(edited) => Ok(Some(SourceKind::MediaPlaylist(edited))),
        None if !playlist.is_empty() => {
            Err("The playlist already lists as many videos as it can.".to_owned())
        }
        None => Ok(None),
    }
}

/// The settings lines of the audio file `source`.
pub(super) fn audio_file_lines(source: SourceId, audio: &AudioFile) -> Vec<MenuLine> {
    let command = |edit| Command::AudioFile(source, edit);
    let caption = audio
        .file
        .as_deref()
        .map_or_else(|| "No audio file chosen.".to_owned(), file_name);
    vec![
        MenuLine::Caption(caption),
        MenuLine::Caption(
            "Heard through the mixer while its scene is shown. WAV files.".to_owned(),
        ),
        entry("Choose audio file…", &[], Command::ChooseAudioFile(source)),
        hinted(
            entry(
                "At the end",
                &[],
                command(AudioFileEdit::Looping(!audio.looping)),
            ),
            Some(if audio.looping { "Loop" } else { "Stop" }),
        ),
        hinted(
            entry(
                "When shown",
                &[],
                command(AudioFileEdit::Restart(!audio.restart_on_activate)),
            ),
            Some(if audio.restart_on_activate {
                "Restart"
            } else {
                "Play on"
            }),
        ),
    ]
}

/// `kind` with `edit` applied, if it is an audio file and `edit` changes
/// it.
pub(super) fn edited_audio_file(kind: &SourceKind, edit: AudioFileEdit) -> Option<SourceKind> {
    let SourceKind::AudioFile(audio) = kind else {
        return None;
    };
    let mut edited = audio.clone();
    match edit {
        AudioFileEdit::Looping(looping) => edited.looping = looping,
        AudioFileEdit::Restart(restart) => edited.restart_on_activate = restart,
    }
    (edited != *audio).then_some(SourceKind::AudioFile(edited))
}

/// `kind` playing the file the dialog gave, if it is an audio file. Why
/// not, for the user, when the path is not UTF-8.
pub(super) fn with_audio_file(
    kind: &SourceKind,
    path: PathBuf,
) -> Result<Option<SourceKind>, String> {
    let SourceKind::AudioFile(audio) = kind else {
        return Ok(None);
    };
    let file = path
        .into_os_string()
        .into_string()
        .map_err(|_| "This file's path cannot be used.".to_owned())?;
    Ok(Some(SourceKind::AudioFile(AudioFile {
        file: Some(file),
        ..audio.clone()
    })))
}

/// A seed for a new shuffled order: the clock's nanoseconds.
fn new_seed() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            since.as_secs().rotate_left(32) ^ u64::from(since.subsec_nanos())
        })
}

impl ScenesRail {
    /// What the playlist the item `item` shows plays, as the first line of
    /// its menu.
    pub(super) fn playing_lines(&self, item: SceneItemId) -> Vec<MenuLine> {
        let Some(scene) = self.active_scene() else {
            return Vec::new();
        };
        let Some(&ItemContent::Source(source)) = scene.item(item).map(|found| &found.content)
        else {
            return Vec::new();
        };
        let Some(SourceKind::MediaPlaylist(playlist)) =
            self.snapshot.source(source).map(|found| &found.kind)
        else {
            return Vec::new();
        };
        let playing = self.service().playlists().now_playing(source);
        vec![
            MenuLine::Caption(playing_caption(playlist, playing)),
            MenuLine::Separator,
        ]
    }

    /// Change a media playlist, from what it plays now.
    pub(super) fn edit_playlist(
        &mut self,
        source: SourceId,
        edit: PlaylistEdit,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(now) = self.snapshot.source(source).map(|found| found.kind.clone()) else {
            return;
        };
        let playing = self.service().playlists().now_playing(source);
        if let Some(kind) = edited_playlist(&now, edit, playing, new_seed()) {
            self.pane = Pane::Sources;
            let result = self.service().set_source_kind(source, kind, None);
            self.apply(result, cx);
        }
    }

    /// Ask for videos to add to a media playlist.
    pub(super) fn add_playlist_videos(&mut self, source: SourceId, cx: &mut Context<'_, Self>) {
        self.pane = Pane::Sources;
        let picked = pick_paths(OpenRequest::files("Add"), cx);
        cx.spawn(async move |this, cx| {
            let paths = match picked.await {
                Picked::Chosen(paths) => paths,
                Picked::Cancelled => return,
                Picked::Failed => {
                    this.update(cx, |rail, cx| {
                        rail.notice =
                            Some((Pane::Sources, "The system file dialog did not open.".into()));
                        cx.notify();
                    })
                    .ok();
                    return;
                }
            };
            this.update(cx, |rail, cx| {
                let Some(now) = rail.snapshot.source(source).map(|found| found.kind.clone()) else {
                    return;
                };
                match with_playlist_videos(&now, paths) {
                    Ok(Some(kind)) => {
                        let result = rail.service().set_source_kind(source, kind, None);
                        rail.apply(result, cx);
                    }
                    Ok(None) => {}
                    Err(reason) => {
                        rail.notice = Some((Pane::Sources, reason.into()));
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Change one setting of an audio file source.
    pub(super) fn edit_audio_file(
        &mut self,
        source: SourceId,
        edit: AudioFileEdit,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(now) = self.snapshot.source(source).map(|found| found.kind.clone()) else {
            return;
        };
        if let Some(kind) = edited_audio_file(&now, edit) {
            self.pane = Pane::Sources;
            let result = self.service().set_source_kind(source, kind, None);
            self.apply(result, cx);
        }
    }

    /// Ask for the file of an audio file source.
    pub(super) fn choose_audio_file(&mut self, source: SourceId, cx: &mut Context<'_, Self>) {
        self.pane = Pane::Sources;
        let picked = pick_path(OpenRequest::file("Choose"), cx);
        cx.spawn(async move |this, cx| {
            let path = match picked.await {
                Picked::Chosen(path) => path,
                Picked::Cancelled => return,
                Picked::Failed => {
                    this.update(cx, |rail, cx| {
                        rail.notice =
                            Some((Pane::Sources, "The system file dialog did not open.".into()));
                        cx.notify();
                    })
                    .ok();
                    return;
                }
            };
            this.update(cx, |rail, cx| {
                let Some(now) = rail.snapshot.source(source).map(|found| found.kind.clone()) else {
                    return;
                };
                match with_audio_file(&now, path) {
                    Ok(Some(kind)) => {
                        let result = rail.service().set_source_kind(source, kind, None);
                        rail.apply(result, cx);
                    }
                    Ok(None) => {}
                    Err(reason) => {
                        rail.notice = Some((Pane::Sources, reason.into()));
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }
}

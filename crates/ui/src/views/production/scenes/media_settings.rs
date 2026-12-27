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
use crate::locale::{current, fill, text, Key};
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

/// The settings lines of the media playlist `source`, in the language of
/// the moment.
pub(super) fn playlist_lines(source: SourceId, playlist: &MediaPlaylist) -> Vec<MenuLine> {
    let language = current();
    let say = |key| text(key, language);
    let command = |edit| Command::Playlist(source, edit);
    let empty = playlist
        .is_empty()
        .then(|| say(Key::MediaAddVideosFirst).to_owned());
    let mut lines = vec![
        entry(
            say(Key::MediaAddVideos),
            &[],
            Command::AddPlaylistVideos(source),
        ),
        hinted(
            entry_unless(
                say(if playlist.paused {
                    Key::MediaPlay
                } else {
                    Key::MediaPause
                }),
                &[],
                command(PlaylistEdit::Paused(!playlist.paused)),
                empty.clone(),
            ),
            Some(say(if playlist.paused {
                Key::MediaPaused
            } else {
                Key::MediaPlaying
            })),
        ),
        entry_unless(
            say(Key::MediaPrevious),
            &[],
            command(PlaylistEdit::Previous),
            empty.clone(),
        ),
        entry_unless(
            say(Key::MediaNext),
            &[],
            command(PlaylistEdit::Next),
            empty.clone(),
        ),
        hinted(
            entry(
                say(Key::SlideshowAtTheEnd),
                &[],
                command(PlaylistEdit::Looping(!playlist.looping)),
            ),
            Some(say(if playlist.looping {
                Key::SlideshowLoop
            } else {
                Key::SlideshowStop
            })),
        ),
        hinted(
            entry(
                say(Key::MediaOrder),
                &[],
                command(PlaylistEdit::Shuffled(
                    playlist.order == PlaylistOrder::InOrder,
                )),
            ),
            Some(say(match playlist.order {
                PlaylistOrder::InOrder => Key::MediaInOrder,
                PlaylistOrder::Shuffled { .. } => Key::MediaShuffled,
            })),
        ),
        hinted(
            entry(
                say(Key::MediaWhenShown),
                &[],
                command(PlaylistEdit::Restart(!playlist.restart_on_activate)),
            ),
            Some(say(if playlist.restart_on_activate {
                Key::MediaRestart
            } else {
                Key::MediaResume
            })),
        ),
    ];
    if playlist.is_empty() {
        lines.push(MenuLine::Caption(say(Key::MediaNoVideo).to_owned()));
        return lines;
    }
    lines.extend(video_lines(source, playlist));
    lines
}

/// The videos of the media playlist `source`, and what is done to the one
/// playing.
fn video_lines(source: SourceId, playlist: &MediaPlaylist) -> Vec<MenuLine> {
    let language = current();
    let say = |key| text(key, language);
    let command = |edit| Command::Playlist(source, edit);
    let mut lines = vec![MenuLine::Section(say(Key::MediaVideos))];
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
        lines.push(MenuLine::Caption(fill(
            Key::MediaMoreVideos,
            language,
            &[("count", &(playlist.len() - LISTED).to_string())],
        )));
    }
    let alone = (playlist.len() < 2).then(|| say(Key::MediaOneVideo).to_owned());
    lines.push(MenuLine::Separator);
    lines.push(entry_unless(
        say(Key::MediaPlayingEarlier),
        &[],
        command(PlaylistEdit::PlayingEarlier),
        alone.clone(),
    ));
    lines.push(entry_unless(
        say(Key::MediaPlayingLater),
        &[],
        command(PlaylistEdit::PlayingLater),
        alone,
    ));
    lines.push(entry(
        say(Key::MediaRemovePlaying),
        &[],
        command(PlaylistEdit::RemovePlaying),
    ));
    lines
}

/// What the playlist plays, for the top of its menu, in the language of
/// the moment.
pub(super) fn playing_caption(playlist: &MediaPlaylist, playing: Option<NowPlaying>) -> String {
    let language = current();
    match playing.and_then(|playing| {
        let file = playlist.files.get(playing.item)?;
        Some((playing.item, file))
    }) {
        Some((item, file)) => fill(
            Key::MediaPlayingFile,
            language,
            &[
                ("number", &(item + 1).to_string()),
                ("count", &playlist.len().to_string()),
                ("name", &file_name(file)),
            ],
        ),
        None if playlist.is_empty() => text(Key::MediaNoVideo, language).to_owned(),
        None => text(Key::MediaNotPlaying, language).to_owned(),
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
        .map_err(|_| text(Key::MediaVideoBadPath, current()).to_owned())?;
    match playlist.with_files_added(files) {
        Some(edited) => Ok(Some(SourceKind::MediaPlaylist(edited))),
        None if !playlist.is_empty() => Err(text(Key::MediaPlaylistFull, current()).to_owned()),
        None => Ok(None),
    }
}

/// The settings lines of the audio file `source`, in the language of the
/// moment.
pub(super) fn audio_file_lines(source: SourceId, audio: &AudioFile) -> Vec<MenuLine> {
    let language = current();
    let say = |key| text(key, language);
    let command = |edit| Command::AudioFile(source, edit);
    let caption = audio
        .file
        .as_deref()
        .map_or_else(|| say(Key::MediaNoAudio).to_owned(), file_name);
    vec![
        MenuLine::Caption(caption),
        MenuLine::Caption(say(Key::MediaAudioHeard).to_owned()),
        entry(
            say(Key::MediaChooseAudio),
            &[],
            Command::ChooseAudioFile(source),
        ),
        hinted(
            entry(
                say(Key::SlideshowAtTheEnd),
                &[],
                command(AudioFileEdit::Looping(!audio.looping)),
            ),
            Some(say(if audio.looping {
                Key::SlideshowLoop
            } else {
                Key::SlideshowStop
            })),
        ),
        hinted(
            entry(
                say(Key::MediaWhenShown),
                &[],
                command(AudioFileEdit::Restart(!audio.restart_on_activate)),
            ),
            Some(say(if audio.restart_on_activate {
                Key::MediaRestart
            } else {
                Key::MediaPlayOn
            })),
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
        .map_err(|_| text(Key::SlideshowBadPath, current()).to_owned())?;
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
        let picked = pick_paths(OpenRequest::files(text(Key::MediaAddPrompt, current())), cx);
        let opened = self.collection.opened;
        cx.spawn(async move |this, cx| {
            let paths = match picked.await {
                Picked::Chosen(paths) => paths,
                Picked::Cancelled => return,
                Picked::Failed => {
                    this.update(cx, |rail, cx| {
                        rail.notice = Some((
                            Pane::Sources,
                            text(Key::SlideshowNoDialog, current()).into(),
                        ));
                        cx.notify();
                    })
                    .ok();
                    return;
                }
            };
            this.update(cx, |rail, cx| {
                if !rail.still_edits(opened) {
                    return;
                }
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
        let picked = pick_path(
            OpenRequest::file(text(Key::SlideshowChoosePrompt, current())),
            cx,
        );
        let opened = self.collection.opened;
        cx.spawn(async move |this, cx| {
            let path = match picked.await {
                Picked::Chosen(path) => path,
                Picked::Cancelled => return,
                Picked::Failed => {
                    this.update(cx, |rail, cx| {
                        rail.notice = Some((
                            Pane::Sources,
                            text(Key::SlideshowNoDialog, current()).into(),
                        ));
                        cx.notify();
                    })
                    .ok();
                    return;
                }
            };
            this.update(cx, |rail, cx| {
                if !rail.still_edits(opened) {
                    return;
                }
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

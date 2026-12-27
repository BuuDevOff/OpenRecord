//! A video file source's settings in its item's menu (ADR-0193): its
//! file, chosen in the system dialog, then Play or Pause, what happens
//! at the end and when its scene is shown again, each an entry that shows
//! the setting in use and moves to the next one.

use std::path::{Path, PathBuf};

use gpui::Context;
use openrecord_domain::ids::SourceId;
use openrecord_domain::source::{SourceKind, VideoFile};

use super::menus::{entry, hinted, Command, MenuLine};
use super::{Pane, ScenesRail};
use crate::locale::{say, Key};
use crate::native::file_dialog::{pick_path, OpenRequest, Picked};

/// A change to one setting of a video file source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum VideoFileEdit {
    /// Pause the video, or play it again.
    Paused(bool),
    /// Start again at the end, or keep the last picture.
    Looping(bool),
    /// Start from the beginning when its scene is shown, or go on.
    Restart(bool),
}

/// The settings lines of the video file `source`, in the language of the
/// moment.
pub(super) fn video_file_lines(source: SourceId, video: &VideoFile) -> Vec<MenuLine> {
    let command = |edit| Command::VideoFile(source, edit);
    let caption = video
        .file
        .as_deref()
        .and_then(|file| Path::new(file).file_name())
        .map_or_else(
            || say(Key::MediaNoVideo).to_owned(),
            |name| name.to_string_lossy().into_owned(),
        );
    vec![
        MenuLine::Caption(caption),
        entry(
            say(Key::RailChooseVideo),
            &[],
            Command::ChooseVideoFile(source),
        ),
        hinted(
            entry(
                if video.paused {
                    say(Key::MediaPlay)
                } else {
                    say(Key::MediaPause)
                },
                &[],
                command(VideoFileEdit::Paused(!video.paused)),
            ),
            Some(if video.paused {
                say(Key::MediaPaused)
            } else {
                say(Key::MediaPlaying)
            }),
        ),
        hinted(
            entry(
                say(Key::SlideshowAtTheEnd),
                &[],
                command(VideoFileEdit::Looping(!video.looping)),
            ),
            Some(if video.looping {
                say(Key::SlideshowLoop)
            } else {
                say(Key::SlideshowStop)
            }),
        ),
        hinted(
            entry(
                say(Key::MediaWhenShown),
                &[],
                command(VideoFileEdit::Restart(!video.restart_on_activate)),
            ),
            Some(if video.restart_on_activate {
                say(Key::MediaRestart)
            } else {
                say(Key::MediaResume)
            }),
        ),
    ]
}

/// `kind` with `edit` applied, if it is a video file and `edit` changes
/// it.
pub(super) fn edited_video_file(kind: &SourceKind, edit: VideoFileEdit) -> Option<SourceKind> {
    let SourceKind::VideoFile(video) = kind else {
        return None;
    };
    let mut edited = video.clone();
    match edit {
        VideoFileEdit::Paused(paused) => edited.paused = paused,
        VideoFileEdit::Looping(looping) => edited.looping = looping,
        VideoFileEdit::Restart(restart) => edited.restart_on_activate = restart,
    }
    (edited != *video).then_some(SourceKind::VideoFile(edited))
}

/// `kind` playing the file the dialog gave, if it is a video file. Why
/// not, for the user, when the path is not UTF-8.
pub(super) fn with_video_file(
    kind: &SourceKind,
    path: PathBuf,
) -> Result<Option<SourceKind>, String> {
    let SourceKind::VideoFile(video) = kind else {
        return Ok(None);
    };
    let file = path
        .into_os_string()
        .into_string()
        .map_err(|_| say(Key::SlideshowBadPath).to_owned())?;
    Ok(Some(SourceKind::VideoFile(VideoFile {
        file: Some(file),
        ..video.clone()
    })))
}

impl ScenesRail {
    /// Change one setting of a video file source.
    pub(super) fn edit_video_file(
        &mut self,
        source: SourceId,
        edit: VideoFileEdit,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(now) = self.snapshot.source(source).map(|found| found.kind.clone()) else {
            return;
        };
        if let Some(kind) = edited_video_file(&now, edit) {
            self.pane = Pane::Sources;
            let result = self.service().set_source_kind(source, kind, None);
            self.apply(result, cx);
        }
    }

    /// Ask for the file of a video file source, and play it.
    pub(super) fn choose_video_file(&mut self, source: SourceId, cx: &mut Context<'_, Self>) {
        self.pane = Pane::Sources;
        let picked = pick_path(OpenRequest::file(say(Key::SlideshowChoosePrompt)), cx);
        let opened = self.collection.opened;
        cx.spawn(async move |this, cx| {
            let path = match picked.await {
                Picked::Chosen(path) => path,
                Picked::Cancelled => return,
                Picked::Failed => {
                    this.update(cx, |rail, cx| {
                        rail.notice = Some((Pane::Sources, say(Key::SlideshowNoDialog).into()));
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
                match with_video_file(&now, path) {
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

#[cfg(test)]
mod tests {
    use openrecord_domain::source::SourceKindTag;

    use super::*;
    use crate::views::production::scenes::menus::MenuEntry;

    fn labels(lines: &[MenuLine]) -> Vec<String> {
        lines
            .iter()
            .map(|line| match line {
                MenuLine::Entry(MenuEntry {
                    label,
                    hint: Some(hint),
                    ..
                }) => format!("{label} [{hint}]"),
                MenuLine::Entry(MenuEntry { label, .. }) => label.clone(),
                MenuLine::Caption(text) => format!("({text})"),
                MenuLine::Section(text) => format!("# {text}"),
                MenuLine::Separator => "---".to_owned(),
            })
            .collect()
    }

    fn commands(lines: &[MenuLine]) -> Vec<Command> {
        lines
            .iter()
            .filter_map(|line| match line {
                MenuLine::Entry(entry) => Some(entry.command),
                _ => None,
            })
            .collect()
    }

    fn video() -> VideoFile {
        match SourceKindTag::VideoFile.default_kind() {
            SourceKind::VideoFile(video) => video,
            _ => unreachable!("a video file"),
        }
    }

    #[test]
    fn a_new_video_file_offers_its_picker_and_settings() {
        let source = SourceId::from_raw(7);
        let lines = video_file_lines(source, &video());
        assert_eq!(
            labels(&lines),
            [
                "(No video chosen.)",
                "Choose video…",
                "Pause [Playing]",
                "At the end [Loop]",
                "When shown [Restart]",
            ]
        );
        assert_eq!(
            commands(&lines),
            [
                Command::ChooseVideoFile(source),
                Command::VideoFile(source, VideoFileEdit::Paused(true)),
                Command::VideoFile(source, VideoFileEdit::Looping(false)),
                Command::VideoFile(source, VideoFileEdit::Restart(false)),
            ]
        );
    }

    #[test]
    fn the_menu_shows_the_file_name_and_each_setting_in_use() {
        let source = SourceId::from_raw(7);
        let video = VideoFile {
            file: Some("clips/intro.mkv".into()),
            looping: false,
            restart_on_activate: false,
            paused: true,
        };
        assert_eq!(
            labels(&video_file_lines(source, &video)),
            [
                "(intro.mkv)",
                "Choose video…",
                "Play [Paused]",
                "At the end [Stop]",
                "When shown [Resume]",
            ]
        );
    }

    #[test]
    fn each_edit_changes_one_setting_and_a_repeat_changes_nothing() {
        let kind = SourceKind::VideoFile(video());
        let Some(SourceKind::VideoFile(paused)) =
            edited_video_file(&kind, VideoFileEdit::Paused(true))
        else {
            panic!("an edit");
        };
        assert_eq!(
            paused,
            VideoFile {
                paused: true,
                ..video()
            }
        );
        let Some(SourceKind::VideoFile(once)) =
            edited_video_file(&kind, VideoFileEdit::Looping(false))
        else {
            panic!("an edit");
        };
        assert!(!once.looping);
        let Some(SourceKind::VideoFile(resume)) =
            edited_video_file(&kind, VideoFileEdit::Restart(false))
        else {
            panic!("an edit");
        };
        assert!(!resume.restart_on_activate);
        assert_eq!(edited_video_file(&kind, VideoFileEdit::Looping(true)), None);
        assert_eq!(
            edited_video_file(
                &SourceKindTag::Color.default_kind(),
                VideoFileEdit::Paused(true)
            ),
            None
        );
    }

    #[test]
    fn the_source_list_names_the_file() {
        use super::super::model::source_caption;

        assert_eq!(
            source_caption(&SourceKind::VideoFile(video())),
            "Video file · not chosen"
        );
        let chosen = SourceKind::VideoFile(VideoFile {
            file: Some("C:\\Clips\\intro.mp4".into()),
            ..video()
        });
        assert_eq!(source_caption(&chosen), "Video file · intro.mp4");
    }

    #[test]
    fn a_chosen_file_keeps_the_other_settings() {
        let kind = SourceKind::VideoFile(VideoFile {
            looping: false,
            ..video()
        });
        let Ok(Some(SourceKind::VideoFile(chosen))) =
            with_video_file(&kind, PathBuf::from("clips/intro.mp4"))
        else {
            panic!("a video file");
        };
        assert_eq!(chosen.file.as_deref(), Some("clips/intro.mp4"));
        assert!(!chosen.looping);
        assert_eq!(
            with_video_file(&SourceKindTag::Image.default_kind(), PathBuf::from("a.mp4")),
            Ok(None)
        );
    }
}

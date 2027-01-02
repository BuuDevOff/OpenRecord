//! A slideshow source's settings in its item's menu (ADR-0165): its
//! images or its folder, chosen in the system dialog, and its duration,
//! transition, end and shuffle, each an entry that shows the setting in
//! use and moves to the next one, so the menu stays as short as a text
//! source's.

use std::path::{Path, PathBuf};

use gpui::Context;
use openrecord_domain::ids::SourceId;
use openrecord_domain::scene::limits::MAX_SLIDES;
use openrecord_domain::source::{
    slideshow::DEFAULT_FADE_MS, SlideTransition, Slides, Slideshow, SlideshowEnd, SourceKind,
};

use super::menus::{entry, hinted, Command, MenuLine};
use super::{Pane, ScenesRail};
use crate::locale::{current, fill, text, Key, Language};
use crate::native::file_dialog::{pick_paths, OpenRequest, Picked};

/// Durations the Duration entry steps through, in milliseconds.
pub(super) const SLIDE_DURATIONS: [(&str, u32); 6] = [
    ("2 s", 2_000),
    ("3 s", 3_000),
    ("5 s", 5_000),
    ("10 s", 10_000),
    ("30 s", 30_000),
    ("1 min", 60_000),
];
/// The same in the letters Russian writes the units in.
const RUSSIAN_DURATIONS: [&str; 6] = ["2 с", "3 с", "5 с", "10 с", "30 с", "1 мин"];

/// The duration at `at` of [`SLIDE_DURATIONS`], as `language` writes it.
fn slide_duration(at: usize, language: Language) -> &'static str {
    match language {
        Language::Russian => RUSSIAN_DURATIONS[at],
        _ => SLIDE_DURATIONS[at].0,
    }
}

/// A change to one setting of a slideshow source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SlideshowEdit {
    Duration(u32),
    Transition(SlideTransition),
    End(SlideshowEnd),
    Shuffle(bool),
}

/// The settings lines of the slideshow `source`, in the language of the
/// moment.
pub(super) fn slideshow_lines(source: SourceId, show: &Slideshow) -> Vec<MenuLine> {
    let language = current();
    let say = |key| text(key, language);
    let command = |edit| Command::Slideshow(source, edit);
    let mut lines = Vec::new();
    lines.push(MenuLine::Caption(match &show.slides {
        Slides::Files(files) if files.is_empty() => say(Key::SlideshowNoImage).to_owned(),
        Slides::Files(files) => fill(
            if files.len() == 1 {
                Key::SlideshowOneImage
            } else {
                Key::SlideshowImages
            },
            language,
            &[("count", &files.len().to_string())],
        ),
        Slides::Folder(folder) => Path::new(folder).file_name().map_or_else(
            || say(Key::SlideshowAFolder).to_owned(),
            |name| {
                fill(
                    Key::SlideshowFolder,
                    language,
                    &[("name", &name.to_string_lossy())],
                )
            },
        ),
    }));
    lines.push(entry(
        say(Key::SlideshowChooseImages),
        &[],
        Command::ChooseSlides(source, false),
    ));
    lines.push(entry(
        say(Key::SlideshowChooseFolder),
        &[],
        Command::ChooseSlides(source, true),
    ));
    let duration = SLIDE_DURATIONS
        .iter()
        .position(|&(_, ms)| ms == show.slide_ms);
    let next_duration = SLIDE_DURATIONS
        .iter()
        .find(|&&(_, ms)| ms > show.slide_ms)
        .unwrap_or(&SLIDE_DURATIONS[0])
        .1;
    let next_transition = match show.transition {
        SlideTransition::Cut => SlideTransition::Fade {
            ms: DEFAULT_FADE_MS.min(show.slide_ms),
        },
        SlideTransition::Fade { .. } => SlideTransition::Cut,
    };
    let next_end = match show.end {
        SlideshowEnd::Loop => SlideshowEnd::Stop,
        SlideshowEnd::Stop => SlideshowEnd::Loop,
    };
    lines.extend([
        hinted(
            entry(
                say(Key::SlideshowDuration),
                &[],
                command(SlideshowEdit::Duration(next_duration)),
            ),
            Some(duration.map_or(say(Key::SlideshowOther), |at| slide_duration(at, current()))),
        ),
        hinted(
            entry(
                say(Key::SlideshowTransition),
                &[],
                command(SlideshowEdit::Transition(next_transition)),
            ),
            Some(say(match show.transition {
                SlideTransition::Cut => Key::SlideshowCut,
                SlideTransition::Fade { .. } => Key::SlideshowFade,
            })),
        ),
        hinted(
            entry(
                say(Key::SlideshowAtTheEnd),
                &[],
                command(SlideshowEdit::End(next_end)),
            ),
            Some(say(match show.end {
                SlideshowEnd::Loop => Key::SlideshowLoop,
                SlideshowEnd::Stop => Key::SlideshowStop,
            })),
        ),
        hinted(
            entry(
                say(Key::SlideshowShuffle),
                &[],
                command(SlideshowEdit::Shuffle(!show.shuffle)),
            ),
            Some(say(if show.shuffle {
                Key::SlideshowOn
            } else {
                Key::SlideshowOff
            })),
        ),
    ]);
    lines
}

/// `kind` with `edit` applied, if it is a slideshow and `edit` changes
/// it. A fade longer than a shorter duration is shortened to it.
pub(super) fn edited_slideshow(kind: &SourceKind, edit: SlideshowEdit) -> Option<SourceKind> {
    let SourceKind::Slideshow(show) = kind else {
        return None;
    };
    let mut edited = show.clone();
    match edit {
        SlideshowEdit::Duration(ms) => edited.slide_ms = ms,
        SlideshowEdit::Transition(transition) => edited.transition = transition,
        SlideshowEdit::End(end) => edited.end = end,
        SlideshowEdit::Shuffle(shuffle) => edited.shuffle = shuffle,
    }
    if let SlideTransition::Fade { ms } = &mut edited.transition {
        *ms = (*ms).min(edited.slide_ms);
    }
    (edited != *show).then_some(SourceKind::Slideshow(edited))
}

/// `kind` showing `slides`, if it is a slideshow.
pub(super) fn with_slides(kind: &SourceKind, slides: Slides) -> Option<SourceKind> {
    let SourceKind::Slideshow(show) = kind else {
        return None;
    };
    Some(SourceKind::Slideshow(Slideshow {
        slides,
        ..show.clone()
    }))
}

/// The slides the dialog's `paths` make: a folder, or files in the
/// order chosen. Why not, for the user, when a path is not UTF-8 or
/// there are too many.
pub(super) fn chosen_slides(paths: Vec<PathBuf>, folder: bool) -> Result<Option<Slides>, String> {
    if paths.is_empty() {
        return Ok(None);
    }
    let language = current();
    if paths.len() > MAX_SLIDES {
        return Err(fill(
            Key::SlideshowTooMany,
            language,
            &[("max", &MAX_SLIDES.to_string())],
        ));
    }
    let mut texts = Vec::with_capacity(paths.len());
    for path in paths {
        let text = path
            .into_os_string()
            .into_string()
            .map_err(|_| text(Key::SlideshowBadPath, language).to_owned())?;
        texts.push(text);
    }
    Ok(Some(if folder {
        Slides::Folder(texts.swap_remove(0))
    } else {
        Slides::Files(texts)
    }))
}

impl ScenesRail {
    /// Change one setting of a slideshow source.
    pub(super) fn edit_slideshow(
        &mut self,
        source: SourceId,
        edit: SlideshowEdit,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(now) = self.snapshot.source(source).map(|found| found.kind.clone()) else {
            return;
        };
        if let Some(kind) = edited_slideshow(&now, edit) {
            self.pane = Pane::Sources;
            let result = self.service().set_source_kind(source, kind, None);
            self.apply(result, cx);
        }
    }

    /// Ask for the images of a slideshow, or with `folder` its folder,
    /// and show them.
    pub(super) fn choose_slides(
        &mut self,
        source: SourceId,
        folder: bool,
        cx: &mut Context<'_, Self>,
    ) {
        self.pane = Pane::Sources;
        let request = if folder {
            OpenRequest::folder(text(Key::SlideshowChoosePrompt, current()))
        } else {
            OpenRequest::files(text(Key::SlideshowChoosePrompt, current()))
        };
        let picked = pick_paths(request, cx);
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
                let slides = match chosen_slides(paths, folder) {
                    Ok(Some(slides)) => slides,
                    Ok(None) => return,
                    Err(reason) => {
                        rail.notice = Some((Pane::Sources, reason.into()));
                        cx.notify();
                        return;
                    }
                };
                let Some(kind) = rail
                    .snapshot
                    .source(source)
                    .and_then(|found| with_slides(&found.kind, slides))
                else {
                    return;
                };
                let result = rail.service().set_source_kind(source, kind, None);
                rail.apply(result, cx);
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use openrecord_domain::scene::limits::{MAX_FADE_MS, MAX_SLIDE_MS, MIN_SLIDE_MS};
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

    fn show() -> Slideshow {
        match SourceKindTag::Slideshow.default_kind() {
            SourceKind::Slideshow(show) => show,
            _ => unreachable!("a slideshow"),
        }
    }

    #[test]
    fn a_new_slideshow_offers_its_pickers_and_settings() {
        let source = SourceId::from_raw(7);
        let lines = slideshow_lines(source, &show());
        assert_eq!(
            labels(&lines),
            [
                "(No image chosen.)",
                "Choose images…",
                "Choose folder…",
                "Duration [5 s]",
                "Transition [Fade]",
                "At the end [Loop]",
                "Shuffle [Off]",
            ]
        );
        assert_eq!(
            commands(&lines),
            [
                Command::ChooseSlides(source, false),
                Command::ChooseSlides(source, true),
                Command::Slideshow(source, SlideshowEdit::Duration(10_000)),
                Command::Slideshow(source, SlideshowEdit::Transition(SlideTransition::Cut)),
                Command::Slideshow(source, SlideshowEdit::End(SlideshowEnd::Stop)),
                Command::Slideshow(source, SlideshowEdit::Shuffle(true)),
            ]
        );
    }

    #[test]
    fn each_entry_shows_the_setting_in_use_and_moves_to_the_next() {
        let source = SourceId::from_raw(7);
        let mut changed = show();
        changed.slides = Slides::Folder("/home/someone/Trip".into());
        changed.slide_ms = 60_000;
        changed.transition = SlideTransition::Cut;
        changed.end = SlideshowEnd::Stop;
        changed.shuffle = true;
        let lines = slideshow_lines(source, &changed);
        assert_eq!(
            labels(&lines),
            [
                "(Folder: Trip)",
                "Choose images…",
                "Choose folder…",
                "Duration [1 min]",
                "Transition [Cut]",
                "At the end [Stop]",
                "Shuffle [On]",
            ]
        );
        // The longest duration wraps to the shortest.
        assert_eq!(
            commands(&lines)[2],
            Command::Slideshow(source, SlideshowEdit::Duration(2_000))
        );
        assert_eq!(
            commands(&lines)[3],
            Command::Slideshow(
                source,
                SlideshowEdit::Transition(SlideTransition::Fade { ms: 500 })
            )
        );
        // A duration outside the list is shown as such.
        changed.slide_ms = 7_000;
        changed.slides = Slides::Files(vec!["a.png".into(), "b.png".into()]);
        let lines = slideshow_lines(source, &changed);
        assert_eq!(labels(&lines)[0], "(2 images)");
        assert_eq!(labels(&lines)[3], "Duration [Other]");
        assert_eq!(
            commands(&lines)[2],
            Command::Slideshow(source, SlideshowEdit::Duration(10_000))
        );
    }

    #[test]
    fn every_offered_setting_is_valid() {
        for (_, ms) in SLIDE_DURATIONS {
            assert!((MIN_SLIDE_MS..=MAX_SLIDE_MS).contains(&ms));
        }
        const {
            assert!(DEFAULT_FADE_MS <= MAX_FADE_MS);
            assert!(DEFAULT_FADE_MS <= SLIDE_DURATIONS[0].1);
        }
    }

    #[test]
    fn edits_change_one_setting_and_keep_the_fade_within_the_duration() {
        let kind = SourceKind::Slideshow(Slideshow {
            transition: SlideTransition::Fade { ms: 4_000 },
            slide_ms: 10_000,
            ..show()
        });
        let Some(SourceKind::Slideshow(edited)) =
            edited_slideshow(&kind, SlideshowEdit::Duration(2_000))
        else {
            panic!("a slideshow");
        };
        assert_eq!(edited.slide_ms, 2_000);
        assert_eq!(edited.transition, SlideTransition::Fade { ms: 2_000 });
        let Some(SourceKind::Slideshow(edited)) =
            edited_slideshow(&kind, SlideshowEdit::Shuffle(true))
        else {
            panic!("a slideshow");
        };
        assert!(edited.shuffle);
        assert_eq!(edited.slide_ms, 10_000);
        // No change, no edit; not a slideshow, no edit.
        assert_eq!(
            edited_slideshow(&kind, SlideshowEdit::End(SlideshowEnd::Loop)),
            None
        );
        assert_eq!(
            edited_slideshow(
                &SourceKindTag::Color.default_kind(),
                SlideshowEdit::Shuffle(true)
            ),
            None
        );
    }

    #[test]
    fn chosen_paths_become_files_or_a_folder() {
        let paths = vec![PathBuf::from("b.png"), PathBuf::from("a.png")];
        assert_eq!(
            chosen_slides(paths, false),
            Ok(Some(Slides::Files(vec!["b.png".into(), "a.png".into()])))
        );
        assert_eq!(
            chosen_slides(vec![PathBuf::from("Trip")], true),
            Ok(Some(Slides::Folder("Trip".into())))
        );
        assert_eq!(chosen_slides(Vec::new(), false), Ok(None));
        let many = vec![PathBuf::from("a.png"); MAX_SLIDES + 1];
        assert!(chosen_slides(many, false)
            .unwrap_err()
            .contains("at most 1000"));
        let kind = SourceKindTag::Slideshow.default_kind();
        let Some(SourceKind::Slideshow(with)) = with_slides(&kind, Slides::Folder("Trip".into()))
        else {
            panic!("a slideshow");
        };
        assert_eq!(with.slides, Slides::Folder("Trip".into()));
        assert_eq!(with.slide_ms, show().slide_ms);
        assert_eq!(
            with_slides(
                &SourceKindTag::Color.default_kind(),
                Slides::Files(Vec::new())
            ),
            None
        );
    }

    #[test]
    fn the_settings_speak_french() {
        let app = gpui::TestAppContext::single();
        let speak = |language| {
            app.update(|cx| {
                crate::locale::choose(crate::locale::LanguageChoice::Fixed(language), cx);
            });
        };
        speak(crate::locale::Language::French);
        let lines = slideshow_lines(SourceId::from_raw(7), &show());
        let french = labels(&lines);
        let too_many = chosen_slides(vec![PathBuf::from("a"); MAX_SLIDES + 1], false);
        speak(crate::locale::Language::English);
        assert_eq!(
            french,
            [
                "(Aucune image choisie.)",
                "Choisir des images…",
                "Choisir un dossier…",
                "Durée [5 s]",
                "Transition [Fondu]",
                "À la fin [Boucler]",
                "Ordre aléatoire [Non]",
            ]
        );
        assert!(too_many.is_err_and(|reason| reason.starts_with("Un diaporama affiche au plus ")));
    }
}

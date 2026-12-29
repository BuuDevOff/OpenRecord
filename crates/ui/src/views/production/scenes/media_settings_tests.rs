//! A media playlist's and an audio file's settings changed from their
//! item's menu (ADR-0274): files come from the file dialog, and each entry
//! changes the source through the scene service as one undo step.
//! Production runs in GPUI's test window (ADR-0040) over the sample scenes
//! kept in memory, with fake file dialogs, nothing on screen.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use gpui::{px, size, Entity, TestAppContext, VisualTestContext};
use openrecord_application::in_memory::InMemorySceneRepository;
use openrecord_application::services::scene::playlists::NowPlaying;
use openrecord_application::services::scene::SceneService;
use openrecord_domain::ids::{SceneId, SceneItemId, SourceId};
use openrecord_domain::source::{
    AudioFile, MediaPlaylist, PlaylistOrder, SourceKind, SourceKindTag,
};

use super::media_settings::{
    audio_file_lines, playing_caption, playlist_lines, AudioFileEdit, PlaylistEdit,
};
use super::menus::{Command, MenuKind, MenuLine};
use super::{demo, ScenesRail};
use crate::locale::{choose, Language, LanguageChoice};
use crate::native::file_dialog::{FakeFileDialogs, OpenRequest, Picked};
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::production::selection::ItemOn;
use crate::views::production::ProductionView;

/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);
/// "Main camera", the active sample scene.
const MAIN_CAMERA: SceneId = SceneId::from_raw(20);

fn frames(cx: &mut VisualTestContext, count: u32) {
    for _ in 0..count {
        cx.executor().advance_clock(FRAME);
        cx.run_until_parked();
    }
}

fn playlist(service: &SceneService, source: SourceId) -> MediaPlaylist {
    match &service.snapshot().source(source).expect("the source").kind {
        SourceKind::MediaPlaylist(playlist) => playlist.clone(),
        other => panic!("a media playlist, not {other:?}"),
    }
}

fn audio(service: &SceneService, source: SourceId) -> AudioFile {
    match &service.snapshot().source(source).expect("the source").kind {
        SourceKind::AudioFile(audio) => audio.clone(),
        other => panic!("an audio file, not {other:?}"),
    }
}

fn labels(lines: &[MenuLine]) -> Vec<String> {
    lines
        .iter()
        .map(|line| match line {
            MenuLine::Entry(entry) => match entry.hint {
                Some(hint) => format!("{} [{hint}]", entry.label),
                None => entry.label.clone(),
            },
            MenuLine::Caption(text) => format!("({text})"),
            MenuLine::Section(text) => format!("# {text}"),
            MenuLine::Separator => "---".to_owned(),
        })
        .collect()
}

struct Rig {
    service: Arc<SceneService>,
    source: SourceId,
    item: SceneItemId,
    dialogs: std::rc::Rc<FakeFileDialogs>,
    rail: Entity<ScenesRail>,
    cx: VisualTestContext,
    // Kept for the window's lifetime.
    _app: TestAppContext,
}

impl Rig {
    fn new(tag: SourceKindTag) -> Self {
        let repository = Arc::new(InMemorySceneRepository::with(demo::sample()));
        let service = Arc::new(SceneService::new(repository).expect("the sample scenes load"));
        let (source, item) = service
            .add_source(MAIN_CAMERA, tag.default_kind(), Some("Media"))
            .unwrap();
        let mut services = UiServices::in_memory();
        services.scenes.service = Arc::clone(&service);
        let mut app = TestAppContext::single();
        app.set_global(services);
        app.set_global(Appearance {
            settings: ThemeSettings::default(),
        });
        let dialogs = app.update(FakeFileDialogs::install);
        let window = app.open_window(size(px(1440.0), px(900.0)), |_, cx| ProductionView::new(cx));
        let view = window
            .root(&mut app)
            .expect("the window's root is the view");
        let mut cx = VisualTestContext::from_window(window.into(), &app);
        cx.update(|_, cx| cx.set_reduce_motion(true));
        cx.run_until_parked();
        frames(&mut cx, 30);
        let rail = view.read_with(&cx, |view, _| view.scenes.clone());
        Self {
            service,
            source,
            item,
            dialogs,
            rail,
            cx,
            _app: app,
        }
    }

    fn run(&mut self, command: Command) {
        self.rail.update_in(&mut self.cx, |rail, window, cx| {
            rail.run_command(command, window, cx);
        });
        frames(&mut self.cx, 2);
    }

    fn add(&mut self, paths: &[&str]) {
        self.dialogs
            .answer_open(Picked::Chosen(paths.iter().map(PathBuf::from).collect()));
        self.run(Command::AddPlaylistVideos(self.source));
    }

    /// Speak `language` on this test's thread.
    fn speak(&mut self, language: Language) {
        self.cx
            .update(|_, cx| choose(LanguageChoice::Fixed(language), cx));
    }

    fn playing(&self, position: u64, item: usize) {
        self.service
            .playlists()
            .set(self.source, Some(NowPlaying { position, item }));
    }

    fn menu(&mut self) -> Vec<String> {
        let item = self.item;
        let lines = self.rail.read_with(&self.cx, |rail, _| {
            rail.menu_lines(MenuKind::Item(ItemOn::pc(item)))
        });
        labels(&lines)
    }
}

#[test]
fn videos_are_added_from_the_dialog_as_one_undo_step() {
    let mut rig = Rig::new(SourceKindTag::MediaPlaylist);
    let depth = rig.service.undo_depth();
    rig.add(&["clips/a.mp4", "clips/b.mkv"]);
    assert_eq!(rig.dialogs.opened(), vec![OpenRequest::files("Add")]);
    assert_eq!(
        playlist(&rig.service, rig.source).files,
        ["clips/a.mp4", "clips/b.mkv"]
    );
    assert_eq!(rig.service.undo_depth(), depth + 1);
    rig.add(&["clips/c.mov"]);
    assert_eq!(playlist(&rig.service, rig.source).len(), 3);
    // A cancelled dialog changes nothing.
    rig.run(Command::AddPlaylistVideos(rig.source));
    assert_eq!(rig.service.undo_depth(), depth + 2);
}

#[test]
fn next_previous_and_a_chosen_file_cue_from_what_plays() {
    let mut rig = Rig::new(SourceKindTag::MediaPlaylist);
    rig.add(&["a.mp4", "b.mp4", "c.mp4"]);
    // Nothing plays yet: Next goes on from the last cue, position 0.
    rig.run(Command::Playlist(rig.source, PlaylistEdit::Next));
    let cue = playlist(&rig.service, rig.source).cue;
    assert_eq!((cue.position, cue.serial), (1, 1));
    rig.playing(7, 1);
    rig.run(Command::Playlist(rig.source, PlaylistEdit::Next));
    assert_eq!(playlist(&rig.service, rig.source).cue.position, 8);
    rig.run(Command::Playlist(rig.source, PlaylistEdit::Previous));
    let cue = playlist(&rig.service, rig.source).cue;
    assert_eq!((cue.position, cue.serial), (6, 3));
    rig.run(Command::Playlist(rig.source, PlaylistEdit::Play(2)));
    assert_eq!(playlist(&rig.service, rig.source).cue.position, 8);
    let depth = rig.service.undo_depth();
    rig.service.undo().unwrap();
    assert_eq!(playlist(&rig.service, rig.source).cue.position, 6);
    assert_eq!(rig.service.undo_depth(), depth - 1);
}

#[test]
fn the_video_playing_moves_or_goes() {
    let mut rig = Rig::new(SourceKindTag::MediaPlaylist);
    rig.add(&["a.mp4", "b.mp4", "c.mp4"]);
    let depth = rig.service.undo_depth();
    // Nothing plays: nothing to move or remove.
    rig.run(Command::Playlist(rig.source, PlaylistEdit::RemovePlaying));
    assert_eq!(rig.service.undo_depth(), depth);
    rig.playing(1, 1);
    rig.run(Command::Playlist(rig.source, PlaylistEdit::PlayingEarlier));
    assert_eq!(
        playlist(&rig.service, rig.source).files,
        ["b.mp4", "a.mp4", "c.mp4"]
    );
    rig.playing(0, 2);
    rig.run(Command::Playlist(rig.source, PlaylistEdit::PlayingLater));
    assert_eq!(
        rig.service.undo_depth(),
        depth + 1,
        "the last cannot go later"
    );
    rig.run(Command::Playlist(rig.source, PlaylistEdit::RemovePlaying));
    assert_eq!(playlist(&rig.service, rig.source).files, ["b.mp4", "a.mp4"]);
}

#[test]
fn each_switch_changes_one_setting_as_one_undo_step() {
    let mut rig = Rig::new(SourceKindTag::MediaPlaylist);
    rig.add(&["a.mp4"]);
    let before = playlist(&rig.service, rig.source);
    let depth = rig.service.undo_depth();
    for edit in [
        PlaylistEdit::Paused(true),
        PlaylistEdit::Looping(false),
        PlaylistEdit::Shuffled(true),
        PlaylistEdit::Restart(false),
    ] {
        rig.run(Command::Playlist(rig.source, edit));
    }
    let after = playlist(&rig.service, rig.source);
    assert!(after.paused && !after.looping && !after.restart_on_activate);
    assert!(matches!(after.order, PlaylistOrder::Shuffled { .. }));
    assert_eq!(after.files, before.files);
    assert_eq!(rig.service.undo_depth(), depth + 4);
    rig.run(Command::Playlist(rig.source, PlaylistEdit::Shuffled(false)));
    assert_eq!(
        playlist(&rig.service, rig.source).order,
        PlaylistOrder::InOrder
    );
}

#[test]
fn the_menu_says_what_plays_and_lists_the_files() {
    let mut rig = Rig::new(SourceKindTag::MediaPlaylist);
    let empty = rig.menu();
    assert!(
        empty.contains(&"(No video chosen.)".to_owned()),
        "{empty:?}"
    );
    assert!(empty.contains(&"Add videos…".to_owned()));
    rig.add(&["clips/a.mp4", "clips/b.mp4"]);
    let idle = rig.menu();
    assert!(
        idle.contains(&"(Not playing: the playlist plays while its scene is shown.)".to_owned()),
        "{idle:?}"
    );
    rig.playing(3, 1);
    let menu = rig.menu();
    assert!(
        menu.contains(&"(Playing 2 of 2: b.mp4)".to_owned()),
        "{menu:?}"
    );
    for line in [
        "Pause [Playing]",
        "Previous",
        "Next",
        "At the end [Loop]",
        "Order [In order]",
        "When shown [Restart]",
        "# Videos",
        "1. a.mp4",
        "2. b.mp4",
        "Remove the video playing",
    ] {
        assert!(menu.contains(&line.to_owned()), "{line} in {menu:?}");
    }
}

#[test]
fn a_long_list_shows_its_first_files() {
    let playlist = MediaPlaylist {
        files: (0..40).map(|i| format!("v{i}.mp4")).collect(),
        ..MediaPlaylist::default()
    };
    let lines = labels(&playlist_lines(SourceId::from_raw(1), &playlist));
    assert!(lines.contains(&"30. v29.mp4".to_owned()));
    assert!(!lines.contains(&"31. v30.mp4".to_owned()));
    assert!(lines.contains(&"(And 10 more.)".to_owned()));
    assert_eq!(
        playing_caption(
            &playlist,
            Some(NowPlaying {
                position: 79,
                item: 39
            })
        ),
        "Playing 40 of 40: v39.mp4"
    );
}

#[test]
fn an_audio_file_is_chosen_and_switched_as_undo_steps() {
    let mut rig = Rig::new(SourceKindTag::AudioFile);
    let depth = rig.service.undo_depth();
    let menu = rig.menu();
    for line in [
        "(No audio file chosen.)",
        "Choose audio file…",
        "At the end [Loop]",
        "When shown [Restart]",
    ] {
        assert!(menu.contains(&line.to_owned()), "{line} in {menu:?}");
    }
    rig.dialogs
        .answer_open(Picked::Chosen(vec![PathBuf::from("music/bed.wav")]));
    rig.run(Command::ChooseAudioFile(rig.source));
    assert_eq!(rig.dialogs.opened(), vec![OpenRequest::file("Choose")]);
    assert_eq!(
        audio(&rig.service, rig.source).file.as_deref(),
        Some("music/bed.wav")
    );
    rig.run(Command::AudioFile(
        rig.source,
        AudioFileEdit::Looping(false),
    ));
    rig.run(Command::AudioFile(
        rig.source,
        AudioFileEdit::Restart(false),
    ));
    let chosen = audio(&rig.service, rig.source);
    assert!(!chosen.looping && !chosen.restart_on_activate);
    assert_eq!(rig.service.undo_depth(), depth + 3);
    let lines = labels(&audio_file_lines(rig.source, &chosen));
    assert_eq!(lines[0], "(bed.wav)");
    assert!(lines.contains(&"When shown [Play on]".to_owned()));
}

#[test]
fn both_menus_and_their_dialogs_speak_french() {
    let mut rig = Rig::new(SourceKindTag::MediaPlaylist);
    rig.speak(Language::French);
    let empty = rig.menu();
    for line in [
        "(Aucune vidéo choisie.)",
        "Ajouter des vidéos…",
        "Pause [En lecture]",
    ] {
        assert!(empty.contains(&line.to_owned()), "{line} in {empty:?}");
    }
    rig.add(&["clips/a.mp4", "clips/b.mp4"]);
    assert_eq!(rig.dialogs.opened(), vec![OpenRequest::files("Ajouter")]);
    rig.playing(3, 1);
    let menu = rig.menu();
    for line in [
        "(Lecture de 2 sur 2\u{a0}: b.mp4)",
        "Précédente",
        "Suivante",
        "À la fin [Boucler]",
        "Ordre [Dans l’ordre]",
        "À l’affichage [Recommencer]",
        "# Vidéos",
        "1. a.mp4",
        "Retirer la vidéo en lecture",
    ] {
        assert!(menu.contains(&line.to_owned()), "{line} in {menu:?}");
    }
    let lines = labels(&audio_file_lines(rig.source, &AudioFile::default()));
    assert_eq!(
        lines,
        [
            "(Aucun fichier audio choisi.)",
            "(S’entend dans la table de mixage tant que sa scène est affichée. Fichiers WAV, MP3, AAC, FLAC et WMA.)",
            "Choisir un fichier audio…",
            "À la fin [Boucler]",
            "À l’affichage [Recommencer]",
        ]
    );
    // Leave the thread in English for the next test.
    rig.speak(Language::English);
}

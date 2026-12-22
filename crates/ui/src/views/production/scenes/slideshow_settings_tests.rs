//! A slideshow's settings changed from its item's menu (ADR-0165): each
//! entry changes one setting through the scene service, as one undo step,
//! and the menu then shows the new setting. Production runs in GPUI's
//! test window (ADR-0040) over the sample scenes kept in memory, nothing
//! on screen.

use std::sync::Arc;
use std::time::Duration;

use gpui::{px, size, TestAppContext, VisualTestContext};
use openrecord_application::in_memory::InMemorySceneRepository;
use openrecord_application::services::scene::SceneService;
use openrecord_domain::ids::{SceneId, SourceId};
use openrecord_domain::source::{SlideTransition, SourceKind, SourceKindTag};

use super::menus::Command;
use super::slideshow_settings::{slideshow_lines, SlideshowEdit};
use super::{demo, ScenesRail};
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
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

fn slideshow(service: &SceneService, source: SourceId) -> openrecord_domain::source::Slideshow {
    match &service.snapshot().source(source).expect("the source").kind {
        SourceKind::Slideshow(show) => show.clone(),
        other => panic!("a slideshow, not {other:?}"),
    }
}

#[test]
fn each_menu_entry_changes_one_setting_as_one_undo_step() {
    let repository = Arc::new(InMemorySceneRepository::with(demo::sample()));
    let service = Arc::new(SceneService::new(repository).expect("the sample scenes load"));
    let (source, _) = service
        .add_source(
            MAIN_CAMERA,
            SourceKindTag::Slideshow.default_kind(),
            Some("Slides"),
        )
        .unwrap();
    let mut services = UiServices::in_memory();
    services.scenes.service = Arc::clone(&service);
    let mut app = TestAppContext::single();
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1440.0), px(900.0)), |_, cx| ProductionView::new(cx));
    let view = window
        .root(&mut app)
        .expect("the window's root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    cx.run_until_parked();
    frames(&mut cx, 30);
    let rail: gpui::Entity<ScenesRail> = view.read_with(&cx, |view, _| view.scenes.clone());

    // Each entry the menu offers, run in turn.
    for _ in 0..4 {
        let before = slideshow(&service, source);
        let depth = service.undo_depth();
        let commands: Vec<Command> = slideshow_lines(source, &before)
            .into_iter()
            .filter_map(|line| match line {
                super::menus::MenuLine::Entry(entry) => Some(entry.command),
                _ => None,
            })
            .filter(|command| matches!(command, Command::Slideshow(..)))
            .collect();
        assert_eq!(commands.len(), 4);
        for command in commands {
            let depth_before = service.undo_depth();
            rail.update_in(&mut cx, |rail, window, cx| {
                rail.run_command(command, window, cx);
            });
            frames(&mut cx, 2);
            assert_eq!(service.undo_depth(), depth_before + 1, "{command:?}");
        }
        let after = slideshow(&service, source);
        assert_ne!(after.slide_ms, before.slide_ms);
        assert_ne!(after.end, before.end);
        assert_ne!(after.shuffle, before.shuffle);
        assert_ne!(
            matches!(after.transition, SlideTransition::Cut),
            matches!(before.transition, SlideTransition::Cut)
        );
        assert_eq!(service.undo_depth(), depth + 4);
    }

    // An edit that changes nothing adds no undo step.
    let depth = service.undo_depth();
    let end = slideshow(&service, source).end;
    rail.update_in(&mut cx, |rail, window, cx| {
        rail.run_command(
            Command::Slideshow(source, SlideshowEdit::End(end)),
            window,
            cx,
        );
    });
    frames(&mut cx, 2);
    assert_eq!(service.undo_depth(), depth);
    assert_eq!(slideshow(&service, source).end, end);

    // Undo takes back the last one.
    let shuffle = slideshow(&service, source).shuffle;
    rail.update_in(&mut cx, |rail, window, cx| {
        rail.run_command(
            Command::Slideshow(source, SlideshowEdit::Shuffle(!shuffle)),
            window,
            cx,
        );
    });
    frames(&mut cx, 2);
    service.undo().unwrap();
    assert_eq!(slideshow(&service, source).shuffle, shuffle);
}

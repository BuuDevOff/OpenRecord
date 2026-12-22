//! The chat and alert widget editors driven from their item's menu
//! (ADR-0232, ADR-0239): each entry changes one setting through the scene
//! service as one undo step. Production runs in GPUI's test window
//! (ADR-0040) over the sample scenes kept in memory, nothing on screen.

use std::sync::Arc;
use std::time::Duration;

use gpui::{px, size, Entity, TestAppContext, VisualTestContext};
use openrecord_application::in_memory::InMemorySceneRepository;
use openrecord_application::services::scene::SceneService;
use openrecord_domain::ids::{SceneId, SourceId};
use openrecord_domain::source::{AlertWidget, ChatWidget, SourceKind, SourceKindTag};

use super::menus::{Command, MenuLine};
use super::widget_settings::{alert_widget_lines, chat_widget_lines};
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

fn chat(service: &SceneService, source: SourceId) -> ChatWidget {
    match &service.snapshot().source(source).expect("the source").kind {
        SourceKind::ChatWidget(widget) => widget.clone(),
        other => panic!("a chat widget, not {other:?}"),
    }
}

fn alert(service: &SceneService, source: SourceId) -> AlertWidget {
    match &service.snapshot().source(source).expect("the source").kind {
        SourceKind::AlertWidget(widget) => widget.clone(),
        other => panic!("an alert widget, not {other:?}"),
    }
}

/// The commands of `lines` that `keep` picks.
fn commands(lines: Vec<MenuLine>, keep: fn(&Command) -> bool) -> Vec<Command> {
    lines
        .into_iter()
        .filter_map(|line| match line {
            MenuLine::Entry(entry) => Some(entry.command),
            _ => None,
        })
        .filter(keep)
        .collect()
}

struct Rig {
    service: Arc<SceneService>,
    chat: SourceId,
    alert: SourceId,
    other_alert: SourceId,
    rail: Entity<ScenesRail>,
    cx: VisualTestContext,
    // Kept for the window's lifetime.
    _app: TestAppContext,
}

impl Rig {
    fn new() -> Self {
        let repository = Arc::new(InMemorySceneRepository::with(demo::sample()));
        let service = Arc::new(SceneService::new(repository).expect("the sample scenes load"));
        let add = |tag: SourceKindTag, name| {
            service
                .add_source(MAIN_CAMERA, tag.default_kind(), Some(name))
                .unwrap()
                .0
        };
        let chat = add(SourceKindTag::ChatWidget, "Chat");
        let alert = add(SourceKindTag::AlertWidget, "Alerts");
        let other_alert = add(SourceKindTag::AlertWidget, "More alerts");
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
        let rail = view.read_with(&cx, |view, _| view.scenes.clone());
        Self {
            service,
            chat,
            alert,
            other_alert,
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
}

#[test]
fn each_chat_widget_entry_changes_one_setting_as_one_undo_step() {
    let mut rig = Rig::new();
    let before = chat(&rig.service, rig.chat);
    let depth = rig.service.undo_depth();
    let edits = commands(chat_widget_lines(rig.chat, &before), |command| {
        matches!(command, Command::ChatWidget(..))
    });
    // Font, larger, smaller, colour, names, background, opacity, spacing,
    // badges, lifetime, count, links and the two sizes.
    assert_eq!(edits.len(), 14);
    let mut steps = 0;
    for command in edits {
        let depth_before = rig.service.undo_depth();
        rig.run(command);
        let now = chat(&rig.service, rig.chat);
        assert_eq!(now.problem(), None, "{command:?}");
        // Each entry changes the widget, but "Size for a landscape
        // canvas" gives the size a new widget has.
        if rig.service.undo_depth() == depth_before + 1 {
            steps += 1;
        }
    }
    assert_eq!(steps, 13);
    assert_eq!(rig.service.undo_depth(), depth + 13);
    let after = chat(&rig.service, rig.chat);
    assert_ne!(after.font, before.font);
    assert_ne!(after.text_rgba, before.text_rgba);
    assert_ne!(after.author_colors, before.author_colors);
    assert_ne!(after.background_rgba, before.background_rgba);
    assert_ne!(after.opacity_percent, before.opacity_percent);
    assert_ne!(after.spacing_px, before.spacing_px);
    assert_ne!(after.badges, before.badges);
    assert_ne!(after.lifetime_secs, before.lifetime_secs);
    assert_ne!(after.max_messages, before.max_messages);
    assert_ne!(after.filter.links, before.filter.links);
    assert_ne!(after.size, before.size);
    // Undo takes back the last one: the portrait size.
    rig.service.undo().unwrap();
    assert_eq!(chat(&rig.service, rig.chat).size, before.size);
}

#[test]
fn each_alert_widget_entry_changes_one_setting_as_one_undo_step() {
    let mut rig = Rig::new();
    let before = alert(&rig.service, rig.alert);
    let edits = commands(alert_widget_lines(rig.alert, &before), |command| {
        matches!(command, Command::AlertWidget(..))
    });
    for command in edits {
        rig.run(command);
        assert_eq!(
            alert(&rig.service, rig.alert).problem(),
            None,
            "{command:?}"
        );
    }
    let after = alert(&rig.service, rig.alert);
    assert_ne!(after.animation, before.animation);
    assert_ne!(after.accent_rgba, before.accent_rgba);
    assert_ne!(after.shown_secs, before.shown_secs);
    assert_ne!(after.gap_secs, before.gap_secs);
    assert_ne!(after.max_per_minute, before.max_per_minute);
    assert!(!after.show_message);
    // Every kind was switched off.
    assert!(after.kinds.is_empty());
    // The other widget did not change.
    assert_eq!(alert(&rig.service, rig.other_alert), AlertWidget::default());
}

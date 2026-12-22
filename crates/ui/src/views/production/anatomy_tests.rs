//! The Production tab's anatomy (TASK.md 11.4) in a headless window
//! (ADR-0040): the preview takes the most room, scenes, sources and
//! channels are compact rows in their order, the mixer docks under the
//! preview or at the foot of the right rail, and the tab holds no
//! recording configuration. The view runs over in-memory services holding
//! the sample scenes and three channels; sizes are read from GPUI's debug
//! bounds and names from its accessibility tree. Nothing is drawn on
//! screen.

use std::sync::Arc;
use std::time::Duration;

use gpui::{px, size, Bounds, Entity, Pixels, TestAppContext, VisualTestContext, Window};
use openrecord_application::in_memory::InMemorySceneRepository;
use openrecord_application::ports::workspace::{MixerDock, WorkspaceLayout};
use openrecord_application::services::destinations::DestinationDraft;
use openrecord_application::services::scene::SceneService;
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::Protocol;

use super::scenes::demo;
use super::surfaces::Drawer;
use super::workspace::model::{GAP, STAGE_SHARE};
use super::ProductionView;
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};

/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);
/// The ingest address of every test channel; Production never shows it.
const INGEST: &str = "rtmp://127.0.0.1/live";
/// The test channels, in the order they are added.
const CHANNELS: [&str; 3] = ["Main channel", "Backup channel", "Clips"];
/// The sample scenes (`scenes::demo`), in the collection's order.
const SCENES: [u64; 4] = [10, 20, 30, 40];
/// The rows of the active sample scene, "Main camera", front-most first:
/// the Brand group, its members front-most first (Lower third, Logo),
/// the nested Overlay, then Camera.
const SOURCES: [u64; 5] = [23, 25, 24, 22, 21];
/// Scene rows: 32 px tall, 2 px apart (`docs/design/visual-direction.md`).
const SCENE_ROW: f32 = 32.0;
/// Source rows: 40 px tall, 2 px apart.
const SOURCE_ROW: f32 = 40.0;
/// Space between scene rows and between source rows.
const TREE_GAP: f32 = 2.0;
/// Channel rows: 44 px tall, 4 px apart.
const CHANNEL_ROW: f32 = 44.0;
/// Space between channel rows.
const CHANNEL_GAP: f32 = 4.0;
/// The transport bar's height under the workspace.
const TRANSPORT: f32 = 60.0;
/// Words that only a recording configuration would name: the Recording
/// settings keep the folder, file name patterns and the disk reserve, the
/// Output settings the container, the encoder and its rates. Production
/// links to them and shows none of it.
const RECORDING_SETTINGS: [&str; 9] = [
    "folder",
    "file name",
    "pattern",
    "disk reserve",
    "container",
    "encoder",
    "bitrate",
    "rate control",
    "keyframe",
];

struct Opened {
    cx: VisualTestContext,
    view: Entity<ProductionView>,
    channels: Vec<DestinationId>,
}

fn frames(cx: &mut VisualTestContext, count: u32) {
    for _ in 0..count {
        cx.executor().advance_clock(FRAME);
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
        cx.run_until_parked();
    }
}

/// Production alone in a `width` x `height` window over in-memory
/// services holding the sample scenes and the three test channels.
fn open_at(width: f32, height: f32) -> Opened {
    let repository = Arc::new(InMemorySceneRepository::with(demo::sample()));
    let service = SceneService::new(repository).expect("the sample scenes load");
    let mut services = UiServices::in_memory();
    services.scenes.service = Arc::new(service);
    let channels = CHANNELS
        .iter()
        .enumerate()
        .map(|(index, name)| {
            services
                .destination_service
                .add(
                    &DestinationDraft {
                        platform: PlatformId::custom(),
                        channel: (*name).to_owned(),
                        protocol: Protocol::Rtmp,
                        ingest_url: Some(INGEST.to_owned()),
                        enabled: index == 0,
                    },
                    None,
                )
                .expect("the channel is added")
        })
        .collect();
    let mut app = TestAppContext::single();
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(width), px(height)), |_, cx| ProductionView::new(cx));
    let view = window
        .root(&mut app)
        .expect("the window's root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    frames(&mut cx, 30);
    Opened { cx, view, channels }
}

fn open() -> Opened {
    open_at(1440.0, 900.0)
}

fn bounds(cx: &mut VisualTestContext, selector: &'static str) -> Bounds<Pixels> {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("nothing tagged {selector} was drawn"))
}

fn f(value: Pixels) -> f32 {
    f32::from(value)
}

fn area(bounds: Bounds<Pixels>) -> f32 {
    f(bounds.size.width) * f(bounds.size.height)
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.5
}

/// The rows tagged `prefix` and each id, in that order: each one exactly
/// `height` tall and `gap` under the one before, all as wide as the
/// first and inside `panel`.
fn assert_rows(
    cx: &mut VisualTestContext,
    prefix: &str,
    ids: &[u64],
    height: f32,
    gap: f32,
    panel: Bounds<Pixels>,
) {
    let rows: Vec<Bounds<Pixels>> = ids
        .iter()
        // GPUI looks selectors up by a static name; a test leaks a few.
        .map(|id| bounds(cx, String::leak(format!("{prefix}-{id}"))))
        .collect();
    for (id, row) in ids.iter().zip(&rows) {
        assert!(
            near(f(row.size.height), height),
            "{prefix}-{id} is {row:?}, not {height} px tall"
        );
        assert!(
            row.left() >= panel.left()
                && row.right() <= panel.right()
                && row.top() >= panel.top()
                && row.bottom() <= panel.bottom(),
            "{prefix}-{id} {row:?} outside its panel {panel:?}"
        );
    }
    for (pair, ids) in rows.windows(2).zip(ids.windows(2)) {
        let space = f(pair[1].top()) - f(pair[0].bottom());
        assert!(
            near(space, gap),
            "{prefix}-{} is {space} px under {prefix}-{}, not {gap}",
            ids[1],
            ids[0]
        );
    }
}

/// Every name, description and value in the last frame's accessibility
/// tree, lower-cased.
fn accessible_names(cx: &mut VisualTestContext) -> Vec<String> {
    cx.simulate_accessibility_activation();
    frames(cx, 2);
    let dump = cx
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("a screen reader is attached");
    let mut names = Vec::new();
    for key in ["\"label\"", "\"description\"", "\"value\""] {
        let mut rest = dump.as_str();
        while let Some(found) = rest.find(key) {
            rest = rest[found + key.len()..].trim_start();
            let Some(after) = rest.strip_prefix(':').map(str::trim_start) else {
                continue;
            };
            let Some(text) = after.strip_prefix('"') else {
                continue;
            };
            // Up to the closing quote, stepping over escapes.
            let bytes = text.as_bytes();
            let mut end = 0;
            while end < bytes.len() && bytes[end] != b'"' {
                end += if bytes[end] == b'\\' { 2 } else { 1 };
            }
            let end = end.min(text.len());
            names.push(text[..end].to_lowercase());
            rest = &text[end..];
        }
    }
    names
}

#[test]
fn the_preview_is_the_largest_part_and_keeps_most_of_the_width() {
    for (width, height) in [
        (1280.0, 720.0),
        (1440.0, 900.0),
        (1920.0, 1080.0),
        (2560.0, 1440.0),
    ] {
        let Opened { mut cx, .. } = open_at(width, height);
        let stage = bounds(&mut cx, "stage-host");
        let others = [
            "scenes-panel",
            "sources-panel",
            "right-rail",
            "channels-panel",
            "mixer-dock",
        ];
        for other in others {
            let part = bounds(&mut cx, other);
            assert!(
                area(stage) > area(part),
                "at {width} x {height} the stage {stage:?} is not larger than {other} {part:?}"
            );
        }
        assert!(
            f(stage.size.width) >= STAGE_SHARE * width - 0.5,
            "at {width} x {height} the stage is {} px wide, under {} % of the room",
            f(stage.size.width),
            STAGE_SHARE * 100.0
        );
        // The stage is at least twice as tall as the docked mixer.
        let mixer = bounds(&mut cx, "mixer-dock");
        assert!(
            f(stage.size.height) >= 2.0 * f(mixer.size.height),
            "at {width} x {height} the stage {stage:?} over the mixer {mixer:?}"
        );
    }
}

#[test]
fn scenes_and_sources_are_compact_rows_in_the_collections_order() {
    let Opened { mut cx, view, .. } = open();
    let layout = view.read_with(&cx, |view, _| view.workspace.layout());
    let scenes = bounds(&mut cx, "scenes-panel");
    let sources = bounds(&mut cx, "sources-panel");
    let stage = bounds(&mut cx, "stage-host");

    // One rail at its set width, left of the stage: Scenes over Sources.
    for panel in [scenes, sources] {
        assert!(near(f(panel.size.width), f32::from(layout.left_rail)));
        assert!(near(f(panel.left()), 0.0), "{panel:?}");
        assert!(near(f(stage.left()) - f(panel.right()), GAP), "{panel:?}");
    }
    assert!(near(f(scenes.top()), 0.0), "Scenes on top: {scenes:?}");
    assert!(
        sources.top() > scenes.bottom(),
        "Sources {sources:?} under Scenes {scenes:?}"
    );
    // The scenes take only the room their rows need; Sources the rest.
    assert!(
        f(scenes.size.height) < f(sources.size.height),
        "Scenes {scenes:?} taller than Sources {sources:?}"
    );

    assert_rows(&mut cx, "scene-row", &SCENES, SCENE_ROW, TREE_GAP, scenes);
    assert_rows(
        &mut cx,
        "source-row",
        &SOURCES,
        SOURCE_ROW,
        TREE_GAP,
        sources,
    );
}

#[test]
fn channels_are_compact_rows_in_the_users_order_at_the_top_of_the_right_rail() {
    let Opened {
        mut cx,
        view,
        channels,
    } = open();
    let layout = view.read_with(&cx, |view, _| view.workspace.layout());
    let rail = bounds(&mut cx, "right-rail");
    let panel = bounds(&mut cx, "channels-panel");
    let stage = bounds(&mut cx, "stage-host");

    assert!(near(f(rail.size.width), f32::from(layout.right_rail)));
    assert!(near(f(rail.left()) - f(stage.right()), GAP), "{rail:?}");
    assert!(near(f(panel.top()), f(rail.top())), "Channels on top");
    assert!(near(f(panel.size.width), f(rail.size.width)));

    let ids: Vec<u64> = channels.iter().map(|id| id.get()).collect();
    assert_rows(
        &mut cx,
        "channel-row",
        &ids,
        CHANNEL_ROW,
        CHANNEL_GAP,
        panel,
    );
}

#[test]
fn the_mixer_docks_under_the_preview_or_at_the_foot_of_the_right_rail() {
    let Opened { mut cx, view, .. } = open();
    let window_height = 900.0;
    let workspace_bottom = window_height - TRANSPORT;

    // Under the preview: as wide as the stage, at the foot of its column.
    let stage = bounds(&mut cx, "stage-host");
    let mixer = bounds(&mut cx, "mixer-dock");
    assert!(near(f(mixer.left()), f(stage.left())), "{mixer:?}");
    assert!(near(f(mixer.size.width), f(stage.size.width)), "{mixer:?}");
    assert!(mixer.top() >= stage.bottom(), "{mixer:?} under {stage:?}");
    assert!(
        f(mixer.bottom()) <= workspace_bottom,
        "{mixer:?} over the transport bar"
    );

    // The chat drawer opens under the channels; the mixer stays put.
    view.update(&mut cx, |view, cx| view.toggle_drawer(Drawer::Chat, cx));
    frames(&mut cx, 2);
    let channels = bounds(&mut cx, "channels-panel");
    let chat = bounds(&mut cx, "chat-drawer");
    assert!(
        chat.top() > channels.bottom(),
        "{chat:?} under {channels:?}"
    );
    assert_eq!(bounds(&mut cx, "mixer-dock"), mixer);

    // At the foot of the right rail, under the channels and the drawer;
    // the stage then takes its column's full height.
    view.update(&mut cx, |view, cx| {
        view.apply_layout(
            WorkspaceLayout {
                mixer_dock: MixerDock::Right,
                ..WorkspaceLayout::DEFAULT
            },
            cx,
        );
    });
    frames(&mut cx, 2);
    let rail = bounds(&mut cx, "right-rail");
    let channels = bounds(&mut cx, "channels-panel");
    let chat = bounds(&mut cx, "chat-drawer");
    let docked = bounds(&mut cx, "mixer-dock");
    let tall_stage = bounds(&mut cx, "stage-host");
    assert!(near(f(docked.left()), f(rail.left())), "{docked:?}");
    assert!(near(f(docked.size.width), f(rail.size.width)), "{docked:?}");
    assert!(near(f(docked.bottom()), f(rail.bottom())), "{docked:?}");
    assert!(channels.bottom() < chat.top(), "{channels:?} over {chat:?}");
    assert!(chat.bottom() <= docked.top(), "{chat:?} over {docked:?}");
    assert!(
        near(f(tall_stage.bottom()), f(rail.bottom())),
        "the stage {tall_stage:?} reaches the rail's foot {rail:?}"
    );
    assert!(tall_stage.size.height > stage.size.height);
    assert!(
        near(f(docked.size.height), f(mixer.size.height)),
        "same height"
    );
}

#[test]
fn production_shows_no_recording_configuration_and_no_ingest_address() {
    let Opened { mut cx, .. } = open();
    let names = accessible_names(&mut cx);
    assert!(
        names
            .iter()
            .any(|name| name == "record" || name.starts_with("start recording")),
        "the Record control is exposed: {names:?}"
    );
    for word in RECORDING_SETTINGS {
        let found: Vec<&String> = names.iter().filter(|name| name.contains(word)).collect();
        assert!(found.is_empty(), "Production names {word:?}: {found:?}");
    }
    assert!(
        !names.iter().any(|name| name.contains("rtmp://")),
        "an ingest address is exposed"
    );
}

#[test]
fn a_screen_reader_changes_nothing_in_the_layout() {
    // With a screen reader attached, the scenes rail, the stage and the
    // layout buttons are drawn afresh every frame instead of from their
    // cache (`views/screen_reader.rs`), in boxes of the same style.
    let parts = [
        "stage-host",
        "scenes-panel",
        "sources-panel",
        "right-rail",
        "channels-panel",
        "mixer-dock",
        "layout-left-rail",
        "layout-menu-button",
    ];
    for (width, height) in [(1280.0, 720.0), (1920.0, 1080.0)] {
        let Opened { mut cx, .. } = open_at(width, height);
        let before: Vec<_> = parts.iter().map(|part| bounds(&mut cx, part)).collect();
        cx.simulate_accessibility_activation();
        frames(&mut cx, 3);
        for (part, was) in parts.iter().zip(&before) {
            let now = bounds(&mut cx, part);
            assert_eq!(now, *was, "{part} at {width} x {height}");
        }
    }
}

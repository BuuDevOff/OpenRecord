//! Collections written by hand in the shape the other programs give
//! theirs. None is a user's file.

use openrecord_application::ports::scene_import::{
    ImportLoss, ImportNote, NoOtherProgramDevices, OtherProgram, OtherProgramDevices, SceneImport,
};
use openrecord_application::ports::scene_report::ImportState;
use openrecord_domain::scene::{BlendMode, ItemContent, Scene, SceneItem, SourceFilter};
use openrecord_domain::source::{BrowserPage, CaptureTarget, SourceKind};
use serde_json::{json, Value};

use super::{read, ImportProblem};

/// A computer that has everything it is asked for.
struct Everything;

impl OtherProgramDevices for Everything {
    fn display(&self, interface: &str) -> Option<CaptureTarget> {
        target("display", interface)
    }

    fn camera(&self, interface: &str) -> Option<CaptureTarget> {
        target("camera", interface)
    }

    fn window(&self, title: &str, class: &str, image: &str) -> Option<CaptureTarget> {
        target(&format!("{image}/{class}"), title)
    }

    fn game(&self) -> Option<CaptureTarget> {
        target("game", "game")
    }
}

#[allow(clippy::unnecessary_wraps)] // as the port gives it
fn target(key: &str, label: &str) -> Option<CaptureTarget> {
    Some(CaptureTarget {
        key: key.to_owned(),
        label: label.to_owned(),
    })
}

pub(super) fn import(file: &Value) -> SceneImport {
    read(&serde_json::to_vec(file).unwrap(), &Everything).expect("a collection")
}

pub(super) fn item(uuid: &str, change: Value) -> Value {
    let mut item = json!({
        "source_uuid": uuid, "visible": true, "locked": false, "rot": 0.0, "align": 5,
        "pos": {"x": 0.0, "y": 0.0}, "scale": {"x": 1.0, "y": 1.0}, "bounds_type": 0,
        "bounds": {"x": 0.0, "y": 0.0}, "bounds_align": 0,
        "crop_left": 0, "crop_top": 0, "crop_right": 0, "crop_bottom": 0,
        "blend_type": "normal", "scale_filter": "disable"
    });
    let Value::Object(change) = change else {
        unreachable!()
    };
    item.as_object_mut().unwrap().extend(change);
    item
}

pub(super) fn scene(name: &str, items: &Value) -> Value {
    json!({"id": "scene", "uuid": format!("s-{name}"), "name": name, "settings": {"items": items}})
}

pub(super) fn source(uuid: &str, id: &str, settings: &Value) -> Value {
    json!({"id": id, "uuid": uuid, "name": format!("The {uuid}"), "settings": settings})
}

pub(super) fn obs(size: (u32, u32), order: &[&str], sources: &[Value]) -> Value {
    json!({
        "name": "Show", "current_scene": order.last(),
        "resolution": {"x": size.0, "y": size.1},
        "scene_order": order.iter().map(|name| json!({"name": name})).collect::<Vec<_>>(),
        "sources": sources, "groups": []
    })
}

fn only(import: &SceneImport) -> &Scene {
    let [scene] = import.document.collection.scenes() else {
        panic!("one scene")
    };
    scene
}

fn kind<'a>(import: &'a SceneImport, item: &SceneItem) -> &'a SourceKind {
    let ItemContent::Source(id) = item.content else {
        panic!("a source")
    };
    let sources = import.document.collection.sources();
    &sources.iter().find(|source| source.id == id).unwrap().kind
}

fn near(a: f32, b: f32) {
    assert!((a - b).abs() < 0.01, "{a} is not {b}");
}

#[test]
fn scenes_come_in_their_order_with_the_one_that_was_shown() {
    let file = obs(
        (1920, 1080),
        &["Game", "Talk"],
        &[
            scene("Talk", &json!([item("s-Game", json!({}))])),
            scene("Game", &json!([item("c", json!({}))])),
            source(
                "c",
                "color_source_v3",
                &json!({"color": 0xFF33_2211_u32, "width": 10, "height": 20}),
            ),
        ],
    );
    let import = import(&file);
    assert_eq!(import.program, Some(OtherProgram::ObsStudio));
    assert_eq!(import.notes, []);
    let collection = &import.document.collection;
    assert_eq!(collection.name(), "Show");
    let names: Vec<&str> = collection
        .scenes()
        .iter()
        .map(|s| s.name.as_str())
        .collect();
    assert_eq!(names, ["Game", "Talk"]);
    assert_eq!(import.document.active, Some(collection.scenes()[1].id));
    assert_eq!(
        collection.scenes()[1].items[0].content,
        ItemContent::Scene(collection.scenes()[0].id)
    );
    let SourceKind::Color { rgba, size } = kind(&import, &collection.scenes()[0].items[0]) else {
        panic!("a colour")
    };
    assert_eq!((*rgba, size.width, size.height), (0x1122_33FF, 10, 20));
}

#[test]
fn items_keep_their_place_on_a_canvas_of_another_size() {
    let file = obs(
        (1280, 720),
        &["A"],
        &[
            scene(
                "A",
                &json!([
                    item(
                        "c",
                        json!({"pos": {"x": 640.0, "y": 360.0}, "scale": {"x": 0.5, "y": -0.5},
                                     "rot": 90.0, "align": 0, "crop_left": 7, "visible": false})
                    ),
                    item(
                        "c",
                        json!({"bounds_type": 2, "bounds": {"x": 1280.0, "y": 720.0},
                                     "locked": true, "blend_type": "screen"})
                    ),
                ]),
            ),
            source("c", "color_source", &json!({})),
        ],
    );
    let import = import(&file);
    let items = &only(&import).items;
    let first = &items[0].transform;
    near(first.position.x, 960.0);
    near(first.position.y, 540.0);
    near(first.scale.x, 0.75);
    near(first.scale.y, -0.75);
    near(first.rotation_deg, 90.0);
    assert_eq!(first.crop.left, 7);
    assert!(!items[0].visible);
    let bounds = items[1].transform.bounds.expect("bounds");
    near(bounds.size.x, 1920.0);
    near(bounds.size.y, 1080.0);
    assert!(items[1].locked);
    assert_eq!(items[1].blend, BlendMode::Screen);
    // One source, shown twice.
    assert_eq!(import.document.collection.sources().len(), 1);
}

#[test]
fn a_vertical_canvas_becomes_the_mobile_one() {
    let mut tall = scene(
        "Tall",
        &json!([item(
            "c",
            json!({"scale_ref": {"x": 1080.0, "y": 1920.0}, "pos": {"x": 540.0, "y": 960.0}})
        )]),
    );
    tall["canvas_uuid"] = json!("second");
    let mut file = obs(
        (1920, 1080),
        &["Wide"],
        &[
            tall,
            scene("Wide", &json!([])),
            source("c", "color_source", &json!({})),
        ],
    );
    file["canvases"] = json!([{"info": {"uuid": "second"}}]);
    let import = import(&file);
    let scenes = import.document.collection.scenes();
    assert_eq!(scenes[0].name, "Wide");
    assert_eq!(scenes[1].items, []);
    let mobile = scenes[1].mobile_items.as_ref().expect("a mobile canvas");
    near(mobile[0].transform.position.x, 540.0);
    near(mobile[0].transform.position.y, 960.0);
}

#[test]
fn a_group_keeps_its_members_and_its_place() {
    let mut file = obs(
        (1920, 1080),
        &["A"],
        &[
            scene(
                "A",
                &json!([
                    item("g", json!({"pos": {"x": 100.0, "y": 50.0}})),
                    item("c", json!({"group_item_backup": true})),
                ]),
            ),
            source("c", "color_source", &json!({})),
        ],
    );
    file["groups"] = json!([{"id": "group", "uuid": "g", "name": "Together", "settings":
        {"cx": 200, "cy": 100, "items": [item("c", json!({"pos": {"x": 5.0, "y": 6.0}}))]}}]);
    let import = import(&file);
    let [group] = only(&import).items.as_slice() else {
        panic!("the copy of the member is not an item")
    };
    assert_eq!(group.name.as_deref(), Some("Together"));
    near(group.transform.position.x, 100.0);
    let ItemContent::Group(members) = &group.content else {
        panic!("a group")
    };
    near(members[0].transform.position.x, 5.0);
}

#[test]
fn captures_are_found_or_said_to_be_chosen_again() {
    let file = obs(
        (1920, 1080),
        &["A"],
        &[
            scene(
                "A",
                &json!([
                    item("d", json!({})),
                    item("w", json!({})),
                    item("g", json!({})),
                    item("v", json!({})),
                    item("m", json!({})),
                    item("x", json!({})),
                ]),
            ),
            source(
                "d",
                "monitor_capture",
                &json!({"monitor_id": r"\\?\DISPLAY#one"}),
            ),
            source(
                "w",
                "window_capture",
                &json!({"window": "A#3A B:Class#22 1:app.exe"}),
            ),
            source("g", "game_capture", &json!({})),
            source(
                "v",
                "dshow_input",
                &json!({"video_device_id": r"Cam:\\?\usb#22vid"}),
            ),
            source(
                "m",
                "wasapi_input_capture",
                &json!({"device_id": "private-device"}),
            ),
            source("x", "a_plugin_source", &json!({})),
        ],
    );
    let found = import(&file);
    let items = &only(&found).items;
    assert_eq!(items.len(), 4, "the sound and the unknown one are left out");
    let SourceKind::Window { target, .. } = kind(&found, &items[1]) else {
        panic!("a window")
    };
    let target = target.as_ref().unwrap();
    assert_eq!(
        (target.key.as_str(), target.label.as_str()),
        ("app.exe/Class# 1", "A: B")
    );
    let SourceKind::VideoDevice { device, .. } = kind(&found, &items[3]) else {
        panic!("a camera")
    };
    assert_eq!(device.as_ref().unwrap().label, r"\\?\usb#vid");
    let note = |name: &str, loss| ImportNote {
        name: name.to_owned(),
        loss,
    };
    let left_out = [
        note("The m", ImportLoss::Sound),
        note("The x", ImportLoss::Unknown),
    ];
    assert_eq!(found.notes, left_out);

    let bytes = serde_json::to_vec(&file).unwrap();
    let elsewhere = read(&bytes, &NoOtherProgramDevices).unwrap();
    assert_eq!(only(&elsewhere).items.len(), 4);
    let to_choose = elsewhere
        .notes
        .iter()
        .filter(|note| note.loss == ImportLoss::Target);
    assert_eq!(to_choose.count(), 4);
}

#[test]
fn pages_files_texts_and_filters_keep_their_settings() {
    let mut page = source(
        "p",
        "browser_source",
        &json!({"url": "https://example.com/a", "width": 400, "height": 300, "css": "body{}"}),
    );
    page["filters"] = json!([
        {"id": "chroma_key_filter_v2", "enabled": false, "settings": {"similarity": 400}},
        {"id": "crop_filter", "enabled": true, "settings": {"left": 3, "top": 4}},
        {"id": "some_plugin", "enabled": true, "settings": {}}
    ]);
    let file = obs(
        (1920, 1080),
        &["A"],
        &[
            scene(
                "A",
                &json!([
                    item("p", json!({"crop_left": 1})),
                    item("i", json!({})),
                    item("t", json!({})),
                    item("s", json!({})),
                    item("v", json!({})),
                ]),
            ),
            page,
            source("i", "image_source", &json!({"file": "C:/a.png"})),
            source(
                "t",
                "text_gdiplus_v3",
                &json!({"text": "Hello\nyou", "align": "center"}),
            ),
            source(
                "s",
                "ffmpeg_source",
                &json!({"local_file": "C:/a.MP3", "looping": true}),
            ),
            source("v", "ffmpeg_source", &json!({"local_file": "C:/a.mp4"})),
        ],
    );
    let import = import(&file);
    let items = &only(&import).items;
    let SourceKind::Browser(browser) = kind(&import, &items[0]) else {
        panic!("a page")
    };
    let address = BrowserPage::Address("https://example.com/a".to_owned());
    assert_eq!(browser.page, Some(address));
    assert_eq!((browser.size.width, browser.css.as_str()), (400, "body{}"));
    assert!(matches!(
        items[0].filters.as_slice(),
        [SourceFilter::ChromaKey(_)]
    ));
    assert!(items[0].disabled_filters.contains(0));
    assert_eq!(
        (items[0].transform.crop.left, items[0].transform.crop.top),
        (4, 4)
    );
    assert!(
        matches!(kind(&import, &items[1]), SourceKind::Image { file: Some(file) } if file == "C:/a.png")
    );
    assert!(
        matches!(kind(&import, &items[2]), SourceKind::Text { text, .. } if text == "Hello\nyou")
    );
    assert!(matches!(kind(&import, &items[3]), SourceKind::AudioFile(sound) if sound.looping));
    assert!(matches!(kind(&import, &items[4]), SourceKind::VideoFile(_)));
    assert_eq!(
        import.notes,
        [ImportNote {
            name: "The p".to_owned(),
            loss: ImportLoss::Filters
        }]
    );
}

#[test]
fn a_broken_or_hostile_file_costs_only_what_is_wrong_in_it() {
    let long = "é".repeat(5_000);
    let file = obs(
        (0, 0),
        &["Loop", "Loop"],
        &[
            // Two scenes that show each other.
            scene(
                "Loop",
                &json!([
                    item("s-Back", json!({})),
                    item("nothing", json!({})),
                    item(
                        "c",
                        json!({"pos": {"x": 1e300, "y": "left"}, "scale": {"x": -1e300, "y": null},
                                 "rot": 1e18, "align": 999, "bounds_type": 77, "crop_left": -5})
                    )
                ]),
            ),
            scene("Back", &json!([item("s-Loop", json!({}))])),
            scene(&long, &json!("none")),
            json!({"id": "scene", "uuid": "s-Loop", "name": "Loop", "settings": 4}),
            source(
                "c",
                "color_source",
                &json!({"width": -4, "height": 1e12, "color": "red"}),
            ),
            json!(null),
            json!([]),
            json!({}),
        ],
    );
    let import = import(&file);
    let scenes = import.document.collection.scenes();
    assert!(scenes.len() >= 3, "{}", scenes.len());
    assert!(scenes.iter().all(|scene| scene.name.chars().count() <= 100));
    assert!(!scenes
        .iter()
        .flat_map(|scene| &scene.items)
        .any(|item| matches!(item.content, ItemContent::Scene(_))));
    assert!(import
        .notes
        .iter()
        .any(|note| note.loss == ImportLoss::Look));

    for bytes in [
        &b"{"[..],
        b"[]",
        b"{}",
        br#"{"sources":[],"scenes":[]}"#,
        b"\xff",
    ] {
        assert_eq!(read(bytes, &Everything).unwrap_err(), ImportProblem::NotOne);
    }
    // Deeper than the parser goes.
    let deep = "[".repeat(100_000);
    assert_eq!(
        read(deep.as_bytes(), &Everything).unwrap_err(),
        ImportProblem::NotOne
    );
}

pub(super) fn streamlabs() -> Value {
    json!({"nodeType": "RootNode", "data": {
        "baseResolutions": {"horizontal": {"baseWidth": 1920, "baseHeight": 1080}},
        "scenes": {"nodeType": "ScenesNode", "items": [
            {"id": "one", "name": "Live", "active": true, "sceneItems": {"items": [
                {"id": "1", "sourceId": "cam", "x": 10, "y": 20, "scaleX": 0.5, "scaleY": 0.5,
                 "crop": {"left": 2}, "visible": true, "sceneNodeType": "item"},
                {"id": "2", "name": "Folder", "sceneNodeType": "folder"},
                {"id": "3", "sourceId": "cam", "x": 1, "y": 2, "display": "vertical"}
            ]}}
        ]},
        "sources": {"nodeType": "SourcesNode", "items": [
            {"id": "cam", "name": "Camera", "type": "dshow_input",
             "settings": {"video_device_id": r"C:\\?\usb"}, "filters": {"items": []}}
        ]}
    }})
}

/// The shape is what is assumed of Streamlabs, not what a file showed.
#[test]
fn a_file_of_the_shape_assumed_of_streamlabs_is_read() {
    let import = import(&streamlabs());
    assert_eq!(import.program, Some(OtherProgram::Streamlabs));
    let scenes = import.document.collection.scenes();
    assert_eq!(import.document.active, Some(scenes[0].id));
    assert_eq!(scenes[0].name, "Live");
    assert_eq!(scenes[0].items.len(), 1, "a folder is no item");
    near(scenes[0].items[0].transform.position.x, 10.0);
    near(scenes[0].items[0].transform.scale.x, 0.5);
    assert_eq!(scenes[0].items[0].transform.crop.left, 2);
    assert_eq!(scenes[1].mobile_items.as_ref().map(Vec::len), Some(1));

    // Another shape is refused, never half read.
    let mut other = streamlabs();
    other["data"]["scenes"]["items"][0]["sceneItems"] = json!([]);
    let bytes = serde_json::to_vec(&other).unwrap();
    assert_eq!(
        read(&bytes, &Everything).unwrap_err(),
        ImportProblem::NotOne
    );
}

/// A real file, named by `OPENRECORD_IMPORT_FILE`: only counts are printed,
/// since what it holds is its owner's.
#[test]
#[ignore = "reads the file named by OPENRECORD_IMPORT_FILE"]
fn a_real_file_is_read() {
    let path = std::env::var_os("OPENRECORD_IMPORT_FILE").expect("a file");
    let import = read(&std::fs::read(path).unwrap(), &NoOtherProgramDevices).expect("read");
    let collection = &import.document.collection;
    println!(
        "{} scenes, {} items, {} sources, {} on Mobile",
        collection.scenes().len(),
        collection
            .scenes()
            .iter()
            .map(|scene| scene.item_count())
            .sum::<usize>(),
        collection.sources().len(),
        collection
            .scenes()
            .iter()
            .filter(|scene| scene.mobile_items.is_some())
            .count(),
    );
    for loss in ImportLoss::ALL {
        let count = import.notes.iter().filter(|note| note.loss == loss).count();
        println!("{loss:?}: {count}");
    }
    for state in ImportState::ALL {
        let count = import.lines.iter().filter(|l| l.state == state).count();
        println!("{state:?}: {count}");
    }
    for line in &import.lines {
        // Identifiers and names of settings are the program's own.
        println!(
            "{:?} {} {:?} {:?}",
            line.thing, line.id, line.reasons, line.settings
        );
    }
}

//! The report of an import (ADR-0457): everything the file holds has a
//! line, and what is lost is named. The files are written by hand.

use openrecord_application::ports::scene_import::{ImportLoss, SceneImport};
use openrecord_application::ports::scene_report::{
    ImportLine, ImportReason, ImportState, ImportedThing,
};
use serde_json::{json, Value};

use super::tests::{import, item, obs, scene, source, streamlabs};

/// The only line called `name` about `thing`.
#[track_caller]
fn line<'a>(import: &'a SceneImport, thing: ImportedThing, name: &str) -> &'a ImportLine {
    let mut found = import
        .lines
        .iter()
        .filter(|line| line.thing == thing && line.name == name);
    let line = found
        .next()
        .unwrap_or_else(|| panic!("no line {name}: {:#?}", import.lines));
    assert!(found.next().is_none(), "{name} is told twice");
    line
}

fn filter(name: &str, id: &str, settings: &Value) -> Value {
    json!({"name": name, "id": id, "enabled": true, "settings": settings})
}

/// A scene that shows one source, changed by `change`.
fn one(source_id: &str, settings: &Value, change: Value, more: &Value) -> SceneImport {
    let mut shown = source("one", source_id, settings);
    let more = more.as_object().cloned().unwrap_or_default();
    shown.as_object_mut().unwrap().extend(more);
    import(&obs(
        (1920, 1080),
        &["A"],
        &[scene("A", &json!([item("one", change)])), shown],
    ))
}

#[test]
fn a_source_brought_whole_is_compatible_and_keeps_its_kind() {
    let import = one(
        "color_source_v3",
        &json!({"width": 5}),
        json!({}),
        &json!({}),
    );
    let told = line(&import, ImportedThing::Source, "The one");
    assert_eq!(told.state, ImportState::Compatible);
    assert_eq!(told.id, "color_source_v3");
    assert_eq!(told.reasons, []);
    let told = line(&import, ImportedThing::Scene, "A");
    assert_eq!(told.state, ImportState::Compatible);
    assert_eq!(import.lines.len(), 2);
}

#[test]
fn an_unknown_kind_and_one_of_a_plugin_keep_their_identifier() {
    let unknown = one("a_plugin_source", &json!({}), json!({}), &json!({}));
    let told = line(&unknown, ImportedThing::Source, "The one");
    assert_eq!(told.state, ImportState::NotSupported);
    assert_eq!((told.id.as_str(), &told.plugin), ("a_plugin_source", &None));

    let ndi = one("ndi_source", &json!({"secret": "x"}), json!({}), &json!({}));
    let told = line(&ndi, ImportedThing::Source, "The one");
    assert_eq!(told.state, ImportState::PluginNeeded);
    assert_eq!(told.id, "ndi_source");
    let plugin = told.plugin.as_ref().expect("a plugin");
    assert_eq!(plugin.as_str(), "studio.openrecord.network");
}

#[test]
fn what_no_scene_shows_is_told() {
    let mut unused = source("spare", "image_source", &json!({"file": "C:/a.png"}));
    unused["filters"] = json!([filter("Key", "chroma_key_filter_v2", &json!({}))]);
    let mut file = obs((1920, 1080), &["A"], &[scene("A", &json!([])), unused]);
    file["groups"] = json!([{"id": "group", "uuid": "g", "name": "Alone", "settings": {}}]);
    let import = import(&file);
    assert_eq!(import.document.collection.sources().len(), 0);
    let told = line(&import, ImportedThing::Source, "The spare");
    assert_eq!(told.state, ImportState::NotSupported);
    assert_eq!(told.reasons, [ImportReason::Unused]);
    let told = line(&import, ImportedThing::Group, "Alone");
    assert_eq!(told.reasons, [ImportReason::Unused]);
    let told = line(&import, ImportedThing::Filter, "Key");
    assert_eq!(told.reasons, [ImportReason::OwnerLeftOut]);
    assert_eq!(told.of.as_deref(), Some("The spare"));
}

#[test]
fn an_item_whose_source_is_missing_is_told_once() {
    let gone = item("nowhere", json!({"name": "Old logo"}));
    let file = obs(
        (1920, 1080),
        &["A", "B"],
        &[
            scene("A", &json!([gone.clone()])),
            scene("B", &json!([gone])),
        ],
    );
    let import = import(&file);
    let told = line(&import, ImportedThing::Source, "Old logo");
    assert_eq!(told.state, ImportState::NotSupported);
    assert_eq!(told.reasons, [ImportReason::Missing]);
}

#[test]
fn filters_of_a_scene_and_of_a_group_are_told() {
    let mut shown = scene("A", &json!([item("g", json!({}))]));
    shown["filters"] = json!([filter("Tint", "color_filter_v2", &json!({}))]);
    let mut file = obs((1920, 1080), &["A"], &[shown]);
    file["groups"] = json!([{"id": "group", "uuid": "g", "name": "Together",
        "filters": [filter("Soft", "obs_composite_blur", &json!({}))],
        "settings": {"items": []}}]);
    let import = import(&file);
    for (name, owner) in [("Tint", "A"), ("Soft", "Together")] {
        let told = line(&import, ImportedThing::Filter, name);
        assert_eq!(told.state, ImportState::NotSupported, "{name}");
        assert_eq!(told.reasons, [ImportReason::NotOnSource], "{name}");
        assert_eq!(told.of.as_deref(), Some(owner));
    }
    // The message after the import says it too.
    let filters = import
        .notes
        .iter()
        .filter(|note| note.loss == ImportLoss::Filters);
    assert_eq!(filters.count(), 2);
}

#[test]
fn how_a_nested_scene_was_drawn_is_told() {
    let change = json!({"blend_type": "screen", "scale_filter": "point",
        "show_transition": {"id": "fade_transition", "duration": 300}});
    let file = obs(
        (1920, 1080),
        &["In", "Out", "Plain"],
        &[
            scene("In", &json!([])),
            scene("Out", &json!([item("s-In", change)])),
            scene(
                "Plain",
                &json!([item("s-Out", json!({"show_transition": {"duration": 0}}))]),
            ),
        ],
    );
    let import = import(&file);
    let told = line(&import, ImportedThing::Scene, "In");
    assert_eq!(told.state, ImportState::Partly);
    assert_eq!(
        told.reasons,
        [
            ImportReason::Blend,
            ImportReason::Scaling,
            ImportReason::ItemTransition
        ]
    );
    let told = line(&import, ImportedThing::Scene, "Out");
    assert_eq!(told.state, ImportState::Compatible);
}

#[test]
fn the_font_of_a_text_and_the_settings_not_read_are_told() {
    let settings = json!({"text": "Hi", "font": {"face": "Arial"}, "bk_opacity": 95,
        "chatlog": false, "extents": true});
    let import = one("text_gdiplus_v2", &settings, json!({}), &json!({}));
    let told = line(&import, ImportedThing::Source, "The one");
    assert_eq!(told.state, ImportState::Partly);
    assert_eq!(told.reasons, [ImportReason::Settings, ImportReason::Font]);
    assert_eq!(told.settings, ["bk_opacity", "extents"]);
}

#[test]
fn each_filter_says_what_becomes_of_it() {
    let mut off = filter("Off", "crop_filter", &json!({"left": 9}));
    off["enabled"] = json!(false);
    let mut key_off = filter("Key", "chroma_key_filter_v2", &json!({"similarity": 300}));
    key_off["enabled"] = json!(false);
    let filters = json!({"filters": [
        off,
        filter("Edges", "crop_filter", &json!({"left": 3})),
        filter("Place", "crop_filter", &json!({"relative": false, "cx": 5})),
        key_off,
        filter("Tint", "color_filter_v2", &json!({"gamma": 0.2})),
        filter("Shape", "mask_filter_v2", &json!({"type": "mask_alpha_filter.effect"})),
        filter("Add", "mask_filter_v2", &json!({"type": "blend_add_filter.effect"})),
        filter("Gate", "noise_gate_filter", &json!({})),
        filter("Glow", "obs_glow_filter", &json!({})),
        filter("Odd", "some_filter", &json!({}))
    ]});
    let import = one("image_source", &json!({}), json!({}), &filters);
    let expected: [(&str, ImportState, &[ImportReason]); 10] = [
        ("Off", ImportState::NotSupported, &[ImportReason::CropOff]),
        ("Edges", ImportState::Converted, &[]),
        (
            "Place",
            ImportState::NotSupported,
            &[ImportReason::CropBySize],
        ),
        ("Key", ImportState::Compatible, &[]),
        ("Tint", ImportState::Partly, &[ImportReason::Strength]),
        ("Shape", ImportState::Compatible, &[]),
        ("Add", ImportState::NotSupported, &[ImportReason::MaskKind]),
        (
            "Gate",
            ImportState::NotSupported,
            &[ImportReason::SoundEffect],
        ),
        ("Glow", ImportState::PluginNeeded, &[]),
        ("Odd", ImportState::NotSupported, &[]),
    ];
    for (name, state, reasons) in expected {
        let told = line(&import, ImportedThing::Filter, name);
        assert_eq!((told.state, &*told.reasons), (state, reasons), "{name}");
        assert_eq!(told.of.as_deref(), Some("The one"));
    }
    let id = |name| line(&import, ImportedThing::Filter, name).id.clone();
    assert_eq!(
        (id("Odd"), id("Glow")),
        ("some_filter".into(), "obs_glow_filter".into())
    );
    let shown = &import.document.collection.scenes()[0].items[0];
    assert_eq!(shown.transform.crop.left, 3);
    assert_eq!(shown.filters.len(), 3);
    assert!(shown.disabled_filters.contains(0));
}

#[test]
fn more_filters_than_an_item_holds_are_told() {
    let many: Vec<Value> = (0..20)
        .map(|index| filter(&format!("F{index}"), "chroma_key_filter", &json!({})))
        .collect();
    let import = one(
        "image_source",
        &json!({}),
        json!({}),
        &json!({"filters": many}),
    );
    let kept = import.document.collection.scenes()[0].items[0]
        .filters
        .len();
    let told = import
        .lines
        .iter()
        .filter(|line| line.reasons == [ImportReason::TooMany]);
    assert_eq!(told.count(), 20 - kept);
}

#[test]
fn sounds_volumes_and_devices_are_told() {
    let loud = json!({"volume": 0.5, "muted": false});
    let import_one = one(
        "ffmpeg_source",
        &json!({"local_file": "C:/a.mp4"}),
        json!({}),
        &loud,
    );
    let told = line(&import_one, ImportedThing::Source, "The one");
    assert_eq!(told.reasons, [ImportReason::Volume]);

    let mut file = obs((1920, 1080), &["A"], &[scene("A", &json!([]))]);
    file["AuxAudioDevice1"] = json!({"id": "wasapi_input_capture", "uuid": "m",
        "name": "Mic/Aux", "settings": {"device_id": "private"}, "volume": 0.3,
        "filters": [filter("Quiet", "noise_suppress_filter_v2", &json!({}))]});
    let import = import(&file);
    let told = line(&import, ImportedThing::Source, "Mic/Aux");
    assert_eq!(told.state, ImportState::NotSupported);
    assert_eq!(told.reasons, [ImportReason::Sound]);
    let told = line(&import, ImportedThing::Filter, "Quiet");
    assert_eq!(told.reasons, [ImportReason::OwnerLeftOut]);
    assert!(!format!("{:?}", import.lines).contains("private"));
}

#[test]
fn shortcuts_transitions_and_scripts_are_told_only_when_there_are_some() {
    let mut shown = scene("A", &json!([]));
    shown["hotkeys"] = json!({"OBSBasic.SelectScene": []});
    let mut file = obs((1920, 1080), &["A"], &[shown]);
    file["transitions"] = json!([]);
    file["quick_transitions"] = json!([{"name": "Cut", "duration": 300, "hotkeys": []}]);
    file["modules"] = json!({"scripts-tool": []});
    assert_eq!(import(&file).lines.len(), 1, "only the scene");

    file["sources"][0]["hotkeys"] = json!({"OBSBasic.SelectScene": [{"key": "OBS_KEY_F1"}]});
    file["transitions"] = json!([{"name": "Swoosh", "id": "a_transition"}]);
    file["modules"] = json!({"scripts-tool": [{"path": "C:/Users/someone/clock.lua"}]});
    let import = import(&file);
    for (thing, name, id) in [
        (ImportedThing::Shortcuts, "A", ""),
        (ImportedThing::Transition, "Swoosh", "a_transition"),
        (ImportedThing::Script, "clock.lua", ""),
    ] {
        let told = line(&import, thing, name);
        assert_eq!(told.state, ImportState::NotSupported);
        assert_eq!(told.reasons, [ImportReason::NeverBrought]);
        assert_eq!(told.id, id);
    }
    assert!(!format!("{:?}", import.lines).contains("someone"));
    // The message after the import is about scenes: it stays as it was.
    assert_eq!(import.notes, []);
}

#[test]
fn scenes_past_the_most_and_circles_are_told() {
    use openrecord_domain::scene::limits::MAX_SCENES;
    let names: Vec<String> = (0..=MAX_SCENES).map(|index| format!("S{index}")).collect();
    let order: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut scenes: Vec<Value> = names.iter().map(|name| scene(name, &json!([]))).collect();
    let last = json!([item(&format!("s-S{MAX_SCENES}"), json!({}))]);
    scenes[0] = scene("S0", &last);
    let many = import(&obs((1920, 1080), &order, &scenes));
    let told = line(&many, ImportedThing::Scene, &format!("S{MAX_SCENES}"));
    assert_eq!(told.reasons, [ImportReason::TooMany]);
    assert_eq!(told.state, ImportState::NotSupported);
    assert_eq!(many.lines.len(), MAX_SCENES + 1, "it is not said missing");

    let circle = obs(
        (1920, 1080),
        &["A", "B"],
        &[
            scene("A", &json!([item("s-B", json!({}))])),
            scene("B", &json!([item("s-A", json!({}))])),
        ],
    );
    let circle = import(&circle);
    let told = line(&circle, ImportedThing::Scene, "A");
    assert_eq!(told.reasons, [ImportReason::Nested]);
}

#[test]
fn an_identifier_and_a_name_are_not_trusted() {
    let mut odd = source("one", &format!("bad\n{}", "x".repeat(9_000)), &json!({}));
    odd["name"] = json!(format!("a\u{7}{}", "y".repeat(9_000)));
    let scenes = [scene("A", &json!([item("one", json!({}))])), odd];
    let import = import(&obs((1920, 1080), &["A"], &scenes));
    let told = import.lines.last().expect("a line");
    for said in [&told.id, &told.name] {
        assert!(said.chars().count() <= 100);
        assert!(!said.chars().any(char::is_control));
    }
}

#[test]
fn folders_of_streamlabs_are_told_and_nothing_is_claimed_of_the_rest() {
    let import = import(&streamlabs());
    let told = line(&import, ImportedThing::Scene, "Live");
    assert_eq!(told.reasons, [ImportReason::Folders]);
    assert!(import
        .lines
        .iter()
        .all(|line| matches!(line.thing, ImportedThing::Scene | ImportedThing::Source)));
}

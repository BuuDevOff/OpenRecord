//! Blend modes and filters in the file (ADR-0127), filters switched off
//! (version 3, ADR-0144), and version 1 and 2 files read through their
//! migrations.

use openrecord_domain::scene::EffectProblem;
use serde_json::{json, Value};

use super::*;
use crate::scenes::fixture::{source_item, MARKER};

/// A version 1 file as an earlier build wrote it: a colour source placed
/// once at the root and once in a group, and an empty nested scene.
const V1_FILE: &str = r##"{
  "format": "openrecord.scenes",
  "version": 1,
  "next_id": 8,
  "active_scene": 1,
  "collection": {
    "name": "Show",
    "sources": [
      { "id": 2, "name": "Color",
        "kind": { "type": "color", "rgba": "#7c3aedff", "width": 320, "height": 180 } }
    ],
    "scenes": [
      { "id": 1, "name": "Main", "items": [
        { "id": 3, "name": null, "visible": true, "locked": false,
          "transform": { "position": { "x": 10.0, "y": -0.0 }, "alignment": "top_left",
            "scale": { "x": 1.0, "y": 1.0 }, "rotation_deg": 0.0,
            "crop": { "left": 0, "top": 0, "right": 0, "bottom": 0 }, "bounds": null },
          "content": { "type": "source", "source": 2 } },
        { "id": 4, "name": "Group", "visible": false, "locked": true,
          "transform": { "position": { "x": 0.0, "y": 0.0 }, "alignment": "top_left",
            "scale": { "x": 2.0, "y": 2.0 }, "rotation_deg": 0.0,
            "crop": { "left": 0, "top": 0, "right": 0, "bottom": 0 }, "bounds": null },
          "content": { "type": "group", "items": [
            { "id": 5, "name": null, "visible": true, "locked": false,
              "transform": { "position": { "x": 1.0, "y": 2.0 }, "alignment": "center",
                "scale": { "x": 0.5, "y": 0.5 }, "rotation_deg": 15.0,
                "crop": { "left": 1, "top": 2, "right": 3, "bottom": 4 }, "bounds": null },
              "content": { "type": "source", "source": 2 } }
          ] } },
        { "id": 6, "name": null, "visible": true, "locked": false,
          "transform": { "position": { "x": 0.0, "y": 0.0 }, "alignment": "top_left",
            "scale": { "x": 1.0, "y": 1.0 }, "rotation_deg": 0.0,
            "crop": { "left": 0, "top": 0, "right": 0, "bottom": 0 }, "bounds": null },
          "content": { "type": "scene", "scene": 7 } }
      ] },
      { "id": 7, "name": "Empty", "items": [] }
    ]
  }
}
"##;

fn color_source() -> Source {
    Source::new(
        SourceId::from_raw(2),
        "Color",
        SourceKind::Color {
            rgba: 0x7C3A_EDFF,
            size: Size::new(320, 180),
        },
    )
}

/// Every blend mode and every filter, with values whose `f32` bits must
/// survive: `-0.0`, a third, and the ends of the ranges; the chroma key
/// of the first item is switched off.
fn effects_document() -> SceneDocument {
    let correction = ColorCorrection {
        brightness: -0.0,
        contrast: 1.0 / 3.0,
        saturation: 4.0,
        gamma: 0.1,
        hue_shift_degrees: -180.0,
        opacity: 1.0,
    };
    let key = ChromaKey {
        key: [0x0a, 0xb1, 0xFF],
        similarity: 0.123_456_79,
        smoothness: 0.0,
        spill: 1.0,
    };
    let items = vec![
        SceneItem {
            blend: BlendMode::Multiply,
            filters: vec![
                SourceFilter::ColorCorrection(correction),
                SourceFilter::ChromaKey(key),
                SourceFilter::ImageMask(ImageMask {
                    file: Some(format!("C:\\masks\\\"oval\" é {MARKER}.png")),
                    channel: MaskChannel::Luma,
                    invert: true,
                }),
                SourceFilter::ImageMask(ImageMask::default()),
            ],
            disabled_filters: DisabledFilters::from_bits(0b10),
            ..source_item(3, 2)
        },
        SceneItem {
            blend: BlendMode::Additive,
            ..source_item(4, 2)
        },
        SceneItem::new(
            SceneItemId::from_raw(5),
            ItemContent::Group(vec![SceneItem {
                blend: BlendMode::Screen,
                filters: vec![SourceFilter::ChromaKey(ChromaKey::default())],
                ..source_item(6, 2)
            }]),
        ),
    ];
    let collection = SceneCollection::from_parts(
        "Effects".into(),
        vec![color_source()],
        vec![Scene {
            id: SceneId::from_raw(1),
            name: "Main".into(),
            items,
            mobile_items: None,
        }],
    )
    .unwrap();
    SceneDocument {
        collection,
        active: Some(SceneId::from_raw(1)),
        next_id: 7,
    }
}

/// The `f32` bits of every filter parameter of `document`.
fn filter_bits(document: &SceneDocument) -> Vec<u32> {
    let mut bits = Vec::new();
    for scene in document.collection.scenes() {
        for item in scene.walk() {
            for filter in &item.filters {
                match filter {
                    SourceFilter::ColorCorrection(c) => bits.extend(
                        [
                            c.brightness,
                            c.contrast,
                            c.saturation,
                            c.gamma,
                            c.hue_shift_degrees,
                            c.opacity,
                        ]
                        .map(f32::to_bits),
                    ),
                    SourceFilter::ChromaKey(k) => {
                        bits.extend([k.similarity, k.smoothness, k.spill].map(f32::to_bits));
                    }
                    SourceFilter::ImageMask(_) | SourceFilter::Plugin(_) => {}
                }
            }
        }
    }
    bits
}

#[test]
fn a_version_1_file_loads_with_normal_blend_and_no_filter() {
    let decoded = decode(V1_FILE.as_bytes()).unwrap();
    assert_eq!(decoded.migrated_from, Some(1));
    let document = decoded.document;
    let items: Vec<&SceneItem> = document.collection.scenes()[0].walk().collect();
    assert_eq!(
        items.iter().map(|item| item.id.get()).collect::<Vec<_>>(),
        [3, 4, 5, 6]
    );
    for item in &items {
        assert_eq!(item.blend, BlendMode::Normal);
        assert_eq!(item.filters, Vec::new());
    }
    // Everything else reads as it did.
    assert_eq!(
        items[0].transform.position.y.to_bits(),
        (-0.0_f32).to_bits()
    );
    assert!(!items[1].visible && items[1].locked);
    assert_eq!(items[2].transform.crop.bottom, 4);
    assert_eq!(document.next_id, 8);
    assert_eq!(document.active, Some(SceneId::from_raw(1)));

    // Written again, it is a current file that reads back the same.
    let bytes = encode(&document).unwrap();
    let value: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["version"], VERSION);
    let main = &value["collection"]["scenes"][0]["items"];
    for item in [
        &main[0],
        &main[1],
        &main[1]["content"]["items"][0],
        &main[2],
    ] {
        assert_eq!(item["blend"], "normal");
        assert_eq!(item["filters"], json!([]));
    }
    let again = decode(&bytes).unwrap();
    assert_eq!(again.migrated_from, None);
    assert_eq!(again.document, document);
}

#[test]
fn a_version_1_file_that_breaks_an_invariant_is_still_refused() {
    let looped = V1_FILE.replace("\"scene\": 7", "\"scene\": 1");
    assert_eq!(
        decode(looped.as_bytes()),
        Err(DecodeError::Invalid(Some(SceneError::Cycle)))
    );
    let no_scenes = V1_FILE.replace("\"scenes\": [", "\"scenez\": [");
    assert_eq!(
        decode(no_scenes.as_bytes()),
        Err(DecodeError::Invalid(None))
    );
}

#[test]
fn blend_modes_and_filters_round_trip_bit_for_bit() {
    let document = effects_document();
    let bytes = encode(&document).unwrap();
    let back = decode(&bytes).unwrap();
    assert_eq!(back.migrated_from, None);
    assert_eq!(back.document, document);
    assert_eq!(filter_bits(&back.document), filter_bits(&document));
    assert!(filter_bits(&document).contains(&(-0.0_f32).to_bits()));
    assert_eq!(encode(&back.document).unwrap(), bytes);
}

#[test]
fn blend_modes_and_filters_are_spelled_as_documented() {
    let value: Value = serde_json::from_slice(&encode(&effects_document()).unwrap()).unwrap();
    let items = &value["collection"]["scenes"][0]["items"];
    assert_eq!(items[0]["blend"], "multiply");
    assert_eq!(items[1]["blend"], "additive");
    assert_eq!(items[2]["blend"], "normal");
    assert_eq!(items[2]["filters"], json!([]));
    assert_eq!(items[2]["content"]["items"][0]["blend"], "screen");
    let filters = &items[0]["filters"];
    assert_eq!(filters[0]["type"], "color_correction");
    assert_eq!(
        filters[0]["brightness"].as_f64().map(f64::to_bits),
        Some((-0.0_f64).to_bits())
    );
    assert_eq!(filters[0]["gamma"], json!(0.1));
    assert_eq!(filters[0]["hue_shift_deg"], json!(-180.0));
    assert_eq!(filters[0]["opacity"], json!(1.0));
    assert_eq!(
        filters[1],
        json!({
            "type": "chroma_key",
            "enabled": false,
            "key": "#0ab1ff",
            "similarity": 0.123_456_79,
            "smoothness": 0.0,
            "spill": 1.0,
        })
    );
    assert_eq!(filters[0]["enabled"], true);
    assert_eq!(filters[2]["type"], "image_mask");
    assert_eq!(filters[2]["channel"], "luma");
    assert_eq!(filters[2]["invert"], true);
    assert_eq!(
        filters[3],
        json!({
            "type": "image_mask",
            "enabled": true,
            "file": null,
            "channel": "alpha",
            "invert": false,
        })
    );
}

/// Item `index` of the first scene of a file.
fn item(value: &mut Value, index: usize) -> &mut serde_json::Map<String, Value> {
    value["collection"]["scenes"][0]["items"][index]
        .as_object_mut()
        .unwrap()
}

/// The effects document's file, changed by `change`.
fn changed(change: impl FnOnce(&mut Value)) -> Vec<u8> {
    let mut value: Value = serde_json::from_slice(&encode(&effects_document()).unwrap()).unwrap();
    change(&mut value);
    serde_json::to_vec(&value).unwrap()
}

#[test]
fn malformed_effects_are_not_valid() {
    let invalid = DecodeError::Invalid(None);
    let effect = |problem| DecodeError::Invalid(Some(SceneError::InvalidEffect(problem)));
    let cases: Vec<(&str, Vec<u8>, DecodeError)> = vec![
        (
            "unknown blend mode",
            changed(|v| {
                item(v, 0).insert("blend".into(), json!("darken"));
            }),
            invalid.clone(),
        ),
        (
            "missing blend mode",
            changed(|v| {
                item(v, 1).remove("blend");
            }),
            invalid.clone(),
        ),
        (
            "missing filters",
            changed(|v| {
                item(v, 1).remove("filters");
            }),
            invalid.clone(),
        ),
        (
            "unknown filter",
            changed(|v| {
                item(v, 1).insert("filters".into(), json!([{ "type": "blur", "radius": 2 }]));
            }),
            invalid.clone(),
        ),
        (
            "short key colour",
            changed(|v| item(v, 0)["filters"][1]["key"] = json!("#0ab1f")),
            invalid.clone(),
        ),
        (
            "key colour with alpha",
            changed(|v| item(v, 0)["filters"][1]["key"] = json!("#0ab1ffff")),
            invalid.clone(),
        ),
        (
            "unknown mask channel",
            changed(|v| item(v, 0)["filters"][2]["channel"] = json!("red")),
            invalid,
        ),
        (
            "missing switch",
            changed(|v| {
                item(v, 0)["filters"][0]
                    .as_object_mut()
                    .unwrap()
                    .remove("enabled");
            }),
            DecodeError::Invalid(None),
        ),
        (
            "switch not a boolean",
            changed(|v| item(v, 0)["filters"][0]["enabled"] = json!(0)),
            DecodeError::Invalid(None),
        ),
        (
            "opacity out of range",
            changed(|v| item(v, 0)["filters"][0]["opacity"] = json!(1.5)),
            effect(EffectProblem::Opacity),
        ),
        (
            "similarity out of range",
            changed(|v| item(v, 0)["filters"][1]["similarity"] = json!(1.5)),
            effect(EffectProblem::Similarity),
        ),
        (
            "a group with a blend mode",
            changed(|v| {
                item(v, 2).insert("blend".into(), json!("screen"));
            }),
            effect(EffectProblem::NotASource),
        ),
        (
            "too many filters",
            changed(|v| {
                let mask = json!({
                    "type": "image_mask",
                    "enabled": true,
                    "file": null,
                    "channel": "alpha",
                    "invert": false,
                });
                item(v, 1).insert("filters".into(), Value::Array(vec![mask; 17]));
            }),
            effect(EffectProblem::TooManyFilters),
        ),
    ];
    for (label, bytes, expected) in cases {
        assert_eq!(decode(&bytes), Err(expected), "{label}");
    }
}

#[test]
fn an_opacity_is_kept_and_a_version_11_file_shows_its_items_whole() {
    let mut value: Value = serde_json::from_slice(&encode(&effects_document()).unwrap()).unwrap();
    let third = 1.0_f32 / 3.0;
    item(&mut value, 0)["filters"][0]["opacity"] = json!(third);
    let faded = decode(&serde_json::to_vec(&value).unwrap()).unwrap();
    let SourceFilter::ColorCorrection(correction) =
        &faded.document.collection.scenes()[0].items[0].filters[0]
    else {
        panic!("a colour correction first");
    };
    assert_eq!(correction.opacity.to_bits(), third.to_bits());
    let again = decode(&encode(&faded.document).unwrap()).unwrap();
    assert_eq!(again.document, faded.document);

    // Version 11 had no opacity.
    value["version"] = json!(11);
    let object = item(&mut value, 0)["filters"][0].as_object_mut().unwrap();
    object.remove("opacity");
    let old = decode(&serde_json::to_vec(&value).unwrap()).unwrap();
    assert_eq!(old.migrated_from, Some(11));
    assert_eq!(old.document, effects_document());
}

#[test]
fn a_version_1_file_on_disk_is_kept_beside_its_first_save() {
    use openrecord_application::ports::scenes::SceneCollectionRepository;

    let dir = crate::test_support::TempDir::new("scenes-v1-effects");
    let path = dir.path().join(crate::paths::SCENES_FILE);
    std::fs::write(&path, V1_FILE).unwrap();
    let opened = crate::scenes::JsonSceneRepository::open(&path).unwrap();
    assert_eq!(opened.migrated_from, Some(1));
    let repository = opened.repository;
    let document = repository.load().unwrap().unwrap();
    assert_eq!(document, decode(V1_FILE.as_bytes()).unwrap().document);
    // Opening wrote nothing; the first save keeps the original.
    assert_eq!(std::fs::read_to_string(&path).unwrap(), V1_FILE);
    repository.save(&effects_document()).unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.path().join("scenes.json.v1")).unwrap(),
        V1_FILE
    );
    let value: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(value["version"], VERSION);
    assert_eq!(repository.load().unwrap(), Some(effects_document()));
}

/// The effects document as a version 2 file: no `enabled` in any filter.
fn version_2_file() -> Vec<u8> {
    fn strip(items: &mut Value) {
        for item in items.as_array_mut().unwrap() {
            for filter in item["filters"].as_array_mut().unwrap() {
                filter.as_object_mut().unwrap().remove("enabled");
            }
            if let Some(members) = item["content"].get_mut("items") {
                strip(members);
            }
        }
    }
    changed(|v| {
        v["version"] = json!(2);
        strip(&mut v["collection"]["scenes"][0]["items"]);
    })
}

#[test]
fn a_version_2_file_loads_with_every_filter_switched_on() {
    let bytes = version_2_file();
    let text = String::from_utf8(bytes.clone()).unwrap();
    assert!(!text.contains("enabled"), "{text}");
    let decoded = decode(&bytes).unwrap();
    assert_eq!(decoded.migrated_from, Some(2));
    let mut expected = effects_document();
    let host = SceneId::from_raw(1);
    let first = SceneItemId::from_raw(3);
    let filters = expected
        .collection
        .item(host, first)
        .unwrap()
        .filters
        .clone();
    expected
        .collection
        .set_item_filter_chain(host, first, filters, DisabledFilters::NONE)
        .unwrap();
    assert_eq!(decoded.document, expected);
    assert_eq!(filter_bits(&decoded.document), filter_bits(&expected));
    // The group member's filter is switched on too.
    let member = decoded
        .document
        .collection
        .item(host, SceneItemId::from_raw(6))
        .unwrap();
    assert_eq!(member.filters.len(), 1);
    assert!(member.disabled_filters.is_none());
    // A version 2 file whose filter is not an object is not valid.
    let mut value: Value = serde_json::from_slice(&bytes).unwrap();
    value["collection"]["scenes"][0]["items"][0]["filters"][0] = json!(7);
    assert_eq!(
        decode(&serde_json::to_vec(&value).unwrap()),
        Err(DecodeError::Invalid(None))
    );
}

#[test]
fn a_switched_off_filter_round_trips_and_a_switch_past_the_chain_is_refused() {
    let document = effects_document();
    let back = decode(&encode(&document).unwrap()).unwrap().document;
    let first = back
        .collection
        .item(SceneId::from_raw(1), SceneItemId::from_raw(3))
        .unwrap();
    assert!(first.disabled_filters.contains(1));
    assert!(!first.disabled_filters.contains(0));
    assert_eq!(back, document);
}

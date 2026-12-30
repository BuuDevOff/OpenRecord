use openrecord_domain::scene::{Limit, NameProblem, SourceProblem, TransformProblem};
use serde_json::{json, Value};

use super::*;
use crate::scenes::fixture::{
    float_bits, rich_document, small_document, source_item, transforms, v0_file, v0_to_v1,
    XorShift, TEST_MIGRATIONS,
};

fn to_value(document: &SceneDocument) -> Value {
    serde_json::from_slice(&encode(document).unwrap()).unwrap()
}

/// The small document's file, changed by `change`.
fn changed(change: impl FnOnce(&mut Value)) -> Vec<u8> {
    let mut value = to_value(&small_document());
    change(&mut value);
    serde_json::to_vec(&value).unwrap()
}

fn decoded(bytes: &[u8]) -> SceneDocument {
    let decoded = decode(bytes).unwrap();
    assert_eq!(decoded.migrated_from, None);
    decoded.document
}

#[test]
fn a_rich_document_round_trips_exactly() {
    let document = rich_document();
    let bytes = encode(&document).unwrap();
    assert!(bytes.ends_with(b"}\n"));
    let back = decoded(&bytes);
    assert_eq!(back, document);
    // PartialEq takes -0.0 for 0.0: compare the bits as well.
    let before: Vec<Vec<u32>> = transforms(&document).iter().map(float_bits).collect();
    let after: Vec<Vec<u32>> = transforms(&back).iter().map(float_bits).collect();
    assert_eq!(after, before);
    assert!(before
        .iter()
        .flatten()
        .any(|bits| *bits == (-0.0_f32).to_bits()));
    // Encoding is deterministic.
    assert_eq!(encode(&back).unwrap(), bytes);
}

#[test]
fn the_file_spells_every_field_as_documented() {
    let value = to_value(&rich_document());
    assert_eq!(value["format"], "openrecord.scenes");
    assert_eq!(value["version"], 20);
    assert_eq!(value["next_id"], 100);
    assert_eq!(value["active_scene"], 2);
    let collection = &value["collection"];
    assert_eq!(collection["name"], "Show zq-marker");

    let sources = &collection["sources"];
    assert_eq!(sources[0]["id"], 10);
    assert_eq!(
        sources[0]["kind"],
        json!({
            "type": "display",
            "target": { "key": "display:\\\\.\\DISPLAY1", "label": "Dell U2720Q zq-marker" },
            "cursor": false,
        })
    );
    assert_eq!(
        sources[1]["kind"],
        json!({ "type": "window", "target": null, "cursor": true })
    );
    assert_eq!(sources[2]["kind"]["type"], "video_device");
    assert_eq!(sources[2]["kind"]["device"]["key"], "usb#vid_046d&pid_085e");
    assert_eq!(
        sources[2]["kind"]["mode"],
        json!({ "width": 1280, "height": 720, "fps_num": 30_000, "fps_den": 1_001 })
    );
    assert_eq!(sources[4]["kind"], json!({ "type": "image", "file": null }));
    assert_eq!(
        sources[5]["kind"],
        json!({ "type": "color", "rgba": "#112233ab", "width": 640, "height": 360 })
    );
    assert_eq!(
        sources[6]["kind"],
        json!({
            "type": "text",
            "text": "Line one\nLine \"two\" é 😀 zq-marker",
            "size_px": 48,
            "rgba": "#ffffffff",
            "align": "center",
            "outline": { "width_px": 4, "rgba": "#000000c0" },
        })
    );

    let main = &collection["scenes"][0];
    assert_eq!(main["id"], 1);
    assert_eq!(main["name"], "Main");
    let backdrop = &main["items"][0];
    assert_eq!(backdrop["name"], Value::Null);
    assert_eq!(backdrop["visible"], true);
    assert_eq!(backdrop["locked"], false);
    assert_eq!(
        backdrop["content"],
        json!({ "type": "source", "source": 15 })
    );
    assert_eq!(
        backdrop["transform"],
        json!({
            "position": { "x": 960.0, "y": 540.0 },
            "alignment": "center",
            "scale": { "x": -1.5, "y": 0.25 },
            "rotation_deg": 30.0,
            "crop": { "left": 1, "top": 2, "right": 3, "bottom": 4 },
            "bounds": { "width": 800.5, "height": 450.0, "fit": "contain", "align": "bottom_right" },
        })
    );
    let overlay = &main["items"][1];
    assert_eq!(overlay["content"], json!({ "type": "scene", "scene": 2 }));
    assert_eq!(overlay["visible"], false);
    assert_eq!(overlay["locked"], true);
    let group = &main["items"][2];
    assert_eq!(group["content"]["type"], "group");
    assert_eq!(group["content"]["items"][0]["id"], 23);
    assert_eq!(group["content"]["items"][1]["id"], 24);
    assert_eq!(
        group["content"]["items"][0]["transform"]["position"]["x"]
            .as_f64()
            .map(f64::to_bits),
        Some((-0.0_f64).to_bits())
    );
    let fits: Vec<&Value> = [
        &main["items"][0],
        &group["content"]["items"][1],
        &main["items"][3],
        &collection["scenes"][1]["items"][0],
        &collection["scenes"][1]["items"][1],
    ]
    .iter()
    .map(|item| &item["transform"]["bounds"]["fit"])
    .collect();
    assert_eq!(fits, ["contain", "cover", "stretch", "width", "height"]);
    assert_eq!(collection["scenes"][2]["items"], json!([]));
}

/// Sweep random floats of every magnitude the limits allow, at the root of
/// a scene and inside a group, where serde buffers the values before
/// reading them.
#[test]
fn every_float_reads_back_bit_for_bit() {
    let mut random = XorShift::new(0x5EED_0026);
    let mut checked = 0_usize;
    for round in 0..40_u64 {
        let mut root = Vec::new();
        let mut members = Vec::new();
        for n in 0..450_u64 {
            let mut item = source_item(1000 + n, 2);
            item.transform = Transform {
                position: Vec2::new(random.f32_within(100_000.0), random.f32_within(100_000.0)),
                alignment: Alignment::ALL[usize::try_from(n % 9).unwrap()],
                scale: Vec2::new(random.f32_within(1000.0), random.f32_within(1000.0)),
                rotation_deg: random.f32_within(3600.0),
                crop: Crop::NONE,
                bounds: (n % 2 == 0).then(|| Bounds {
                    size: Vec2::new(random.edge(), random.edge()),
                    fit: BoundsFit::ALL[usize::try_from(n % 5).unwrap()],
                    align: Alignment::Center,
                }),
            };
            if n % 2 == 0 {
                root.push(item);
            } else {
                members.push(item);
            }
        }
        let mut group = SceneItem::new(SceneItemId::from_raw(999), ItemContent::Group(members));
        group.transform.position = Vec2::new(random.f32_within(100_000.0), -0.0);
        group.transform.rotation_deg = random.f32_within(3600.0);
        root.push(group);
        let mut document = small_document();
        let (name, sources, _) = document.collection.into_parts();
        document.collection = SceneCollection::from_parts(
            name,
            sources,
            vec![Scene {
                id: SceneId::from_raw(1),
                name: format!("Sweep {round}"),
                items: root,
                mobile_items: None,
            }],
        )
        .unwrap();
        document.next_id = 2000;

        let back = decoded(&encode(&document).unwrap());
        let before: Vec<Vec<u32>> = transforms(&document).iter().map(float_bits).collect();
        let after: Vec<Vec<u32>> = transforms(&back).iter().map(float_bits).collect();
        assert_eq!(after, before, "round {round}");
        checked += before.iter().map(Vec::len).sum::<usize>();
    }
    assert!(checked > 100_000, "{checked} floats checked");
}

#[test]
fn files_that_are_not_scene_collections_say_so() {
    for bytes in [
        &b""[..],
        b"not json",
        b"[]",
        b"{}",
        b"{\"format\":\"openrecord.destinations\",\"version\":1}",
        b"{\"format\":\"openrecord.scenes\",\"version\":\"1\"}",
        b"{\"format\":\"openrecord.scenes\",\"version\":-1}",
        b"{\"version\":1}",
        b"\xff\xfe{\"format\":\"openrecord.scenes\",\"version\":1}",
    ] {
        assert_eq!(
            decode(bytes),
            Err(DecodeError::NotSceneFile),
            "{}",
            String::from_utf8_lossy(bytes)
        );
    }
}

#[test]
#[allow(clippy::too_many_lines)] // One table of cases.
fn malformed_collections_are_not_valid() {
    let cases: Vec<(&str, Vec<u8>, Option<SceneError>)> = vec![
        (
            "version 0 with no migration",
            changed(|v| v["version"] = json!(0)),
            None,
        ),
        (
            "no collection",
            changed(|v| {
                v.as_object_mut().unwrap().remove("collection");
            }),
            None,
        ),
        (
            "no next_id",
            changed(|v| {
                v.as_object_mut().unwrap().remove("next_id");
            }),
            None,
        ),
        (
            "negative identifier",
            changed(|v| v["collection"]["sources"][0]["id"] = json!(-2)),
            None,
        ),
        (
            "fractional identifier",
            changed(|v| v["collection"]["sources"][0]["id"] = json!(2.5)),
            None,
        ),
        (
            "duplicate identifier",
            changed(|v| v["collection"]["scenes"][0]["items"][0]["id"] = json!(1)),
            Some(SceneError::DuplicateId(1)),
        ),
        (
            "dangling source",
            changed(|v| {
                v["collection"]["scenes"][0]["items"][0]["content"]["source"] = json!(77);
            }),
            Some(SceneError::UnknownSource(SourceId::from_raw(77))),
        ),
        (
            "dangling scene",
            changed(|v| {
                v["collection"]["scenes"][0]["items"][0]["content"] =
                    json!({ "type": "scene", "scene": 77 });
            }),
            Some(SceneError::UnknownScene(SceneId::from_raw(77))),
        ),
        (
            "self-reference",
            changed(|v| {
                v["collection"]["scenes"][0]["items"][0]["content"] =
                    json!({ "type": "scene", "scene": 1 });
            }),
            Some(SceneError::Cycle),
        ),
        (
            "group in a group",
            changed(|v| {
                let mut inner = v["collection"]["scenes"][0]["items"][0].clone();
                inner["id"] = json!(5);
                let mut middle = inner.clone();
                middle["id"] = json!(6);
                middle["content"] = json!({ "type": "group", "items": [inner] });
                let mut outer = middle.clone();
                outer["id"] = json!(7);
                outer["content"] = json!({ "type": "group", "items": [middle] });
                v["collection"]["scenes"][0]["items"] = json!([outer]);
            }),
            Some(SceneError::GroupInGroup),
        ),
        (
            "infinite number",
            changed(|v| {
                v["collection"]["scenes"][0]["items"][0]["transform"]["rotation_deg"] = json!(1e39);
            }),
            Some(SceneError::InvalidTransform(TransformProblem::NotFinite)),
        ),
        (
            "NaN as a string",
            changed(|v| {
                v["collection"]["scenes"][0]["items"][0]["transform"]["rotation_deg"] =
                    json!("NaN");
            }),
            None,
        ),
        (
            "infinity as a string",
            changed(|v| {
                v["collection"]["scenes"][0]["items"][0]["transform"]["scale"]["x"] = json!("inf");
            }),
            None,
        ),
        (
            "position over the limit",
            changed(|v| {
                v["collection"]["scenes"][0]["items"][0]["transform"]["position"]["x"] =
                    json!(100_000.5);
            }),
            Some(SceneError::InvalidTransform(TransformProblem::Position)),
        ),
        (
            "colour size zero",
            changed(|v| v["collection"]["sources"][0]["kind"]["width"] = json!(0)),
            Some(SceneError::InvalidSource(SourceProblem::Size)),
        ),
        (
            "colour size past u32",
            changed(|v| v["collection"]["sources"][0]["kind"]["width"] = json!(4_294_967_296_u64)),
            None,
        ),
        (
            "unknown source kind",
            changed(|v| {
                v["collection"]["sources"][0]["kind"] = json!({ "type": "browser", "url": "x" });
            }),
            None,
        ),
        (
            "unknown content",
            changed(|v| {
                v["collection"]["scenes"][0]["items"][0]["content"] = json!({ "type": "audio" });
            }),
            None,
        ),
        (
            "unknown alignment",
            changed(|v| {
                v["collection"]["scenes"][0]["items"][0]["transform"]["alignment"] =
                    json!("middle");
            }),
            None,
        ),
        (
            "colour without a hash",
            changed(|v| v["collection"]["sources"][0]["kind"]["rgba"] = json!("7c3aedff")),
            None,
        ),
        (
            "colour too short",
            changed(|v| v["collection"]["sources"][0]["kind"]["rgba"] = json!("#7c3aed")),
            None,
        ),
        (
            "colour with a sign",
            changed(|v| v["collection"]["sources"][0]["kind"]["rgba"] = json!("#+7c3aedf")),
            None,
        ),
        (
            "untrimmed name",
            changed(|v| v["collection"]["scenes"][0]["name"] = json!(" Main")),
            Some(SceneError::InvalidName(NameProblem::Untrimmed)),
        ),
        (
            "control character in a name",
            changed(|v| v["collection"]["name"] = json!("Show\u{7}")),
            Some(SceneError::InvalidName(NameProblem::ControlCharacter)),
        ),
        (
            "too many items in a scene",
            changed(|v| {
                let item = v["collection"]["scenes"][0]["items"][0].clone();
                let items: Vec<Value> = (0..1001_u64)
                    .map(|n| {
                        let mut item = item.clone();
                        item["id"] = json!(10 + n);
                        item
                    })
                    .collect();
                v["collection"]["scenes"][0]["items"] = json!(items);
            }),
            Some(SceneError::TooMany(Limit::ItemsInScene)),
        ),
    ];
    for (label, bytes, problem) in cases {
        assert_eq!(
            decode(&bytes),
            Err(DecodeError::Invalid(problem)),
            "{label}"
        );
    }
}

#[test]
fn deeply_nested_groups_stop_at_the_parser_limit() {
    // Far past serde_json's recursion limit: refused, not a stack
    // overflow. Built as text, since a `Value` this deep would itself
    // recurse when written or dropped.
    const DEPTH: usize = 5000;
    // Versions 1 and 2 go through the migrations' JSON value, version 3
    // is read directly.
    for version in [1, 2, 3] {
        let mut text = format!(
            "{{\"format\":\"openrecord.scenes\",\"version\":{version},\"next_id\":9,\
             \"active_scene\":1,\"collection\":{{\"name\":\"Deep\",\"sources\":[],\
             \"scenes\":[{{\"id\":1,\"name\":\"Main\",\"items\":["
        );
        text.push_str(&"{\"id\":3,\"content\":{\"type\":\"group\",\"items\":[".repeat(DEPTH));
        text.push_str(&"]}}".repeat(DEPTH));
        text.push_str("]}]}}");
        assert_eq!(
            decode(text.as_bytes()),
            Err(DecodeError::Invalid(None)),
            "version {version}"
        );
    }
}

#[test]
fn newer_versions_are_reported_with_their_number() {
    let bytes = b"{\"format\":\"openrecord.scenes\",\"version\":21,\"collection\":7}";
    assert_eq!(decode(bytes), Err(DecodeError::Newer(21)));
    let bytes = changed(|v| v["version"] = json!(u64::MAX));
    assert_eq!(decode(&bytes), Err(DecodeError::Newer(u64::MAX)));
}

#[test]
fn unknown_fields_are_ignored() {
    let bytes = changed(|v| {
        v["comment"] = json!("added by hand");
        v["collection"]["scenes"][0]["items"][0]["opacity"] = json!(0.5);
        v["collection"]["sources"][0]["kind"]["gradient"] = json!(true);
    });
    assert_eq!(decoded(&bytes), small_document());
}

#[test]
fn bookkeeping_is_accepted_as_written_and_left_to_repair() {
    let bytes = changed(|v| {
        v["active_scene"] = json!(2);
        v["next_id"] = json!(0);
    });
    let document = decoded(&bytes);
    assert_eq!(document.active, Some(SceneId::from_raw(2)));
    assert_eq!(document.next_id, 0);
    let repaired = document.repaired();
    assert_eq!(repaired.active, Some(SceneId::from_raw(1)));
    assert_eq!(repaired.next_id, 4);

    let bytes = changed(|v| v["active_scene"] = Value::Null);
    assert_eq!(decoded(&bytes).active, None);
}

#[test]
fn files_past_the_size_cap_are_refused_before_parsing() {
    let mut bytes = changed(|_| {});
    bytes.resize(usize::try_from(MAX_FILE_BYTES).unwrap() + 1, b' ');
    assert_eq!(decode(&bytes), Err(DecodeError::TooLarge));
    bytes.truncate(usize::try_from(MAX_FILE_BYTES).unwrap());
    assert_eq!(decoded(&bytes), small_document());
}

#[test]
fn a_collection_that_would_encode_past_the_cap_is_not_written() {
    // 1100 texts of 4096 four-byte characters: about 17.6 MiB, within
    // every domain limit.
    let text: String = std::iter::repeat_n('😀', 4096).collect();
    let sources: Vec<Source> = (0..1100_u64)
        .map(|n| {
            Source::new(
                SourceId::from_raw(10 + n),
                format!("Text {n}"),
                SourceKind::Text {
                    text: text.clone(),
                    size_px: 64,
                    rgba: 0xFFFF_FFFF,
                    align: TextAlign::Left,
                    outline: None,
                },
            )
        })
        .collect();
    let document = SceneDocument {
        collection: SceneCollection::from_parts("Big".into(), sources, Vec::new()).unwrap(),
        active: None,
        next_id: 2000,
    };
    assert_eq!(encode(&document), Err(EncodeError::TooLarge));
}

#[test]
fn older_versions_are_migrated_step_by_step() {
    let decoded = decode_with(&v0_file(), TEST_MIGRATIONS).unwrap();
    assert_eq!(decoded.migrated_from, Some(0));
    assert_eq!(decoded.document, small_document());
    // This build has no step from version 0.
    assert_eq!(decode(&v0_file()), Err(DecodeError::Invalid(None)));
    // A current file does not migrate.
    let current = decode_with(&encode(&small_document()).unwrap(), TEST_MIGRATIONS).unwrap();
    assert_eq!(current.migrated_from, None);
}

#[test]
fn version_5_video_devices_run_in_automatic() {
    let mut value = to_value(&rich_document());
    value["version"] = json!(5);
    value["collection"]["sources"][2]["kind"]
        .as_object_mut()
        .unwrap()
        .remove("mode")
        .unwrap();
    let decoded = decode(&serde_json::to_vec(&value).unwrap()).unwrap();
    assert_eq!(decoded.migrated_from, Some(5));
    let camera = decoded.document.collection.sources()[2].kind.clone();
    assert!(matches!(
        camera,
        SourceKind::VideoDevice {
            device: Some(_),
            mode: None
        }
    ));
    // Written again, the file has the field.
    let again = to_value(&decoded.document);
    assert_eq!(
        again["collection"]["sources"][2]["kind"]["mode"],
        Value::Null
    );
}

#[test]
fn a_video_device_mode_is_checked_when_read() {
    let with_mode = |mode: Value| {
        let mut value = to_value(&rich_document());
        value["collection"]["sources"][2]["kind"]["mode"] = mode;
        decode(&serde_json::to_vec(&value).unwrap())
    };
    assert_eq!(
        with_mode(json!({ "width": 1280, "height": 720, "fps_num": 30, "fps_den": 0 })),
        Err(DecodeError::Invalid(Some(SceneError::InvalidSource(
            SourceProblem::VideoMode
        ))))
    );
    assert_eq!(
        with_mode(json!({ "width": 1280, "height": 720 })),
        Err(DecodeError::Invalid(None))
    );
    assert!(with_mode(Value::Null).is_ok());
}

/// The rich document as a version 3 file: text sources without `align`
/// and `outline`.
fn rich_v3_file() -> Value {
    let mut value = to_value(&rich_document());
    value["version"] = json!(3);
    for source in value["collection"]["sources"].as_array_mut().unwrap() {
        let kind = source["kind"].as_object_mut().unwrap();
        if kind["type"] == "text" {
            kind.remove("align").unwrap();
            kind.remove("outline").unwrap();
        }
    }
    value
}

#[test]
fn version_3_text_is_aligned_left_without_an_outline() {
    let bytes = serde_json::to_vec(&rich_v3_file()).unwrap();
    let decoded = decode(&bytes).unwrap();
    assert_eq!(decoded.migrated_from, Some(3));
    let mut expected = rich_document();
    let sources: Vec<Source> = expected
        .collection
        .sources()
        .iter()
        .cloned()
        .map(|mut source| {
            if let SourceKind::Text { align, outline, .. } = &mut source.kind {
                *align = TextAlign::Left;
                *outline = None;
            }
            source
        })
        .collect();
    let scenes = expected
        .collection
        .scenes()
        .iter()
        .map(|scene| scene.as_ref().clone())
        .collect();
    expected.collection =
        SceneCollection::from_parts(expected.collection.name().to_owned(), sources, scenes)
            .unwrap();
    assert_eq!(decoded.document, expected);
    // Written again, the file has both fields.
    let again = to_value(&decoded.document);
    assert_eq!(again["collection"]["sources"][6]["kind"]["align"], "left");
    assert_eq!(
        again["collection"]["sources"][6]["kind"]["outline"],
        Value::Null
    );
}

#[test]
fn text_alignment_and_outline_are_checked_when_read() {
    let with_text = |change: &dyn Fn(&mut Value)| {
        let mut value = to_value(&rich_document());
        change(&mut value["collection"]["sources"][6]["kind"]);
        decode(&serde_json::to_vec(&value).unwrap())
    };
    for align in ["justify", "Left", ""] {
        assert_eq!(
            with_text(&|kind| kind["align"] = json!(align)),
            Err(DecodeError::Invalid(None)),
            "{align}"
        );
    }
    assert_eq!(
        with_text(&|kind| kind["outline"]["rgba"] = json!("black")),
        Err(DecodeError::Invalid(None))
    );
    assert_eq!(
        with_text(&|kind| kind["outline"]["width_px"] = json!(65)),
        Err(DecodeError::Invalid(Some(SceneError::InvalidSource(
            SourceProblem::TextOutline
        ))))
    );
    assert!(with_text(&|kind| kind["outline"] = Value::Null).is_ok());
    assert!(with_text(&|kind| kind["align"] = json!("right")).is_ok());
    // A file of version 4 or later must carry both fields.
    assert_eq!(
        with_text(&|kind| {
            kind.as_object_mut().unwrap().remove("align");
        }),
        Err(DecodeError::Invalid(None))
    );
}

#[test]
fn a_failed_or_missing_step_makes_the_file_invalid() {
    fn refuse(_: &mut Value) -> Result<(), ()> {
        Err(())
    }
    // Its type is that of every step, which may fail.
    #[allow(clippy::unnecessary_wraps)]
    fn nothing(_: &mut Value) -> Result<(), ()> {
        Ok(())
    }
    let failing = [Migration {
        from: 0,
        apply: refuse,
    }];
    assert_eq!(
        decode_with(&v0_file(), &failing),
        Err(DecodeError::Invalid(None))
    );
    // A step that leaves the file unreadable as version 1.
    let useless = [Migration {
        from: 0,
        apply: nothing,
    }];
    assert_eq!(
        decode_with(&v0_file(), &useless),
        Err(DecodeError::Invalid(None))
    );
    // A step from another version does not apply.
    let elsewhere = [Migration {
        from: 7,
        apply: v0_to_v1,
    }];
    assert_eq!(
        decode_with(&v0_file(), &elsewhere),
        Err(DecodeError::Invalid(None))
    );
}

#[test]
fn colours_are_eight_hex_digits_in_either_case() {
    assert_eq!(format_rgba(0x7C3A_EDFF), "#7c3aedff");
    assert_eq!(format_rgba(0), "#00000000");
    assert_eq!(parse_rgba("#7c3aedff"), Ok(0x7C3A_EDFF));
    assert_eq!(parse_rgba("#7C3AEDFF"), Ok(0x7C3A_EDFF));
    for bad in [
        "",
        "#",
        "7c3aedff",
        "#7c3aedf",
        "#7c3aedfff",
        "#7c3aedfg",
        "#-7c3aedf",
        "# 7c3aedf",
    ] {
        assert_eq!(parse_rgba(bad), Err(DecodeError::Invalid(None)), "{bad}");
    }
}

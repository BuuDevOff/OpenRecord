//! Browser sources in the scene file (ADR-0313).

use openrecord_domain::scene::SourceProblem;
use openrecord_domain::source::BrowserProblem;
use serde_json::{json, Value};

use super::*;
use crate::scenes::fixture::source_item;

/// One scene placing a web address with every setting changed, a local
/// file, and a source with the defaults.
fn browser_document() -> SceneDocument {
    let changed = BrowserSource {
        page: Some(BrowserPage::Address(
            "https://overlay.example/w?token=a%20b".into(),
        )),
        size: Size::new(640, 360),
        fps: 60,
        css: "body {\n\tcolor: \"é\";\n}".into(),
    };
    let local = BrowserSource {
        page: Some(BrowserPage::File("D:\\Overlays\\goal é.html".into())),
        ..BrowserSource::default()
    };
    let source =
        |id, name: &str, kind| Source::new(SourceId::from_raw(id), name, SourceKind::Browser(kind));
    let collection = SceneCollection::from_parts(
        "Pages".into(),
        vec![
            source(2, "Changed", changed),
            source(3, "Local", local),
            source(4, "Default", BrowserSource::default()),
        ],
        vec![Scene {
            id: SceneId::from_raw(1),
            name: "Main".into(),
            items: vec![source_item(5, 2), source_item(6, 3), source_item(7, 4)],
            mobile_items: None,
        }],
    )
    .unwrap();
    SceneDocument {
        collection,
        active: Some(SceneId::from_raw(1)),
        next_id: 8,
    }
}

fn to_value(document: &SceneDocument) -> Value {
    serde_json::from_slice(&encode(document).unwrap()).unwrap()
}

#[test]
fn a_browser_source_round_trips_and_is_spelled_as_documented() {
    let document = browser_document();
    let back = decode(&encode(&document).unwrap()).unwrap();
    assert_eq!(back.migrated_from, None);
    assert_eq!(back.document, document);
    let value = to_value(&document);
    assert_eq!(value["version"], VERSION);
    let sources = &value["collection"]["sources"];
    assert_eq!(
        sources[0]["kind"],
        json!({
            "type": "browser",
            "page": {
                "type": "address",
                "address": "https://overlay.example/w?token=a%20b"
            },
            "width": 640,
            "height": 360,
            "fps": 60,
            "css": "body {\n\tcolor: \"é\";\n}"
        })
    );
    assert_eq!(
        sources[1]["kind"]["page"],
        json!({ "type": "file", "file": "D:\\Overlays\\goal é.html" })
    );
    assert_eq!(
        sources[2]["kind"],
        json!({
            "type": "browser",
            "page": null,
            "width": 1920,
            "height": 1080,
            "fps": 30,
            "css": "body { margin: 0; overflow: hidden; }"
        })
    );
}

/// A scene file comes from anywhere (an import): what it opens is checked
/// as what a person types is.
#[test]
fn browser_settings_are_checked_when_read() {
    let with_kind = |change: &dyn Fn(&mut Value)| {
        let mut value = to_value(&browser_document());
        change(&mut value["collection"]["sources"][0]["kind"]);
        decode(&serde_json::to_vec(&value).unwrap()).map(|decoded| decoded.document)
    };
    let refused = |problem| {
        Err(DecodeError::Invalid(Some(SceneError::InvalidSource(
            SourceProblem::Browser(problem),
        ))))
    };
    for address in ["file:///C:/secret.txt", "javascript:alert(1)", "edge://x"] {
        assert_eq!(
            with_kind(&|kind| kind["page"]["address"] = json!(address)),
            refused(BrowserProblem::Scheme),
            "{address}"
        );
    }
    assert_eq!(
        with_kind(&|kind| kind["page"]["address"] = json!("https://a@b.example")),
        refused(BrowserProblem::Address)
    );
    assert_eq!(
        with_kind(&|kind| kind["height"] = json!(100_000)),
        refused(BrowserProblem::Size)
    );
    assert_eq!(
        with_kind(&|kind| kind["fps"] = json!(0)),
        refused(BrowserProblem::FrameRate)
    );
    assert_eq!(
        with_kind(&|kind| kind["css"] = json!("a\u{0}")),
        refused(BrowserProblem::Css)
    );
    let malformed: [&dyn Fn(&mut Value); 3] = [
        &|kind| kind["page"] = json!("https://example.org"),
        &|kind| kind["page"] = json!({ "type": "script", "script": "x" }),
        &|kind| {
            kind.as_object_mut().unwrap().remove("css");
        },
    ];
    for change in malformed {
        assert_eq!(with_kind(change), Err(DecodeError::Invalid(None)));
    }
}

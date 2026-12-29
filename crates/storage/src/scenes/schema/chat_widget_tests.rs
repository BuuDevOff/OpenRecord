//! Chat widget sources in the scene file (ADR-0232), and files of the
//! version before reading unchanged.

use openrecord_domain::scene::SourceProblem;
use openrecord_domain::source::ChatWidgetProblem;
use serde_json::{json, Value};

use super::*;
use crate::scenes::fixture::{rich_document, small_document, source_item};

/// One scene placing a chat widget with every setting changed from the
/// default, and one with the defaults.
fn widget_document() -> SceneDocument {
    let changed = ChatWidget {
        size: Size::new(600, 300),
        font: ChatFont::Monospace,
        font_px: 18,
        text_rgba: 0x1122_33FF,
        author_colors: false,
        background_rgba: 0x0000_0000,
        opacity_percent: 75,
        spacing_px: 0,
        padding_px: 4,
        badges: false,
        lifetime_secs: Some(30),
        max_messages: 5,
        filter: ChatWidgetFilter {
            platforms: [PlatformId::new("twitch"), PlatformId::new("youtube")]
                .into_iter()
                .collect(),
            links: LinkFilter::NoLinks,
        },
        animation: ChatAnimation::Slide,
        portrait: Some(PortraitPlace::Bottom),
    };
    let collection = SceneCollection::from_parts(
        "Chat".into(),
        vec![
            Source::new(
                SourceId::from_raw(2),
                "Changed",
                SourceKind::ChatWidget(changed),
            ),
            Source::new(
                SourceId::from_raw(3),
                "Default",
                SourceKind::ChatWidget(ChatWidget::default()),
            ),
        ],
        vec![Scene {
            id: SceneId::from_raw(1),
            name: "Main".into(),
            items: vec![source_item(5, 2), source_item(6, 3)],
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

fn to_value(document: &SceneDocument) -> Value {
    serde_json::from_slice(&encode(document).unwrap()).unwrap()
}

#[test]
fn a_chat_widget_round_trips_and_is_spelled_as_documented() {
    let document = widget_document();
    let bytes = encode(&document).unwrap();
    let back = decode(&bytes).unwrap();
    assert_eq!(back.migrated_from, None);
    assert_eq!(back.document, document);
    let value = to_value(&document);
    assert_eq!(value["version"], VERSION);
    let sources = &value["collection"]["sources"];
    assert_eq!(
        sources[0]["kind"],
        json!({
            "type": "chat_widget",
            "width": 600,
            "height": 300,
            "font": "monospace",
            "font_px": 18,
            "text_rgba": "#112233ff",
            "author_colors": false,
            "background_rgba": "#00000000",
            "opacity_percent": 75,
            "spacing_px": 0,
            "padding_px": 4,
            "badges": false,
            "lifetime_secs": 30,
            "max_messages": 5,
            "platforms": ["twitch", "youtube"],
            "links": "no_links",
            "animation": "slide",
            "portrait": "bottom"
        })
    );
    assert_eq!(sources[1]["kind"]["lifetime_secs"], Value::Null);
    assert_eq!(sources[1]["kind"]["font"], "sans");
    assert_eq!(sources[1]["kind"]["links"], "any");
    assert_eq!(sources[1]["kind"]["platforms"], json!([]));
    assert_eq!(sources[1]["kind"]["animation"], "none");
    assert_eq!(sources[1]["kind"]["portrait"], Value::Null);
}

#[test]
fn a_chat_widget_of_an_older_file_is_still_and_has_no_place_of_its_own() {
    let mut document = widget_document();
    let mut value = to_value(&document);
    value["version"] = json!(14);
    for source in value["collection"]["sources"].as_array_mut().unwrap() {
        let kind = source["kind"].as_object_mut().unwrap();
        kind.remove("animation");
        kind.remove("portrait");
    }
    let decoded = decode(&serde_json::to_vec(&value).unwrap()).unwrap();
    assert_eq!(decoded.migrated_from, Some(14));
    let changed = SourceId::from_raw(2);
    let Some(SourceKind::ChatWidget(widget)) = decoded
        .document
        .collection
        .source(changed)
        .map(|source| &source.kind)
    else {
        panic!("a chat widget");
    };
    assert_eq!(widget.animation, ChatAnimation::None);
    assert_eq!(widget.portrait, None);
    assert_eq!(widget.font_px, 18, "its other settings are kept");
    document = decoded.document;
    let again = decode(&encode(&document).unwrap()).unwrap();
    assert_eq!(again.document, document);
}

#[test]
fn files_of_the_version_before_read_unchanged() {
    let before = VERSION - 1;
    for document in [small_document(), rich_document()] {
        let mut value = to_value(&document);
        value["version"] = json!(before);
        let decoded = decode(&serde_json::to_vec(&value).unwrap()).unwrap();
        assert_eq!(decoded.migrated_from, Some(before));
        assert_eq!(decoded.document, document);
    }
}

#[test]
fn chat_widget_settings_are_checked_when_read() {
    let with_kind = |change: &dyn Fn(&mut Value)| {
        let mut value = to_value(&widget_document());
        change(&mut value["collection"]["sources"][0]["kind"]);
        decode(&serde_json::to_vec(&value).unwrap()).map(|decoded| decoded.document)
    };
    let refused = |problem| {
        Err(DecodeError::Invalid(Some(SceneError::InvalidSource(
            SourceProblem::ChatWidget(problem),
        ))))
    };
    assert_eq!(
        with_kind(&|kind| kind["font_px"] = json!(500)),
        refused(ChatWidgetProblem::FontSize)
    );
    assert_eq!(
        with_kind(&|kind| kind["width"] = json!(0)),
        refused(ChatWidgetProblem::Size)
    );
    assert_eq!(
        with_kind(&|kind| kind["lifetime_secs"] = json!(0)),
        refused(ChatWidgetProblem::Lifetime)
    );
    assert_eq!(
        with_kind(&|kind| kind["platforms"] = json!(["<script>"])),
        refused(ChatWidgetProblem::Platforms)
    );
    // Malformed values are not a chat widget at all.
    assert_eq!(
        with_kind(&|kind| kind["opacity_percent"] = json!(300)),
        Err(DecodeError::Invalid(None))
    );
    assert_eq!(
        with_kind(&|kind| kind["text_rgba"] = json!("white")),
        Err(DecodeError::Invalid(None))
    );
    assert_eq!(
        with_kind(&|kind| kind["font"] = json!("comic")),
        Err(DecodeError::Invalid(None))
    );
    assert_eq!(
        with_kind(&|kind| kind["animation"] = json!("spin")),
        Err(DecodeError::Invalid(None))
    );
    assert_eq!(
        with_kind(&|kind| kind["portrait"] = json!("left")),
        Err(DecodeError::Invalid(None))
    );
    assert_eq!(
        with_kind(&|kind| {
            kind.as_object_mut().unwrap().remove("badges");
        }),
        Err(DecodeError::Invalid(None))
    );
}

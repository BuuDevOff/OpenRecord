//! Alert widget sources in the scene file (ADR-0239).

use openrecord_domain::scene::SourceProblem;
use openrecord_domain::source::AlertWidgetProblem;
use serde_json::{json, Value};

use super::*;
use crate::scenes::fixture::source_item;

/// One scene placing an alert widget with every setting changed from the
/// default, and one with the defaults.
fn widget_document() -> SceneDocument {
    let changed = AlertWidget {
        size: Size::new(700, 150),
        font: ChatFont::Serif,
        font_px: 30,
        text_rgba: 0x1122_33FF,
        accent_rgba: 0xFACC_15FF,
        background_rgba: 0x0000_0000,
        opacity_percent: 80,
        padding_px: 10,
        animation: AlertAnimation::Slide,
        shown_secs: 8,
        gap_secs: 0,
        max_per_minute: 4,
        kinds: [AlertKindTag::Raid, AlertKindTag::Follow]
            .into_iter()
            .collect(),
        show_message: false,
        platforms: [PlatformId::new("youtube")].into_iter().collect(),
    };
    let collection = SceneCollection::from_parts(
        "Alerts".into(),
        vec![
            Source::new(
                SourceId::from_raw(2),
                "Changed",
                SourceKind::AlertWidget(changed),
            ),
            Source::new(
                SourceId::from_raw(3),
                "Default",
                SourceKind::AlertWidget(AlertWidget::default()),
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
fn an_alert_widget_round_trips_and_is_spelled_as_documented() {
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
            "type": "alert_widget",
            "width": 700,
            "height": 150,
            "font": "serif",
            "font_px": 30,
            "text_rgba": "#112233ff",
            "accent_rgba": "#facc15ff",
            "background_rgba": "#00000000",
            "opacity_percent": 80,
            "padding_px": 10,
            "animation": "slide",
            "shown_secs": 8,
            "gap_secs": 0,
            "max_per_minute": 4,
            "kinds": ["follow", "raid"],
            "show_message": false,
            "platforms": ["youtube"]
        })
    );
    assert_eq!(
        sources[1]["kind"]["kinds"],
        json!([
            "follow",
            "subscription",
            "gifted_subscriptions",
            "raid",
            "cheer",
            "donation"
        ])
    );
    assert_eq!(sources[1]["kind"]["animation"], "fade");
}

#[test]
fn alert_widget_settings_are_checked_when_read() {
    let with_kind = |change: &dyn Fn(&mut Value)| {
        let mut value = to_value(&widget_document());
        change(&mut value["collection"]["sources"][0]["kind"]);
        decode(&serde_json::to_vec(&value).unwrap()).map(|decoded| decoded.document)
    };
    let refused = |problem| {
        Err(DecodeError::Invalid(Some(SceneError::InvalidSource(
            SourceProblem::AlertWidget(problem),
        ))))
    };
    assert_eq!(
        with_kind(&|kind| kind["font_px"] = json!(500)),
        refused(AlertWidgetProblem::FontSize)
    );
    assert_eq!(
        with_kind(&|kind| kind["height"] = json!(0)),
        refused(AlertWidgetProblem::Size)
    );
    assert_eq!(
        with_kind(&|kind| kind["shown_secs"] = json!(0)),
        refused(AlertWidgetProblem::Pacing)
    );
    assert_eq!(
        with_kind(&|kind| kind["platforms"] = json!(["<script>"])),
        refused(AlertWidgetProblem::Platforms)
    );
    // Malformed values are not an alert widget at all.
    let malformed: [&dyn Fn(&mut Value); 5] = [
        &|kind| kind["opacity_percent"] = json!(300),
        &|kind| kind["accent_rgba"] = json!("violet"),
        &|kind| kind["animation"] = json!("spin"),
        &|kind| kind["kinds"] = json!(["host"]),
        &|kind| {
            kind.as_object_mut().unwrap().remove("show_message");
        },
    ];
    for change in malformed {
        assert_eq!(with_kind(change), Err(DecodeError::Invalid(None)));
    }
}

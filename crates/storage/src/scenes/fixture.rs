//! Scene documents shared by the storage tests.

use openrecord_application::ports::scenes::SceneDocument;
use openrecord_domain::canvas::{FrameRate, Size};
use openrecord_domain::ids::{SceneId, SceneItemId, SourceId};
use openrecord_domain::scene::{
    Alignment, Bounds, BoundsFit, Crop, ItemContent, Scene, SceneCollection, SceneItem, Transform,
    Vec2,
};
use openrecord_domain::source::{
    CaptureTarget, Source, SourceKind, TextAlign, TextOutline, VideoModeChoice,
};
use serde_json::{json, Value};

use super::schema::{self, Migration};

/// Planted in every user-controlled string of [`rich_document`], so tests
/// can check that none reaches an error message or a log.
pub(crate) const MARKER: &str = "zq-marker";

pub(crate) fn source_item(id: u64, source: u64) -> SceneItem {
    SceneItem::new(
        SceneItemId::from_raw(id),
        ItemContent::Source(SourceId::from_raw(source)),
    )
}

/// One scene placing one colour source.
pub(crate) fn small_document() -> SceneDocument {
    let collection = SceneCollection::from_parts(
        "Small".into(),
        vec![Source::new(
            SourceId::from_raw(2),
            "Color",
            SourceKind::Color {
                rgba: 0x7C3A_EDFF,
                size: Size::new(1920, 1080),
            },
        )],
        vec![Scene {
            id: SceneId::from_raw(1),
            name: "Main".into(),
            items: vec![source_item(3, 2)],
            mobile_items: None,
        }],
    )
    .unwrap();
    SceneDocument {
        collection,
        active: Some(SceneId::from_raw(1)),
        next_id: 4,
    }
}

/// Every kind, captures with and without a target, a nested scene, a
/// group, bounds, crop, rotation, a negative scale, `-0.0`, a hidden and a
/// locked item, user content with quotes, backslashes, a line break and
/// characters outside ASCII.
#[allow(clippy::too_many_lines)]
pub(crate) fn rich_document() -> SceneDocument {
    let target = |key: &str, label: &str| CaptureTarget {
        key: key.into(),
        label: format!("{label} {MARKER}"),
    };
    let sources = vec![
        Source::new(
            SourceId::from_raw(10),
            format!("Screen {MARKER}"),
            SourceKind::Display {
                target: Some(target("display:\\\\.\\DISPLAY1", "Dell U2720Q")),
                cursor: false,
            },
        ),
        Source::new(
            SourceId::from_raw(11),
            "Window",
            SourceKind::Window {
                target: None,
                cursor: true,
            },
        ),
        Source::new(
            SourceId::from_raw(12),
            "Camera",
            SourceKind::VideoDevice {
                device: Some(target("usb#vid_046d&pid_085e", "Brio \"4K\"")),
                mode: Some(VideoModeChoice {
                    width: 1280,
                    height: 720,
                    frame_rate: FrameRate {
                        num: 30_000,
                        den: 1_001,
                    },
                }),
            },
        ),
        Source::new(
            SourceId::from_raw(13),
            "Logo",
            SourceKind::Image {
                file: Some(format!("C:\\Users\\Nova\\Pictures\\logo é {MARKER}.png")),
            },
        ),
        Source::new(
            SourceId::from_raw(14),
            "No image",
            SourceKind::Image { file: None },
        ),
        Source::new(
            SourceId::from_raw(15),
            "Backdrop",
            SourceKind::Color {
                rgba: 0x1122_33AB,
                size: Size::new(640, 360),
            },
        ),
        Source::new(
            SourceId::from_raw(16),
            "Caption",
            SourceKind::Text {
                text: format!("Line one\nLine \"two\" é 😀 {MARKER}"),
                size_px: 48,
                rgba: 0xFFFF_FFFF,
                align: TextAlign::Center,
                outline: Some(TextOutline {
                    width_px: 4,
                    rgba: 0x0000_00C0,
                }),
            },
        ),
    ];

    let mut backdrop = source_item(20, 15);
    backdrop.transform = Transform {
        position: Vec2::new(960.0, 540.0),
        alignment: Alignment::Center,
        scale: Vec2::new(-1.5, 0.25),
        rotation_deg: 30.0,
        crop: Crop {
            left: 1,
            top: 2,
            right: 3,
            bottom: 4,
        },
        bounds: Some(Bounds {
            size: Vec2::new(800.5, 450.0),
            fit: BoundsFit::Contain,
            align: Alignment::BottomRight,
        }),
    };
    let mut overlay = SceneItem::new(
        SceneItemId::from_raw(21),
        ItemContent::Scene(SceneId::from_raw(2)),
    );
    overlay.name = Some(format!("Overlay copy {MARKER}"));
    overlay.visible = false;
    overlay.locked = true;
    overlay.transform.crop = Crop {
        left: 0,
        top: 100,
        right: 0,
        bottom: 0,
    };
    let mut screen = source_item(23, 10);
    screen.transform.position = Vec2::new(-0.0, 12.75);
    screen.transform.rotation_deg = -0.0;
    let mut caption = source_item(24, 16);
    caption.transform.bounds = Some(Bounds {
        size: Vec2::new(1.0, 16_384.0),
        fit: BoundsFit::Cover,
        align: Alignment::Top,
    });
    caption.locked = true;
    let mut group = SceneItem::new(
        SceneItemId::from_raw(22),
        ItemContent::Group(vec![screen, caption]),
    );
    group.name = Some("Lower third".into());
    group.transform.position = Vec2::new(100.0, 900.0);
    group.transform.rotation_deg = -12.5;
    group.transform.scale = Vec2::new(-2.0, 2.0);
    let mut logo = source_item(25, 13);
    logo.transform.alignment = Alignment::TopRight;
    logo.transform.scale = Vec2::new(0.1, 0.1);
    logo.transform.bounds = Some(Bounds {
        size: Vec2::new(200.0, 100.0),
        fit: BoundsFit::Stretch,
        align: Alignment::Left,
    });

    let main = Scene {
        id: SceneId::from_raw(1),
        name: "Main".into(),
        items: vec![backdrop, overlay, group, logo],
        mobile_items: None,
    };
    let mut camera = source_item(30, 12);
    camera.transform.bounds = Some(Bounds {
        size: Vec2::new(320.0, 180.0),
        fit: BoundsFit::Width,
        align: Alignment::Center,
    });
    let mut window = source_item(31, 11);
    window.transform.bounds = Some(Bounds {
        size: Vec2::new(320.0, 180.0),
        fit: BoundsFit::Height,
        align: Alignment::BottomLeft,
    });
    let overlay_scene = Scene {
        id: SceneId::from_raw(2),
        name: format!("Overlay {MARKER}"),
        items: vec![camera, window, source_item(32, 14)],
        mobile_items: None,
    };
    let empty = Scene::new(SceneId::from_raw(3), "Empty");

    let collection = SceneCollection::from_parts(
        format!("Show {MARKER}"),
        sources,
        vec![main, overlay_scene, empty],
    )
    .unwrap();
    SceneDocument {
        collection,
        active: Some(SceneId::from_raw(2)),
        next_id: 100,
    }
}

/// [`small_document`] in version 0 of a test-only history, where the
/// collection's fields sat at the top level and the active scene was
/// called `active`.
pub(crate) fn v0_file() -> Vec<u8> {
    let mut value: Value =
        serde_json::from_slice(&schema::encode(&small_document()).unwrap()).unwrap();
    let object = value.as_object_mut().unwrap();
    object.insert("version".into(), json!(0));
    let collection = object.remove("collection").unwrap();
    for (key, field) in collection.as_object().unwrap() {
        object.insert(key.clone(), field.clone());
    }
    let active = object.remove("active_scene").unwrap();
    object.insert("active".into(), active);
    serde_json::to_vec_pretty(&value).unwrap()
}

/// The test-only step from version 0 to version 1.
pub(crate) fn v0_to_v1(value: &mut Value) -> Result<(), ()> {
    let object = value.as_object_mut().ok_or(())?;
    let mut collection = serde_json::Map::new();
    for key in ["name", "sources", "scenes"] {
        collection.insert(key.into(), object.remove(key).ok_or(())?);
    }
    object.insert("collection".into(), Value::Object(collection));
    let active = object.remove("active").ok_or(())?;
    object.insert("active_scene".into(), active);
    Ok(())
}

/// A migration table with the test-only step, then this build's.
pub(crate) const TEST_MIGRATIONS: &[Migration] = &[
    Migration {
        from: 0,
        apply: v0_to_v1,
    },
    schema::V1_TO_V2,
    schema::V2_TO_V3,
    schema::V3_TO_V4,
    schema::V4_TO_V5,
    schema::V5_TO_V6,
    schema::V6_TO_V7,
    schema::V7_TO_V8,
    schema::V8_TO_V9,
    schema::V9_TO_V10,
    schema::V10_TO_V11,
    schema::V11_TO_V12,
    schema::V12_TO_V13,
    schema::V13_TO_V14,
    schema::V14_TO_V15,
    schema::V15_TO_V16,
    schema::V16_TO_V17,
    schema::V17_TO_V18,
    schema::V18_TO_V19,
    schema::V19_TO_V20,
    schema::V20_TO_V21,
    schema::V21_TO_V22,
    schema::TO_TIMELINES,
    schema::TO_LAYERS,
];

/// Every item transform of `document`, scene by scene, groups before
/// their members.
pub(crate) fn transforms(document: &SceneDocument) -> Vec<Transform> {
    document
        .collection
        .scenes()
        .iter()
        .flat_map(|scene| scene.walk().map(|item| item.transform).collect::<Vec<_>>())
        .collect()
}

/// The bits of every float of `transform`, so that `-0.0` and `0.0`
/// differ.
pub(crate) fn float_bits(transform: &Transform) -> Vec<u32> {
    let mut bits = vec![
        transform.position.x.to_bits(),
        transform.position.y.to_bits(),
        transform.scale.x.to_bits(),
        transform.scale.y.to_bits(),
        transform.rotation_deg.to_bits(),
    ];
    if let Some(bounds) = transform.bounds {
        bits.extend([bounds.size.x.to_bits(), bounds.size.y.to_bits()]);
    }
    bits
}

/// xorshift64* (Vigna, 2016), seeded, for reproducible sweeps.
pub(crate) struct XorShift(u64);

impl XorShift {
    pub(crate) fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    pub(crate) fn next_u64(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// A finite `f32` from random bits with `|value| <= limit`: every
    /// exponent is drawn, subnormals and `-0.0` included.
    pub(crate) fn f32_within(&mut self, limit: f32) -> f32 {
        loop {
            #[allow(clippy::cast_possible_truncation)]
            let value = f32::from_bits((self.next_u64() >> 32) as u32);
            if value.is_finite() && value.abs() <= limit {
                return value;
            }
        }
    }

    /// A finite `f32` in `[1, 16384]`, the range of a bounds edge.
    pub(crate) fn edge(&mut self) -> f32 {
        loop {
            // Exponents 0 to 14 above 1.0, every mantissa.
            #[allow(clippy::cast_possible_truncation)]
            let bits = (127 + (self.next_u64() % 15) as u32) << 23
                | ((self.next_u64() >> 41) as u32 & 0x007F_FFFF);
            let value = f32::from_bits(bits);
            if (1.0..=16_384.0).contains(&value) {
                return value;
            }
        }
    }
}

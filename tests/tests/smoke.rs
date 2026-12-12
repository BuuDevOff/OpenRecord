//! Smoke tests that confirm the hexagonal boundaries hold at the type
//! level. These tests do not exercise any platform I/O.

use openrecord_domain::canvas::{Canvas, CanvasMode, Size};
use openrecord_domain::ids::CanvasId;
use openrecord_media_core::FrameRate;

#[test]
fn canvas_value_object_round_trip() {
    let canvas = Canvas {
        id: CanvasId::from_raw(1),
        name: "pc".into(),
        mode: CanvasMode::Pc,
        size: Size::new(1920, 1080),
        frame_rate: FrameRate::FPS_60,
    };

    assert_eq!(canvas.id.get(), 1);
    assert_eq!(canvas.size.width, 1920);
    assert_eq!(canvas.size.height, 1080);
    assert_eq!(canvas.frame_rate.num, 60);
    assert_eq!(canvas.frame_rate.den, 1);
    assert!(matches!(canvas.mode, CanvasMode::Pc));
}

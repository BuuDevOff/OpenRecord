//! Capture to preview for the Stats panel (ADR-0240, ADR-0267): each
//! captured frame counts once, at the first preview frame published that
//! shows it, timed on the clock of the preview's captures.

use openrecord_domain::source::SourceKind;
use openrecord_media_core::ManualMediaClock;

use super::*;

/// Keeps the capture-to-preview times it is given.
#[derive(Default)]
struct Presented {
    times: Mutex<Vec<Duration>>,
}

impl Presented {
    fn times(&self) -> Vec<Duration> {
        self.times.lock().unwrap().clone()
    }
}

impl RenderMetrics for Presented {
    fn frame_composed(&self, _took: Duration) {
        unreachable!("the preview times no composition");
    }

    fn capture_composed(&self, _since_capture: Duration) {
        unreachable!("the preview is not the program's output");
    }

    fn capture_presented(&self, since_capture: Duration) {
        self.times.lock().unwrap().push(since_capture);
    }
}

#[test]
fn each_captured_frame_counts_once_at_the_first_frame_published() {
    let mut f = fixture();
    let presented = Arc::new(Presented::default());
    let clock = Arc::new(ManualMediaClock::new());
    clock.advance(Duration::from_millis(40));
    f.preview = f.preview.with_render_metrics(
        Arc::clone(&presented) as Arc<dyn RenderMetrics>,
        Arc::clone(&clock) as Arc<dyn MediaClock>,
    );
    f.scenes
        .add_source(
            f.scene,
            SourceKind::Display {
                target: Some(CaptureTarget {
                    key: DISPLAY_KEY.into(),
                    label: "Display one".into(),
                }),
                cursor: false,
            },
            None,
        )
        .unwrap();
    let (colour, _) = f
        .scenes
        .add_source(f.scene, SourceKindTag::Color.default_kind(), None)
        .unwrap();
    f.preview.start(192, 108);
    wait_for("the capture", || f.capture.opened() == 1);
    // Captured at zero, published 40 ms later on the capture's clock.
    f.capture.push(1920, 1080);
    wait_for("the captured frame to be shown", || {
        presented.times().len() == 1
    });
    assert_eq!(presented.times(), vec![Duration::from_millis(40)]);

    // An edit draws the held picture again: it adds nothing.
    let drawn = f.renderer.count();
    f.scenes
        .set_source_kind(
            colour,
            SourceKind::Color {
                rgba: 0xFF_00_00_FF,
                size: Size::new(960, 540),
            },
            None,
        )
        .unwrap();
    wait_for("the edit to be drawn", || f.renderer.count() > drawn);
    assert_eq!(presented.times().len(), 1);

    // A new capture counts again.
    clock.advance(Duration::from_millis(10));
    f.capture.push(1920, 1080);
    wait_for("the second capture to be shown", || {
        presented.times().len() == 2
    });
    assert_eq!(presented.times()[1], Duration::from_millis(50));
    f.preview.stop();
}

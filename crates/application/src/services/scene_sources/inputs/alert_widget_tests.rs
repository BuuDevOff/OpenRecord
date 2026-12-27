//! Alert widget sources are drawn from the alert service (ADR-0305): the
//! empty widget once, an alert as it comes in, stays and goes, and
//! nothing while nothing changes.

use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use openrecord_domain::alert::{AlertCard, AlertEvent, AlertKind, AlertKindTag};
use openrecord_domain::chat::UnixMillis;
use openrecord_domain::ids::{SceneId, SourceId};
use openrecord_domain::platform::PlatformId;
use openrecord_domain::source::{AlertAnimation, AlertLook, AlertWidget, SourceKind};
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, Timestamp, VideoFrame};

use super::alert_widget::AlertPorts;
use super::{InputPorts, Inputs};
use crate::ports::alert::AlertWidgetRenderer;
use crate::ports::program::StillImageLoader;
use crate::services::alerts::AlertService;
use crate::services::scene::SceneService;

struct NoImages;

impl StillImageLoader for NoImages {
    fn load(&self, _: &Path) -> Result<VideoFrame, String> {
        Err("No images here.".into())
    }
}

/// Remembers each drawing: the sentence, if any, and its opacity. Draws a
/// frame 10 pixels wide for the empty widget and 20 for an alert, or
/// refuses once told to.
#[derive(Default)]
struct FakeRenderer {
    drawn: Mutex<Vec<(Option<String>, u16)>>,
    refuse: Mutex<bool>,
}

impl FakeRenderer {
    fn drawings(&self) -> Vec<(Option<String>, u16)> {
        self.drawn
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl AlertWidgetRenderer for FakeRenderer {
    fn render(
        &self,
        _: &AlertWidget,
        card: Option<&AlertCard>,
        look: AlertLook,
    ) -> Result<VideoFrame, String> {
        self.drawn
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((
                card.map(|card| card.headline.clone()),
                look.opacity_permille,
            ));
        if *self.refuse.lock().unwrap_or_else(PoisonError::into_inner) {
            return Err("No font to draw the alert.".into());
        }
        let width = if card.is_some() { 20 } else { 10 };
        Ok(VideoFrame::Cpu {
            format: PixelFormat::Rgba8,
            width,
            height: 1,
            stride: width * 4,
            data: Arc::from(vec![0xFF_u8; (width * 4) as usize].into_boxed_slice()),
            color_space: ColorSpace::SRGB,
            pts: Timestamp::from_nanos(0),
        })
    }
}

struct Rig {
    scenes: SceneService,
    alerts: Arc<AlertService>,
    renderer: Arc<FakeRenderer>,
    inputs: Inputs,
    source: SourceId,
    scene: SceneId,
}

fn rig(widget: AlertWidget, with_alerts: bool) -> Rig {
    let scenes = SceneService::in_memory();
    let scene = scenes.add_scene(Some("Main")).unwrap();
    let (source, _) = scenes
        .add_source(scene, SourceKind::AlertWidget(widget), Some("Alerts"))
        .unwrap();
    let alerts = Arc::new(AlertService::new());
    let renderer = Arc::new(FakeRenderer::default());
    let ports = AlertPorts {
        alerts: Arc::clone(&alerts),
        renderer: Arc::clone(&renderer) as Arc<dyn AlertWidgetRenderer>,
    };
    let mut inputs = Inputs::new(InputPorts {
        capture: None,
        capture_unavailable: "No capture here.".into(),
        images: Arc::new(NoImages),
        frame_rate: FrameRate { num: 30, den: 1 },
    })
    .with_alerts(with_alerts.then_some(ports));
    inputs.reconcile(&scenes.snapshot(), &HashSet::from([source]));
    Rig {
        scenes,
        alerts,
        renderer,
        inputs,
        source,
        scene,
    }
}

/// An alert widget that shows each alert at once, for a second.
fn still() -> AlertWidget {
    AlertWidget {
        animation: AlertAnimation::None,
        shown_secs: 1,
        gap_secs: 0,
        ..AlertWidget::default()
    }
}

fn raid(name: &str) -> AlertEvent {
    AlertEvent::new(
        PlatformId::new("twitch"),
        AlertKind::Raid { viewers: 3 },
        name,
        UnixMillis::from_millis(0),
    )
}

/// Poll until `done` says so, for at most ten seconds.
fn until(rig: &mut Rig, what: &str, mut done: impl FnMut(&Rig) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        rig.inputs.poll();
        if done(rig) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "{what}: {:?}",
            rig.renderer.drawings()
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn frame_width(rig: &Rig) -> Option<u32> {
    let (frames, infos) = rig.inputs.frames();
    match &frames[infos.get(&rig.source)?.index] {
        VideoFrame::Cpu { width, .. } => Some(*width),
        VideoFrame::Gpu { .. } => panic!("a CPU frame"),
    }
}

#[test]
fn a_platforms_alert_is_drawn_and_goes_away() {
    let mut rig = rig(still(), true);
    until(&mut rig, "the empty widget", |rig| {
        frame_width(rig) == Some(10)
    });
    assert_eq!(rig.renderer.drawings(), [(None, 0)]);
    // Nothing happens: nothing is drawn again.
    for _ in 0..20 {
        rig.inputs.poll();
    }
    assert_eq!(rig.renderer.drawings().len(), 1);

    assert_eq!(rig.alerts.receive(&raid("nova")), 1);
    until(&mut rig, "the alert", |rig| frame_width(rig) == Some(20));
    until(&mut rig, "the empty widget again", |rig| {
        frame_width(rig) == Some(10)
    });
    let drawings = rig.renderer.drawings();
    assert_eq!(drawings.len(), 3, "a still alert is drawn once");
    let sentence = drawings[1].0.as_deref().expect("the alert's sentence");
    assert!(sentence.contains("nova"), "{sentence}");
    assert_eq!((&drawings[2].0, drawings[2].1), (&None, 0));
    assert_eq!(rig.inputs.problems().count(), 0);
}

#[test]
fn a_test_alert_fades_in_over_several_drawings() {
    let widget = AlertWidget {
        shown_secs: 2,
        ..AlertWidget::default()
    };
    let mut rig = rig(widget, true);
    until(&mut rig, "the empty widget", |rig| {
        frame_width(rig) == Some(10)
    });
    rig.alerts
        .test(
            rig.source,
            AlertKindTag::Raid,
            PlatformId::new("twitch"),
            UnixMillis::from_millis(0),
        )
        .unwrap();
    until(&mut rig, "the alert in full", |rig| {
        rig.renderer
            .drawings()
            .last()
            .is_some_and(|drawn| drawn.1 == 1000)
    });
    until(&mut rig, "the alert gone", |rig| {
        frame_width(rig) == Some(10)
    });
    let opacities: Vec<u16> = rig
        .renderer
        .drawings()
        .iter()
        .filter(|(sentence, _)| sentence.is_some())
        .map(|&(_, opacity)| opacity)
        .collect();
    let full = opacities.iter().position(|&each| each == 1000).unwrap();
    assert!(opacities[..=full].is_sorted(), "{opacities:?}");
    assert!(
        opacities[full..].is_sorted_by(|a, b| a >= b),
        "{opacities:?}"
    );
}

#[test]
fn a_widget_no_canvas_draws_takes_no_platform_alert() {
    let mut rig = rig(still(), true);
    assert_eq!(rig.alerts.receive(&raid("nova")), 1);
    rig.inputs
        .reconcile(&rig.scenes.snapshot(), &HashSet::new());
    assert_eq!(rig.alerts.receive(&raid("late")), 0);
    // The scene comes back with nothing left from before.
    rig.inputs
        .reconcile(&rig.scenes.snapshot(), &HashSet::from([rig.source]));
    until(&mut rig, "the empty widget", |rig| {
        frame_width(rig) == Some(10)
    });
    assert_eq!(rig.renderer.drawings(), [(None, 0)]);
}

#[test]
fn an_edited_widget_keeps_the_alert_it_shows() {
    let long = AlertWidget {
        shown_secs: 60,
        ..still()
    };
    let mut rig = rig(long.clone(), true);
    rig.alerts.receive(&raid("nova"));
    until(&mut rig, "the alert", |rig| frame_width(rig) == Some(20));
    let larger = AlertWidget {
        font_px: 64,
        ..long
    };
    rig.scenes
        .set_source_kind(rig.source, SourceKind::AlertWidget(larger), None)
        .unwrap();
    let drawn = rig.renderer.drawings().len();
    rig.inputs
        .reconcile(&rig.scenes.snapshot(), &HashSet::from([rig.source]));
    assert_eq!(frame_width(&rig), Some(20), "still on air");
    until(&mut rig, "the alert drawn again", |rig| {
        rig.renderer.drawings().len() > drawn
    });
    let drawings = rig.renderer.drawings();
    assert_eq!(drawings.last(), drawings.get(drawn - 1));
    assert!(rig.scenes.snapshot().scene(rig.scene).is_some());
}

#[test]
fn a_drawing_the_renderer_refuses_says_why() {
    let mut rig = rig(still(), true);
    *rig.renderer.refuse.lock().unwrap() = true;
    rig.alerts.receive(&raid("nova"));
    until(&mut rig, "the refusal", |rig| {
        rig.inputs.problems().count() == 1
    });
    let problems: Vec<(SourceId, String)> = rig
        .inputs
        .problems()
        .map(|(id, reason)| (id, reason.to_owned()))
        .collect();
    assert_eq!(
        problems,
        [(rig.source, "No font to draw the alert.".to_owned())]
    );
}

#[test]
fn without_the_alerts_an_alert_widget_is_not_drawn() {
    let mut rig = rig(still(), false);
    rig.inputs.poll();
    let problems: Vec<String> = rig
        .inputs
        .problems()
        .map(|(_, reason)| reason.to_owned())
        .collect();
    assert_eq!(
        problems,
        ["The alert widget is not drawn on the canvas yet."]
    );
    assert_eq!(rig.renderer.drawings().len(), 0);
}

/// The preview and a recording follow a collection switch one after the
/// other, so the widget is drawn all along (ADR-0350).
#[test]
fn an_alert_under_way_does_not_go_on_in_the_widget_of_another_collection() {
    let widget = AlertWidget {
        shown_secs: 60,
        ..still()
    };
    let mut preview = rig(widget.clone(), true);
    let mut recording = rig(widget, true);
    assert_eq!(recording.source, preview.source);
    // Both draw from one service.
    recording.alerts = Arc::clone(&preview.alerts);
    recording.inputs.close_all();
    recording.inputs = Inputs::new(InputPorts {
        capture: None,
        capture_unavailable: "No capture here.".into(),
        images: Arc::new(NoImages),
        frame_rate: FrameRate { num: 30, den: 1 },
    })
    .with_alerts(Some(AlertPorts {
        alerts: Arc::clone(&preview.alerts),
        renderer: Arc::clone(&recording.renderer) as Arc<dyn AlertWidgetRenderer>,
    }));
    let needed = HashSet::from([recording.source]);
    recording
        .inputs
        .reconcile(&recording.scenes.snapshot(), &needed);
    assert_eq!(preview.alerts.receive(&raid("nova")), 1);
    for view in [&mut preview, &mut recording] {
        until(view, "the alert", |rig| frame_width(rig) == Some(20));
    }
    // The other collection holds the same widget under the same number.
    for view in [&mut preview, &mut recording] {
        view.inputs.follow_collection(1);
        view.inputs.reconcile(&view.scenes.snapshot(), &needed);
        until(view, "the widget without the alert", |rig| {
            frame_width(rig) == Some(10)
        });
    }
    let drawn = [&preview, &recording].map(|view| view.renderer.drawings().len());
    for view in [&mut preview, &mut recording] {
        for _ in 0..20 {
            view.inputs.poll();
        }
    }
    let after = [&preview, &recording].map(|view| view.renderer.drawings().len());
    assert_eq!(after, drawn);
}

//! No control of a strip covers another (TASK.md 11.10): the Production
//! view in a headless window, its mixer at the heights the splitter gives,
//! the strips with and without sends. Drawn into memory, nothing on
//! screen.

use std::sync::Arc;
use std::time::Duration;

use gpui::{px, size, Bounds, Entity, Pixels, TestAppContext, VisualTestContext, Window};
use openrecord_application::in_memory::{InMemoryAudioRoutingRepository, UnavailablePresetCodec};
use openrecord_application::ports::workspace::{MixerDock, WorkspaceLayout};
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_domain::audio_routing::{
    default_document, AudioRoutingState, BusKind, ChannelLayout, NodeRef, RoutingDocument, TapPoint,
};

use crate::services::{AudioServices, UiServices};
use crate::theme::{Appearance, ThemeSettings};
use crate::views::production::ProductionView;

/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);

/// The controls of a strip, by the start of their selectors.
const CONTROLS: [&str; 11] = [
    "mixer-effects-",
    "mixer-device-",
    "mixer-monitor-",
    "mixer-fader-",
    "mixer-mute-",
    "mixer-solo-",
    "mixer-clip-",
    "mixer-routes-",
    "mixer-trim-",
    "mixer-pan-",
    "mixer-sends-",
];

/// The default routing, its first input sending to `sends` Aux buses.
fn document(sends: usize) -> RoutingDocument {
    let mut document = default_document();
    let input = NodeRef::Input(document.inputs[0].id);
    for index in 0..sends {
        document
            .add_bus_command(format!("Aux {index}"), BusKind::Aux, ChannelLayout::Stereo)
            .apply(&mut document)
            .expect("a bus");
        let aux = document.buses.last().expect("the bus").id;
        document
            .add_send_command(input, aux, TapPoint::PostFader)
            .expect("a send")
            .apply(&mut document)
            .expect("the send");
    }
    document
}

fn open(document: RoutingDocument) -> (VisualTestContext, Entity<ProductionView>) {
    let repository = Arc::new(InMemoryAudioRoutingRepository::with(AudioRoutingState {
        document,
        presets: Vec::new(),
        effect_presets: Vec::new(),
    }));
    let routing = AudioRoutingService::open(repository, Arc::new(UnavailablePresetCodec))
        .expect("the routing opens");
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        audio: AudioServices {
            routing: Some(Arc::new(routing)),
            ..AudioServices::unavailable("")
        },
        ..UiServices::in_memory()
    });
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1920.0), px(1080.0)), |_, cx| {
        ProductionView::new(cx)
    });
    let view = window
        .root(&mut app)
        .expect("the window's root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    frames(&mut cx, 30);
    (cx, view)
}

fn frames(cx: &mut VisualTestContext, count: u32) {
    for _ in 0..count {
        cx.executor().advance_clock(FRAME);
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
        cx.run_until_parked();
    }
}

/// Every control drawn of strip `index`, with its selector.
fn controls(cx: &mut VisualTestContext, index: usize) -> Vec<(String, Bounds<Pixels>)> {
    CONTROLS
        .iter()
        .filter_map(|control| {
            let selector: &'static str = Box::leak(format!("{control}{index}").into_boxed_str());
            let bounds = cx.debug_bounds(selector)?;
            Some((selector.to_owned(), bounds))
        })
        .collect()
}

/// Whether `a` and `b` share more than a rounding error.
fn overlap(a: &Bounds<Pixels>, b: &Bounds<Pixels>) -> bool {
    let shared = a.intersect(b).size;
    shared.width > px(0.5) && shared.height > px(0.5)
}

#[test]
fn no_control_of_a_strip_covers_another_at_any_mixer_height() {
    for sends in [0, 1, 3] {
        let (mut cx, view) = open(document(sends));
        for dock in [MixerDock::Bottom, MixerDock::Right] {
            for mixer in [160, 180, 200, 220, 260, 320, 480] {
                view.update(&mut cx, |view, cx| {
                    view.apply_layout(
                        WorkspaceLayout {
                            mixer,
                            mixer_dock: dock,
                            ..WorkspaceLayout::default()
                        },
                        cx,
                    );
                });
                frames(&mut cx, 40);
                let at = format!("{sends} sends, {dock:?}, {mixer} px");
                let panel = cx.debug_bounds("mixer-dock").expect("the mixer");
                let mut drawn = 0;
                for index in 0..8 {
                    let controls = controls(&mut cx, index);
                    drawn += controls.len();
                    for (position, (name, bounds)) in controls.iter().enumerate() {
                        for (other, covered) in &controls[position + 1..] {
                            assert!(
                                !overlap(bounds, covered),
                                "{at}: {name} {bounds:?} covers {other} {covered:?}"
                            );
                        }
                        assert!(
                            bounds.bottom() <= panel.bottom(),
                            "{at}: {name} {bounds:?} is under the mixer's foot {panel:?}"
                        );
                    }
                }
                assert!(drawn >= 5 * 6, "{at}: {drawn} controls drawn");
            }
        }
    }
}

/// The names of the inputs read "…" in the pictures of the app.
#[test]
fn the_name_of_a_strip_has_room_at_any_mixer_height() {
    let (mut cx, view) = open(document(0));
    for mixer in [160, 180, 220, 260, 320, 480] {
        view.update(&mut cx, |view, cx| {
            view.apply_layout(
                WorkspaceLayout {
                    mixer,
                    ..WorkspaceLayout::default()
                },
                cx,
            );
        });
        frames(&mut cx, 40);
        let name = cx.debug_bounds("mixer-label-0").expect("the name");
        assert!(name.size.width >= px(60.0), "{mixer} px: {name:?}");
    }
}

#[test]
fn a_low_mixer_stands_the_pan_beside_the_buttons_and_a_high_one_under_them() {
    let (mut cx, view) = open(document(0));
    for (mixer, low) in [(160, true), (320, false), (160, true)] {
        view.update(&mut cx, |view, cx| {
            view.apply_layout(
                WorkspaceLayout {
                    mixer,
                    ..WorkspaceLayout::default()
                },
                cx,
            );
        });
        frames(&mut cx, 40);
        let mute = cx.debug_bounds("mixer-mute-0").expect("the mute button");
        let pan = cx.debug_bounds("mixer-pan-0").expect("the pan");
        assert_eq!(pan.left() >= mute.right(), low, "{mixer} px: {pan:?}");
        assert_eq!(pan.top() >= mute.bottom() && !low, !low, "{mixer} px");
    }
}

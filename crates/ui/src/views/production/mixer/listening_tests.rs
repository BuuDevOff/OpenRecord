//! Listening to a source and stopping it, and the devices of the strips
//! (ADR-0427): one press each way, one button that stops it all, and a
//! device that is unplugged said and changed where it is.

use openrecord_application::ports::audio::{AudioDeviceError, BufferSize, BufferSizeError};
use openrecord_application::ports::audio_device_settings::{
    AudioDeviceReport, AudioDeviceSettings, BufferChangeError, BufferChoice, InputDevice,
    InputDeviceState, MonitorReport, PlaybackDevice, PlaybackDevices,
};
use openrecord_application::ports::audio_inputs::{AudioInputOffers, InputOffer, InputOffers};
use openrecord_domain::audio_routing::InputId;

use super::*;
use crate::locale::{choose, Language, LanguageChoice};

/// The state of the listening line.
fn said(rig: &Rig) -> String {
    let bar = rig
        .view
        .read_with(&rig.cx, |view, _| view.listen_bar.clone());
    bar.read_with(&rig.cx, |bar, _| bar.shown().said.to_string())
}

/// The lines of a strip's open menu that can be chosen, the one in use
/// between brackets.
fn choices(rig: &Rig) -> Option<Vec<String>> {
    use super::super::pick::Line;
    rig.panel.read_with(&rig.cx, |panel, _| {
        let open = panel.strip_menu.as_ref()?;
        let lines = open.menu.lines().iter();
        Some(
            lines
                .filter_map(|line| match line {
                    Line::Pick(pick) if pick.checked == Some(true) => {
                        Some(format!("[{}]", pick.label))
                    }
                    Line::Pick(pick) => Some(pick.label.to_string()),
                    _ => None,
                })
                .collect(),
        )
    })
}

fn listened(rig: &Rig, index: usize) -> bool {
    rig.panel
        .read_with(&rig.cx, |panel, _| panel.strips[index].listened)
}

fn right_click(rig: &mut Rig, selector: &'static str) {
    let at = rig.cx.debug_bounds(selector).expect("drawn").center();
    rig.cx
        .simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
    rig.cx
        .simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
    frames(&mut rig.cx, 2);
}

#[test]
fn one_press_listens_and_the_same_press_stops() {
    let mut rig = open(with_microphone());
    let mic = NodeRef::Input(rig.routing.document().inputs[1].id);
    assert_eq!(said(&rig), "Listening is off");
    assert!(rig.cx.debug_bounds("mixer-listen-stop").is_none());
    // A track has no switch.
    assert!(rig.cx.debug_bounds("mixer-monitor-2").is_none());

    click(&mut rig, "mixer-monitor-1");
    frames(&mut rig.cx, 3);
    assert!(listened(&rig, 1));
    assert!(rig.routing.heard_on_monitor().contains(&mic));
    assert_eq!(monitor_of(&rig, 1), MonitorMode::MonitorAndOutput);
    assert_eq!(said(&rig), "You hear Microphone on Default output");

    click(&mut rig, "mixer-monitor-1");
    frames(&mut rig.cx, 3);
    assert!(!listened(&rig, 1));
    assert_eq!(rig.routing.heard_on_monitor().len(), 0);
    assert_eq!(monitor_of(&rig, 1), MonitorMode::Off);
    assert_eq!(said(&rig), "Listening is off");
}

#[test]
fn the_switch_works_from_the_keyboard_and_undo_takes_it_back() {
    let mut rig = open(with_microphone());
    let panel = rig.panel.clone();
    rig.cx.update(|window, cx| {
        let focus = panel.read_with(cx, |panel, _| panel.strips[1].focus.solo.clone());
        window.focus(&focus, cx);
    });
    frames(&mut rig.cx, 1);
    press(&mut rig.cx, "tab");
    frames(&mut rig.cx, 1);
    assert_eq!(focused(&mut rig, 1), Some("monitor"), "after solo");
    press(&mut rig.cx, "space");
    frames(&mut rig.cx, 3);
    assert!(listened(&rig, 1));
    let roles: Vec<&str> = rig.panel.read_with(&rig.cx, |panel, _| {
        panel.strips.iter().map(|row| row.role).collect()
    });
    assert!(roles.contains(&"Monitor"), "{roles:?}");
    rig.panel
        .update(&mut rig.cx, |panel, cx| panel.history(false, cx));
    frames(&mut rig.cx, 3);
    assert!(!listened(&rig, 1));
    assert!(rig.routing.document().monitoring_bus().is_none());
    assert!(!rig.routing.can_undo());
}

#[test]
fn one_button_stops_everything_that_is_heard_even_with_the_mixer_folded() {
    // Desktop Audio and Track 1 are drawn into the monitoring bus: no
    // switch was ever pressed.
    let mut document = with_monitor();
    let monitor = document.buses.last().expect("the monitor").id;
    document.routes.monitoring.bus = Some(monitor);
    let mut rig = open(document);
    assert_ne!(rig.routing.heard_on_monitor().len(), 0);
    assert_eq!(said(&rig), "You hear Desktop Audio on Default output");
    rig.view.update(&mut rig.cx, ProductionView::toggle_mixer);
    frames(&mut rig.cx, 30);
    assert!(rig.cx.debug_bounds("mixer-fader-0").is_none(), "folded");

    click(&mut rig, "mixer-listen-stop");
    frames(&mut rig.cx, 3);
    assert_eq!(rig.routing.heard_on_monitor(), []);
    assert_eq!(said(&rig), "Listening is off");
    assert!(rig.cx.debug_bounds("mixer-listen-stop").is_none());
    rig.routing.undo().expect("one step");
    assert_ne!(rig.routing.heard_on_monitor().len(), 0);
}

#[test]
fn who_hears_a_source_is_chosen_behind_its_switch() {
    let mut rig = open(with_microphone());
    right_click(&mut rig, "mixer-monitor-1");
    assert_eq!(
        choices(&rig).expect("open"),
        [
            "[Not listening]",
            "Only me, not the stream",
            "Me and the stream"
        ]
    );
    press(&mut rig.cx, "down");
    press(&mut rig.cx, "enter");
    frames(&mut rig.cx, 3);
    assert!(choices(&rig).is_none());
    assert_eq!(focused(&mut rig, 1), Some("monitor"));
    assert_eq!(monitor_of(&rig, 1), MonitorMode::MonitorOnly);
    let document = rig.routing.document();
    let bus = document.monitoring_bus().expect("a monitoring bus").id;
    let to = |rig: &Rig| -> Vec<NodeKey> {
        let graph = rig.routing.plan().graph.expect("a graph");
        let mic = NodeKey::Input(SourceKey(document.inputs[1].id.get()));
        let from = graph.connections.iter().filter(|c| c.from == mic);
        from.map(|c| c.to).collect()
    };
    assert_eq!(to(&rig), [NodeKey::Bus(bus)], "nowhere else");

    // Stopped, it stays out of the stream; listened to again, it is still
    // for the user alone.
    click(&mut rig, "mixer-monitor-1");
    frames(&mut rig.cx, 3);
    assert_eq!(rig.routing.heard_on_monitor(), []);
    assert_eq!(to(&rig), [NodeKey::Bus(bus)]);
    assert!(!listened(&rig, 1));
    click(&mut rig, "mixer-monitor-1");
    frames(&mut rig.cx, 3);
    assert!(listened(&rig, 1));
    assert_eq!(monitor_of(&rig, 1), MonitorMode::MonitorOnly);

    // Down opens the menu too; Escape closes it and changes nothing.
    press(&mut rig.cx, "down");
    frames(&mut rig.cx, 2);
    assert!(choices(&rig).is_some());
    press(&mut rig.cx, "escape");
    frames(&mut rig.cx, 2);
    assert!(choices(&rig).is_none());
    assert_eq!(monitor_of(&rig, 1), MonitorMode::MonitorOnly);
}

#[test]
fn a_source_the_listening_device_plays_says_it_is_heard_already() {
    let mut rig = open(with_microphone());
    let before = rig.routing.document();
    click(&mut rig, "mixer-monitor-0");
    frames(&mut rig.cx, 2);
    assert_eq!(rig.routing.document(), before);
    let error = rig
        .panel
        .read_with(&rig.cx, |panel, _| panel.message())
        .expect("why");
    assert!(error.starts_with("You already hear it"), "{error}");
    // Its menu refuses the modes too, and stays open on them.
    right_click(&mut rig, "mixer-monitor-0");
    press(&mut rig.cx, "end");
    press(&mut rig.cx, "enter");
    frames(&mut rig.cx, 2);
    assert!(choices(&rig).is_some());
    assert_eq!(rig.routing.document(), before);
}

/// Dock the mixer in the rail, `height` high.
fn dock_right(rig: &mut Rig, height: u16) {
    use openrecord_application::ports::workspace::{MixerDock, WorkspaceLayout};
    rig.view.update(&mut rig.cx, |view, cx| {
        let layout = WorkspaceLayout {
            mixer: height,
            mixer_dock: MixerDock::Right,
            ..Default::default()
        };
        view.apply_layout(layout, cx);
    });
    frames(&mut rig.cx, 40);
}

#[test]
fn the_device_heard_on_stays_whole_when_names_are_cut_in_french_and_in_the_rail() {
    let mut document = with_microphone();
    document.inputs[1].name = "A microphone whose name fills most of this line alone".into();
    let (mut rig, _) = studio(document);
    click(&mut rig, "mixer-monitor-1");
    rig.cx
        .update(|_, cx| choose(LanguageChoice::Fixed(Language::French), cx));
    frames(&mut rig.cx, 4);
    assert!(said(&rig).starts_with("Vous entendez A microphone"));
    let mut at = |width: f32| {
        rig.cx.simulate_resize(size(px(width), px(900.0)));
        frames(&mut rig.cx, 30);
        let place = rig.cx.debug_bounds("mixer-listen-where").expect("where");
        // The narrowest mixer keeps the button that stops it.
        let stop = rig.cx.debug_bounds("mixer-listen-stop").expect("stop");
        assert!(place.right() <= stop.left(), "at {width}");
        assert!(stop.size.width > px(40.0), "at {width}");
        place.size.width
    };
    // In a sentence, then one above the other.
    let whole = at(3000.0);
    assert!(whole > px(60.0));
    assert_eq!(at(1900.0), whole);
    for width in [1700.0, 1440.0, 1100.0] {
        assert!(at(width) > px(60.0), "at {width}");
    }
    at(1000.0);
    rig.cx.simulate_resize(size(px(1440.0), px(900.0)));
    dock_right(&mut rig, 300);
    let line = rig.cx.debug_bounds("mixer-listen").expect("the line");
    let now = rig.cx.debug_bounds("mixer-listen-where").expect("where");
    assert!(now.left() >= line.left() && now.right() <= line.right());
    assert!(now.bottom() <= line.bottom(), "{now:?} in {line:?}");
    rig.cx
        .update(|_, cx| choose(LanguageChoice::Fixed(Language::English), cx));
}

#[test]
fn every_device_is_reached_from_the_line_in_the_rail_with_the_keyboard() {
    let (mut rig, _) = studio(with_microphone());
    dock_right(&mut rig, 300);
    for button in ["mixer-listen", "mixer-add"] {
        click(&mut rig, button);
        frames(&mut rig.cx, 3);
        press(&mut rig.cx, "end");
        press(&mut rig.cx, "enter");
        frames(&mut rig.cx, 3);
        let open = |rig: &Rig| {
            rig.view
                .read_with(&rig.cx, |view, _| view.devices.is_some())
        };
        assert!(open(&rig), "{button}");
        press(&mut rig.cx, "escape");
        frames(&mut rig.cx, 3);
        assert!(!open(&rig), "{button}");
    }
}

#[test]
fn a_line_above_the_strips_leaves_every_key_in_the_mixer() {
    let mut rig = open(with_microphone());
    rig.view.update(&mut rig.cx, |view, cx| {
        let layout = openrecord_application::ports::workspace::WorkspaceLayout {
            mixer: 160,
            ..Default::default()
        };
        view.apply_layout(layout, cx);
    });
    rig.panel.update(&mut rig.cx, |panel, cx| {
        panel.error = Some("Something went wrong".into());
        cx.notify();
    });
    frames(&mut rig.cx, 40);
    let foot = rig.cx.debug_bounds("mixer-dock").expect("the mixer");
    let key = rig.cx.debug_bounds("mixer-monitor-1").expect("a key");
    assert!(key.bottom() <= foot.bottom(), "{key:?} in {foot:?}");
}

/// Two microphones and two playback devices, and the sources whose device
/// is gone.
#[derive(Default)]
struct Studio {
    gone: Mutex<Vec<InputId>>,
    reports: AtomicU64,
}

fn microphone(id: &str) -> InputKind {
    InputKind::Capture(DeviceRef {
        endpoint_id: id.into(),
        name_hint: Some(format!("The {id}")),
        stable_id: None,
    })
}

impl AudioInputOffers for Studio {
    fn offers(&self) -> Result<InputOffers, AudioDeviceError> {
        let offer = |id: &str| InputOffer {
            name: Some(format!("The {id}")),
            kind: microphone(id),
        };
        Ok(InputOffers {
            devices: vec![offer("desk mic"), offer("webcam")],
            applications: vec![InputOffer {
                name: Some("Game".into()),
                kind: InputKind::Application {
                    executable: "game.exe".into(),
                },
            }],
            ..InputOffers::default()
        })
    }
}

impl PlaybackDevices for Studio {
    fn playback_devices(&self) -> Result<Vec<PlaybackDevice>, AudioDeviceError> {
        let device = |name: &str, is_default| PlaybackDevice {
            endpoint_id: name.into(),
            name: name.into(),
            is_default,
        };
        Ok(vec![device("Speakers", true), device("Headphones", false)])
    }
}

impl AudioDeviceSettings for Studio {
    fn all_streaming(&self) -> bool {
        self.gone.lock().expect("unpoisoned").is_empty()
    }

    fn report(&self) -> Result<AudioDeviceReport, AudioDeviceError> {
        self.reports.fetch_add(1, Ordering::Relaxed);
        let gone = self.gone.lock().expect("unpoisoned");
        let inputs = gone.iter().map(|id| InputDevice {
            source: SourceKey(id.get()),
            label: String::new(),
            state: InputDeviceState::Gone,
            buffer: BufferChoice::Refused(BufferSizeError::RangeUnknown),
            shared: None,
            monitor_latency: None,
        });
        Ok(AudioDeviceReport {
            inputs: inputs.collect(),
            monitor: MonitorReport::Off,
        })
    }

    fn set_buffer_size(
        &self,
        _: SourceKey,
        _: Option<u32>,
    ) -> Result<Option<BufferSize>, BufferChangeError> {
        Ok(None)
    }
}

fn studio(document: RoutingDocument) -> (Rig, Arc<Studio>) {
    let studio = Arc::new(Studio::default());
    let ports = Arc::clone(&studio);
    let rig = open_with(document, move |services| UiServices {
        audio_devices: Arc::clone(&ports) as _,
        playback_devices: Arc::clone(&ports) as _,
        audio_inputs: ports,
        ..services
    });
    (rig, studio)
}

fn device_of(rig: &Rig, index: usize) -> String {
    rig.panel.read_with(&rig.cx, |panel, _| {
        let line = panel.strips[index].device.as_ref();
        line.map_or_else(String::new, |line| line.spoken.to_string())
    })
}

/// Let the watch of the devices look `count` times.
fn looks(rig: &mut Rig, count: u32) {
    for _ in 0..count {
        rig.cx.executor().advance_clock(Duration::from_secs(2));
        rig.cx.run_until_parked();
    }
    frames(&mut rig.cx, 2);
}

#[test]
fn an_unplugged_device_says_so_on_its_strip_and_another_is_chosen_there() {
    let mut document = with_microphone();
    document.inputs[1].kind = microphone("headset");
    let mic = document.inputs[1].id;
    let (mut rig, studio) = studio(document);
    assert_eq!(device_of(&rig, 1), "Device of Microphone: The headset");
    looks(&mut rig, 12);
    assert_eq!(
        studio.reports.load(Ordering::Relaxed),
        0,
        "nothing is listed while every source streams"
    );

    studio.gone.lock().expect("unpoisoned").push(mic);
    looks(&mut rig, 1);
    assert_eq!(
        device_of(&rig, 1),
        "The headset is not connected. Choose another device for Microphone"
    );
    let reports = studio.reports.load(Ordering::Relaxed);
    looks(&mut rig, 10);
    let reports = studio.reports.load(Ordering::Relaxed) - reports;
    assert!(reports <= 2, "{reports} reports in twenty seconds");

    click(&mut rig, "mixer-device-1");
    frames(&mut rig.cx, 2);
    let offered = choices(&rig).expect("open");
    assert_eq!(offered[..2], ["The desk mic", "The webcam"]);
    assert!(offered[2].starts_with("[The headset"), "{offered:?}");
    assert!(offered.contains(&"Remove this source".to_owned()));
    press(&mut rig.cx, "home");
    press(&mut rig.cx, "enter");
    frames(&mut rig.cx, 3);
    assert_eq!(
        rig.routing.document().inputs[1].kind,
        microphone("desk mic")
    );
    assert_eq!(focused(&mut rig, 1), Some("device"));

    // Plugged in again.
    studio.gone.lock().expect("unpoisoned").clear();
    looks(&mut rig, 1);
    assert_eq!(device_of(&rig, 1), "Device of Microphone: The desk mic");
}

#[test]
fn a_source_is_added_from_the_header_and_removed_from_its_strip() {
    let (mut rig, _) = studio(with_microphone());
    let count = rig.routing.document().inputs.len();
    click(&mut rig, "mixer-add");
    frames(&mut rig.cx, 2);
    assert!(rig.cx.debug_bounds("mixer-add-menu").is_some());
    press(&mut rig.cx, "home");
    press(&mut rig.cx, "enter");
    frames(&mut rig.cx, 3);
    let inputs = rig.routing.document().inputs;
    assert_eq!(inputs.len(), count + 1);
    assert_eq!(inputs[count].kind, microphone("desk mic"));

    let button = leaked(format!("mixer-device-{count}"));
    click(&mut rig, button);
    frames(&mut rig.cx, 2);
    press(&mut rig.cx, "end");
    press(&mut rig.cx, "up");
    press(&mut rig.cx, "enter");
    frames(&mut rig.cx, 3);
    assert_eq!(rig.routing.document().inputs.len(), count);
}

#[test]
fn where_the_user_listens_is_chosen_from_the_line_that_says_it() {
    let (mut rig, _) = studio(with_microphone());
    click(&mut rig, "mixer-monitor-1");
    frames(&mut rig.cx, 3);
    assert_eq!(said(&rig), "You hear Microphone on Speakers");
    click(&mut rig, "mixer-listen");
    frames(&mut rig.cx, 2);
    // Stop listening, the default device, then the two others.
    press(&mut rig.cx, "home");
    for _ in 0..3 {
        press(&mut rig.cx, "down");
    }
    press(&mut rig.cx, "enter");
    frames(&mut rig.cx, 3);
    assert_eq!(said(&rig), "You hear Microphone on Headphones");
    let device = rig.routing.document().routes.monitoring.device;
    assert_eq!(device.map(|d| d.endpoint_id).as_deref(), Some("Headphones"));
}

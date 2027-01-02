//! The Instant Delay panel (`TASK.md` 17.12b, ADR-0420) in a headless
//! Production view: the delay for all the channels or for one, what is sent
//! and when, the question and the refusals inside it, the keyboard, a small
//! window, and French.

use gpui::{point, Bounds, Focusable, Modifiers, MouseButton, Pixels, Point};
use openrecord_application::ports::instant_delay::{ChannelDelayReadout, ChannelDelays};
use openrecord_application::services::delay_multistream::MinimumNote;
use openrecord_application::services::destinations::DestinationDraft;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::Protocol;

use super::*;
use crate::locale::LanguageChoice;
use crate::views::a11y_audit::tree;

/// What was asked of the delay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Asked {
    All(DelayCommand, bool),
    One(u64, StreamDelay, bool),
}

/// An Instant Delay over channels, each with its own delay or not, that
/// keeps what it is asked. It asks before any lowering while `confirm` is
/// set, and refuses one channel's change while `refuse` is.
struct Fake {
    readout: Mutex<DelayReadout>,
    delays: Mutex<ChannelDelays>,
    asked: Mutex<Vec<Asked>>,
    holding: Mutex<bool>,
    confirm: bool,
    refuse: bool,
}

impl Fake {
    fn new(channels: usize, confirm: bool, refuse: bool) -> Fake {
        let channels = (1..=channels)
            .map(|id| ChannelDelayReadout {
                destination: DestinationId::from_raw(u64::try_from(id).unwrap()),
                enabled: true,
                in_stream: false,
                asked: StreamDelay::OFF,
                played: StreamDelay::OFF,
                current: Duration::ZERO,
                output: OutputState::Disabled,
                minimum: None,
            })
            .collect();
        Self {
            readout: Mutex::new(DelayReadout::OFF),
            delays: Mutex::new(ChannelDelays {
                separate: false,
                relayed: false,
                channels,
            }),
            asked: Mutex::default(),
            holding: Mutex::new(false),
            confirm,
            refuse,
        }
    }

    /// Every channel is asked `delay`.
    fn at(self, delay: u32) -> Self {
        self.set_all(seconds(delay));
        self
    }

    fn set_all(&self, delay: StreamDelay) {
        let mut delays = self.delays.lock().unwrap();
        delays.separate = false;
        for one in &mut delays.channels {
            (one.asked, one.played) = (delay, delay);
        }
        self.settle(delay);
    }

    fn settle(&self, delay: StreamDelay) {
        let mut readout = self.readout.lock().unwrap();
        readout.target = delay;
        readout.state.output = if delay.is_off() {
            OutputState::Disabled
        } else {
            OutputState::Armed
        };
    }

    fn asked(&self) -> Vec<Asked> {
        self.asked.lock().unwrap().clone()
    }
}

impl InstantDelayControl for Fake {
    fn readout(&self) -> DelayReadout {
        *self.readout.lock().unwrap()
    }
    fn holds_back(&self) -> bool {
        *self.holding.lock().unwrap()
    }
    fn command(&self, command: DelayCommand, confirmed: bool) -> Result<(), DelayCommandError> {
        let to = match command {
            DelayCommand::Target(delay) => delay,
            DelayCommand::ReturnToLive => StreamDelay::OFF,
            DelayCommand::EmergencyProtection => self.readout().target,
        };
        if self.confirm && !confirmed && to < self.readout().target {
            return Err(DelayCommandError::NeedsConfirmation);
        }
        self.asked
            .lock()
            .unwrap()
            .push(Asked::All(command, confirmed));
        *self.holding.lock().unwrap() = command == DelayCommand::EmergencyProtection;
        self.set_all(to);
        Ok(())
    }
    fn set_channel(
        &self,
        destination: DestinationId,
        delay: StreamDelay,
        confirmed: bool,
    ) -> Result<(), DelayCommandError> {
        if self.refuse {
            return Err(DelayCommandError::Refused(
                "this channel is finishing".into(),
            ));
        }
        let mut delays = self.delays.lock().unwrap();
        let one = delays
            .channels
            .iter_mut()
            .find(|one| one.destination == destination)
            .expect("a channel of the list");
        if self.confirm && !confirmed && delay < one.asked {
            return Err(DelayCommandError::NeedsConfirmation);
        }
        (one.asked, one.played) = (delay, delay);
        delays.separate = true;
        let longest = delays.channels.iter().map(|one| one.asked).max();
        drop(delays);
        self.settle(longest.unwrap());
        self.asked
            .lock()
            .unwrap()
            .push(Asked::One(destination.get(), delay, confirmed));
        Ok(())
    }
    fn channels(&self) -> ChannelDelays {
        self.delays.lock().unwrap().clone()
    }
    fn would_play(&self, _: DestinationId, delay: StreamDelay) -> StreamDelay {
        // Its Competitive Protection minimum.
        delay.max(seconds(5))
    }
}

struct Rig {
    cx: VisualTestContext,
    quick: Entity<QuickDelay>,
    view: Entity<ProductionView>,
    delay: Arc<Fake>,
}

/// The user's channels, by platform and name.
const CHANNELS: [(&str, &str); 3] = [("twitch", "Main"), ("youtube", "Main"), ("kick", "Third")];

/// Production over `delay`, its panel open.
fn rig(delay: Fake, width: f32, height: f32, language: Language) -> Rig {
    let delay = Arc::new(delay);
    let mut app = TestAppContext::single();
    let services = UiServices {
        instant_delay: Some(Arc::clone(&delay) as Arc<dyn InstantDelayControl>),
        ..UiServices::in_memory()
    };
    let count = delay.delays.lock().unwrap().channels.len();
    for (platform, name) in CHANNELS.into_iter().take(count) {
        let id = services
            .destination_service
            .add(
                &DestinationDraft {
                    platform: PlatformId::new(platform),
                    channel: name.to_owned(),
                    protocol: Protocol::Rtmps,
                    ingest_url: Some("rtmps://127.0.0.1/live".to_owned()),
                    enabled: true,
                },
                None,
            )
            .expect("the channel is added");
        assert!(id.get() <= 3, "numbered as the fake numbers them");
    }
    app.set_global(services);
    app.set_global(Appearance {
        settings: crate::theme::ThemeSettings::default(),
    });
    app.set_global(Locale::default().with_choice(LanguageChoice::Fixed(language)));
    let window = app.open_window(size(px(width), px(height)), |_, cx| ProductionView::new(cx));
    let view = window.root(&mut app).expect("the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    // GPUI tells a focus leaving only in an active window.
    cx.update(|window, _| window.activate_window());
    frames(&mut cx, 10);
    let quick = control(&view, &mut cx);
    let mut rig = Rig {
        cx,
        quick,
        view,
        delay,
    };
    let button = rig.bounds("delay-control").center();
    rig.click(button);
    assert!(rig.is_open());
    rig
}

fn open_over(delay: Fake) -> Rig {
    rig(delay, 1440.0, 800.0, Language::English)
}

impl Rig {
    fn is_open(&self) -> bool {
        self.quick.read_with(&self.cx, |one, _| one.is_open())
    }

    fn bounds(&mut self, selector: &'static str) -> Bounds<Pixels> {
        self.cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("nothing tagged {selector} was drawn"))
    }

    fn drawn(&mut self, selector: &'static str) -> bool {
        self.cx.debug_bounds(selector).is_some()
    }

    fn click(&mut self, at: Point<Pixels>) {
        self.cx.simulate_mouse_move(at, None, Modifiers::none());
        self.cx.simulate_click(at, Modifiers::none());
        frames(&mut self.cx, 3);
    }

    fn click_on(&mut self, selector: &'static str) {
        let at = self.bounds(selector).center();
        self.click(at);
    }

    fn press(&mut self, key: &'static str) {
        press(&mut self.cx, key);
        frames(&mut self.cx, 3);
    }

    fn said(&self) -> String {
        self.quick
            .read_with(&self.cx, |one, cx| one.said(locale::language(cx)).0)
    }

    fn words(&self) -> String {
        self.quick
            .read_with(&self.cx, |one, _| one.shown(Language::English).words)
    }

    fn field(&self) -> String {
        self.quick.read_with(&self.cx, |one, cx| {
            one.panel.field.read(cx).text().to_owned()
        })
    }

    fn focus_on(&mut self, pick: impl Fn(&QuickDelay, &gpui::App) -> FocusHandle) {
        let focus = self.quick.read_with(&self.cx, |one, cx| pick(one, cx));
        self.cx.update(|window, cx| window.focus(&focus, cx));
        frames(&mut self.cx, 2);
    }

    fn type_over(&mut self, typed: &str) {
        self.focus_on(|one, cx| one.panel.field.focus_handle(cx));
        self.cx.simulate_keystrokes(if cfg!(target_os = "macos") {
            "cmd-a"
        } else {
            "ctrl-a"
        });
        self.cx.simulate_input(typed);
        frames(&mut self.cx, 2);
    }

    /// Where `delay` is on the slider.
    fn on_slider(&mut self, delay: u32) -> Point<Pixels> {
        use crate::views::settings::{DelayScale, THUMB};
        let band = self.bounds("delay-slider");
        let rail = f32::from(band.size.width) - THUMB;
        let x =
            f32::from(band.left()) + THUMB / 2.0 + rail * DelayScale::Stops.place(seconds(delay));
        point(px(x), band.center().y)
    }
}

const fn all(delay: StreamDelay) -> Asked {
    Asked::All(DelayCommand::Target(delay), false)
}

#[test]
fn a_drag_of_the_slider_sends_once_where_it_is_released() {
    // Released over the slider, and far from it.
    for away in [0.0, 200.0] {
        let mut rig = open_over(Fake::new(2, false, false));
        let from = rig.on_slider(15);
        rig.cx.simulate_mouse_move(from, None, Modifiers::none());
        rig.cx
            .simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        for delay in [20, 30, 45, 60, 120] {
            let at = rig.on_slider(delay);
            rig.cx
                .simulate_mouse_move(at, MouseButton::Left, Modifiers::none());
            frames(&mut rig.cx, 1);
        }
        assert_eq!(rig.delay.asked(), [], "nothing while it is held");
        assert_eq!(rig.field(), "120", "the field follows");
        assert_eq!(rig.said(), "Release to apply.");
        // A read of the delay in force meanwhile does not move the thumb.
        rig.cx.executor().advance_clock(POLL * 2);
        frames(&mut rig.cx, 2);
        assert_eq!(rig.field(), "120");
        let mut to = rig.on_slider(120);
        to.y -= px(away);
        rig.cx
            .simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
        rig.cx
            .simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
        frames(&mut rig.cx, 3);
        assert_eq!(rig.delay.asked(), [all(seconds(120))], "{away}");
        assert_eq!(rig.said(), "All channels go out 2 min late.");
        assert_eq!(rig.words(), "Delay, 2 min");
        assert!(rig.is_open());
    }
}

#[test]
fn the_field_sends_on_enter_and_puts_back_what_it_did_not_send() {
    let mut rig = open_over(Fake::new(1, false, false).at(30));
    rig.type_over("90");
    assert_eq!(rig.said(), "Press Enter to apply 1 min 30 s.");
    rig.cx.executor().advance_clock(POLL * 20);
    frames(&mut rig.cx, 2);
    assert_eq!(rig.field(), "90", "what is typed stays");
    assert_eq!(rig.delay.asked(), []);
    rig.press("enter");
    assert_eq!(rig.delay.asked(), [all(seconds(90))]);

    // Not a delay: refused in words, and Escape puts the delay back.
    rig.type_over("1201");
    assert_eq!(rig.said(), "Whole seconds, from 0 to 1200.");
    rig.press("enter");
    assert_eq!(rig.delay.asked().len(), 1);
    rig.press("escape");
    assert_eq!(rig.field(), "90");
    assert!(rig.is_open(), "the first Escape is the field's");

    // Left without Enter: nothing is sent.
    rig.type_over("45");
    rig.press("tab");
    assert_eq!(rig.field(), "90");
    assert_eq!(rig.delay.asked().len(), 1);
    rig.press("escape");
    assert!(!rig.is_open());
    // Closed on what was typed, it opens on the delay in force.
    rig.click_on("delay-control");
    rig.type_over("45");
    rig.click(point(px(700.0), px(20.0)));
    assert!(!rig.is_open());
    rig.click_on("delay-control");
    assert_eq!(rig.field(), "90");
    assert_eq!(rig.delay.asked().len(), 1);
}

/// A press beside the slider is not its release: what was typed waits for
/// Enter, or goes.
#[test]
fn a_press_on_a_tick_sends_nothing() {
    let mut rig = open_over(Fake::new(1, false, false).at(30));
    rig.type_over("45");
    let slider = rig.bounds("delay-slider");
    rig.click(point(slider.center().x, slider.bottom() + px(8.0)));
    assert!(rig.is_open());
    assert_eq!(rig.delay.asked(), []);
}

/// While all the channels stream delayed, the line says where the delay is.
#[test]
fn the_panel_says_where_the_delay_of_a_running_stream_is() {
    let said = |language, output, current: u64, holding| {
        let delay = Fake::new(2, false, false).at(60);
        {
            let mut readout = delay.readout.lock().unwrap();
            readout.state.output = output;
            readout.state.protection = ProtectionState::Active;
            readout.current = Duration::from_secs(current);
            *delay.holding.lock().unwrap() = holding;
            for one in &mut delay.delays.lock().unwrap().channels {
                one.in_stream = true;
                one.output = output;
                one.current = Duration::from_secs(current);
            }
        }
        rig(delay, 1440.0, 800.0, language).said()
    };
    let mut all = Vec::new();
    for language in Language::ALL {
        for (output, current, holding) in [
            (OutputState::Delayed, 60, false),
            (OutputState::IncreasingDelay, 12, false),
            (OutputState::Delayed, 60, true),
        ] {
            all.push(said(language, output, current, holding));
        }
    }
    assert_eq!(
        all,
        [
            "Protected, 1 min. Current delay 1 min, target 1 min.",
            "Building. Current delay 12 s, target 1 min.",
            "Emergency: held back. Current delay 1 min, target 1 min.",
            "Protégé, 1\u{a0}min. Délai actuel 1\u{a0}min, cible 1\u{a0}min.",
            "Mise en place. Délai actuel 12\u{a0}s, cible 1\u{a0}min.",
            "Urgence\u{a0}: tout est retenu. Délai actuel 1\u{a0}min, cible 1\u{a0}min.",
            "Protegido, 1 min. Atraso atual 1 min, meta 1 min.",
            "Preparando. Atraso atual 12 s, meta 1 min.",
            "Emergência: tudo retido. Atraso atual 1 min, meta 1 min.",
            "Protegido, 1\u{a0}min. Retraso actual 1\u{a0}min, objetivo 1\u{a0}min.",
            "Formándose. Retraso actual 12\u{a0}s, objetivo 1\u{a0}min.",
            "Emergencia: todo retenido. Retraso actual 1\u{a0}min, objetivo 1\u{a0}min.",
            "Geschützt, 1\u{a0}min. Delay jetzt 1\u{a0}min, Ziel 1\u{a0}min.",
            "Aufbau. Delay jetzt 12\u{a0}s, Ziel 1\u{a0}min.",
            "Notfall: zurückgehalten. Delay jetzt 1\u{a0}min, Ziel 1\u{a0}min.",
            "Защищено, 1\u{a0}мин. Текущая задержка 1\u{a0}мин, цель 1\u{a0}мин.",
            "Накопление. Текущая задержка 12\u{a0}с, цель 1\u{a0}мин.",
            "Экстренно: всё удержано. Текущая задержка 1\u{a0}мин, цель 1\u{a0}мин.",
        ]
    );
}

#[test]
fn the_arrows_choose_a_delay_and_enter_sends_it_once() {
    let mut rig = open_over(Fake::new(1, false, false));
    // Opened, the common delays have the keys.
    for _ in 0..3 {
        rig.press("right");
    }
    assert_eq!(rig.delay.asked(), []);
    assert_eq!(rig.said(), "Press Enter to apply 1 min.");
    rig.press("enter");
    assert_eq!(rig.delay.asked(), [all(seconds(60))]);
    rig.press("enter");
    assert_eq!(rig.delay.asked().len(), 1, "nothing new to send");

    rig.focus_on(|one, _| one.panel.focus.slider.clone());
    rig.press("right");
    rig.press("right");
    assert_eq!(rig.field(), "70");
    rig.press("escape");
    assert_eq!(rig.field(), "60");
    assert!(rig.is_open());
    rig.press("pageup");
    rig.press("enter");
    assert_eq!(rig.delay.asked()[1..], [all(seconds(300))]);
}

#[test]
fn one_channel_gets_its_own_delay_and_all_of_them_get_one_again() {
    let mut rig = open_over(Fake::new(3, false, false).at(30));
    assert!(!rig.drawn("delay-channels"));
    // One channel at a time: looking sends nothing.
    rig.focus_on(|one, _| one.panel.focus.target.clone());
    rig.press("right");
    assert!(rig.drawn("delay-channels"));
    assert_eq!(rig.said(), "Main (Twitch) goes out 30 s late.");
    rig.press("tab");
    rig.press("down");
    assert_eq!(rig.said(), "Main (YouTube) goes out 30 s late.");
    assert_eq!(rig.delay.asked(), []);

    rig.type_over("300");
    rig.press("enter");
    assert_eq!(rig.delay.asked(), [Asked::One(2, seconds(300), false)]);
    assert_eq!(rig.words(), "Delay per channel");
    assert_eq!(rig.said(), "Main (YouTube) goes out 5 min late.");
    rig.click_on("delay-channel-2");
    assert_eq!(rig.said(), "Third (Kick) goes out 30 s late.");
    assert_eq!(rig.field(), "30");

    // Back to all: still nothing sent, and it says what a delay would do.
    rig.focus_on(|one, _| one.panel.focus.target.clone());
    rig.press("left");
    assert_eq!(rig.delay.asked().len(), 1);
    assert_eq!(
        rig.said(),
        "Each channel has its own delay. A delay chosen here is for all of them."
    );
    assert_eq!(rig.field(), "300", "the longest of them");
    let place = rig.quick.read_with(&rig.cx, |one, _| one.common_place());
    assert_eq!(place, 5, "300 s can be chosen for all");
    rig.type_over("300");
    rig.press("enter");
    assert_eq!(rig.delay.asked()[1..], [all(seconds(300))]);
    assert_eq!(rig.words(), "Delay, 5 min");

    // Opened again while each has its own, it shows the channels.
    rig.press("escape");
    rig.quick.update(&mut rig.cx, |one, cx| {
        let first = DestinationId::from_raw(1);
        one.send(Ask::Channel(first, seconds(15)), false, cx);
    });
    frames(&mut rig.cx, 2);
    rig.click_on("delay-control");
    assert!(rig.drawn("delay-channels"));
}

#[test]
fn return_to_live_and_the_shortcuts_are_for_all_the_channels() {
    use crate::views::production::actions::DELAY_INCREASE;
    let mut rig = open_over(Fake::new(2, false, false).at(30));
    rig.focus_on(|one, _| one.panel.focus.target.clone());
    rig.press("right");
    rig.click_on("delay-emergency");
    assert_eq!(rig.words(), "Emergency: held back");
    // The delay in force can be chosen again, which ends the emergency.
    assert_eq!(rig.quick.read_with(&rig.cx, |one, _| one.common_place()), 5);
    rig.click_on("delay-return");
    // Typing in the field does not take the shortcuts away.
    rig.type_over("1");
    rig.cx.simulate_keystrokes(DELAY_INCREASE.keys);
    frames(&mut rig.cx, 3);
    assert_eq!(
        rig.delay.asked(),
        [
            Asked::All(DelayCommand::EmergencyProtection, false),
            Asked::All(DelayCommand::ReturnToLive, false),
            all(seconds(15)),
        ]
    );
}

#[test]
fn the_question_names_the_channel_and_the_delay_it_would_play() {
    let mut rig = open_over(Fake::new(2, true, false).at(300));
    rig.focus_on(|one, _| one.panel.focus.target.clone());
    rig.press("right");
    rig.type_over("0");
    rig.press("enter");
    assert_eq!(rig.delay.asked(), []);
    let question = |rig: &Rig| {
        rig.quick
            .read_with(&rig.cx, |one, _| one.question_text(Language::English))
    };
    assert_eq!(
        question(&rig).as_deref(),
        Some("Lower the delay of Main (Twitch) to 5 s? This is a large drop in protection.")
    );
    assert!(rig.drawn("delay-question"));
    assert!(!rig.drawn("delay-slider"), "one thing at a time");
    // Keep has the keys, and so does Escape.
    rig.press("enter");
    assert_eq!(question(&rig), None);
    assert!(rig.is_open(), "back to the panel the user opened");
    assert_eq!(rig.field(), "300");
    rig.type_over("0");
    rig.press("enter");
    rig.press("escape");
    assert_eq!(question(&rig), None);
    assert!(rig.is_open());
    assert_eq!(rig.delay.asked(), []);

    rig.type_over("0");
    rig.press("enter");
    rig.click_on("delay-lower");
    assert_eq!(rig.delay.asked(), [Asked::One(1, StreamDelay::OFF, true)]);
    assert_eq!(rig.said(), "Main (Twitch) goes out without a delay.");
}

#[test]
fn a_refusal_is_said_in_the_panel_and_the_delay_in_force_comes_back() {
    let mut rig = open_over(Fake::new(2, false, true).at(30));
    rig.focus_on(|one, _| one.panel.focus.target.clone());
    rig.press("right");
    rig.type_over("60");
    rig.press("enter");
    assert!(rig.drawn("delay-notice"));
    let notice = rig
        .quick
        .read_with(&rig.cx, |one, _| one.notice().map(str::to_owned));
    assert_eq!(
        notice.as_deref(),
        Some("Not applied: this channel is finishing")
    );
    assert_eq!(rig.field(), "30");
    assert!(rig.is_open());
    // Another choice takes the refusal away.
    rig.press("escape");
    rig.click_on("delay-control");
    assert!(!rig.drawn("delay-notice"));
}

#[test]
fn without_a_channel_the_panel_says_so_and_the_delay_for_all_works() {
    let mut rig = open_over(Fake::new(0, false, false));
    assert!(!rig.drawn("delay-target"));
    rig.press("right");
    rig.press("enter");
    assert_eq!(rig.delay.asked(), [all(seconds(15))]);
    assert_eq!(rig.field(), "15");
    let asked = Arc::new(Mutex::new(0));
    let seen = Arc::clone(&asked);
    let view = rig.view.clone();
    let _seen = rig.cx.update(|_, cx| {
        cx.subscribe(&view, move |_, event, _| {
            if matches!(
                event,
                crate::views::production::ProductionEvent::OpenDestinationSettings
            ) {
                *seen.lock().unwrap() += 1;
            }
        })
    });
    rig.click_on("delay-add-channel");
    assert_eq!(*asked.lock().unwrap(), 1, "the way to add one");
    assert!(!rig.is_open());
}

#[test]
fn a_relay_has_one_delay_for_all_its_channels() {
    let delay = Fake::new(2, false, false).at(30);
    {
        let mut delays = delay.delays.lock().unwrap();
        (delays.separate, delays.relayed) = (true, true);
    }
    let mut rig = open_over(delay);
    assert!(!rig.drawn("delay-target"));
    assert!(!rig.drawn("delay-channels"));
    rig.type_over("60");
    rig.press("enter");
    assert_eq!(rig.delay.asked(), [all(seconds(60))]);
}

#[test]
fn a_channel_says_what_it_plays_while_the_stream_runs() {
    let delay = Fake::new(3, false, false).at(60);
    {
        let mut delays = delay.delays.lock().unwrap();
        delays.separate = true;
        let [one, two, three] = delays.channels.as_mut_slice() else {
            panic!("three channels");
        };
        one.in_stream = true;
        one.output = OutputState::IncreasingDelay;
        one.current = Duration::from_secs(12);
        one.minimum = Some(MinimumNote::Raised {
            minimum: seconds(60),
        });
        two.in_stream = true;
        two.played = StreamDelay::OFF;
        three.enabled = false;
    }
    let mut rig = open_over(delay);
    assert_eq!(
        rig.said(),
        "Main (Twitch) is 12 s behind, going to 1 min. Competitive Protection keeps at least 1 min."
    );
    rig.click_on("delay-channel-1");
    assert_eq!(rig.said(), "Main (YouTube) is live without a delay.");
    rig.click_on("delay-channel-2");
    assert_eq!(
        rig.said(),
        "Third (Kick) is not in this stream: its delay cannot change now."
    );
    rig.cx.simulate_accessibility_activation();
    frames(&mut rig.cx, 3);
    let read = tree(&mut rig.cx);
    let rows: Vec<&str> = read
        .nodes
        .iter()
        .filter(|node| node.role == "RadioButton")
        .filter_map(|node| node.name())
        .filter(|name| name.contains(", "))
        .collect();
    assert_eq!(
        rows,
        [
            "Main, Twitch, 1 min",
            "Main, YouTube, no delay",
            "Third, Kick · off, 1 min"
        ]
    );
    assert_eq!(read.unnamed_controls(), Vec::<String>::new());
}

/// Every stop the keyboard reaches in the smallest window is scrolled into
/// the panel, in both languages.
#[test]
fn the_keyboard_reaches_everything_in_the_smallest_window() {
    for language in Language::ALL {
        let mut rig = rig(Fake::new(3, false, false).at(30), 1_000.0, 540.0, language);
        let mut settings = DelayPreferences::default();
        for (name, delay) in [("Ranked", 100), ("Casual", 20), ("Night", 40)] {
            settings.add_preset(name, seconds(delay)).unwrap();
        }
        rig.cx.update(|_, cx| {
            let preferences = Arc::clone(&cx.global::<UiServices>().preferences);
            preferences.save_delay_preferences(&settings).unwrap();
            cx.set_global(DelaySettingsSaved::default());
        });
        rig.quick.update(&mut rig.cx, |one, cx| {
            one.set_apart(true, cx);
            one.toggle_more(cx);
        });
        frames(&mut rig.cx, 3);
        let mut stops = 0;
        for _ in 0..40 {
            rig.press("tab");
            let inside = rig.cx.update(|window, cx| {
                rig.quick
                    .read(cx)
                    .panel
                    .focus
                    .root
                    .contains_focused(window, cx)
            });
            if !inside {
                continue;
            }
            stops += 1;
            let panel = rig.bounds("delay-panel");
            if let Some(ring) = rig.cx.debug_bounds("focus-ring") {
                assert!(ring.top() >= panel.top(), "{language:?} {ring:?} {panel:?}");
                assert!(
                    ring.bottom() <= panel.bottom() || ring.size.height > panel.size.height / 2.0,
                    "{language:?} {ring:?} {panel:?}"
                );
            }
        }
        assert!(stops >= 10, "{stops} stops");
        // The arrows in the last part, down to its last entry.
        rig.focus_on(|one, _| one.panel.focus.entries.clone());
        rig.press("end");
        let (panel, last) = (rig.bounds("delay-panel"), rig.bounds("delay-entry-2"));
        assert!(last.bottom() <= panel.bottom(), "{last:?} {panel:?}");
        rig.press("enter");
        assert_eq!(
            rig.delay.asked(),
            [Asked::One(1, seconds(40), false)],
            "a preset is for what the panel is for"
        );
    }
}

/// Measured with the fonts of the headless text system: how it looks is
/// still to be seen on a screen.
#[test]
fn the_choices_fit_in_the_panel_in_both_languages() {
    for language in Language::ALL {
        let mut rig = rig(Fake::new(2, false, false), 1440.0, 800.0, language);
        let panel = rig.bounds("delay-panel");
        for part in [
            "delay-common",
            "delay-target",
            "delay-slider",
            "delay-field",
            "delay-return",
            "delay-emergency",
            "delay-close",
            "segmented-well",
        ] {
            let part_bounds = rig.bounds(part);
            assert!(
                part_bounds.right() <= panel.right(),
                "{language:?} {part}: {part_bounds:?} {panel:?}"
            );
        }
    }
}

/// A common delay typed or chosen with the arrows is not in force yet: a
/// press on it sends it.
#[test]
fn a_press_on_the_common_delay_being_chosen_sends_it() {
    let at = |rig: &mut Rig, place: f32| {
        let common = rig.bounds("delay-common");
        point(common.left() + px(place), common.center().y)
    };
    for typed in [true, false] {
        let mut rig = open_over(Fake::new(1, false, false).at(300));
        // Off, the first of them.
        if typed {
            rig.type_over("0");
        } else {
            rig.press("home");
        }
        assert_eq!(rig.said(), "Press Enter to apply 0 s.");
        assert_eq!(rig.delay.asked(), []);
        let off = at(&mut rig, 24.0);
        rig.click(off);
        assert_eq!(rig.delay.asked(), [all(StreamDelay::OFF)], "typed: {typed}");
    }
}

/// The slider has room around its rail: a press there is no delay.
#[test]
fn a_press_beside_the_rail_does_not_send_what_was_typed() {
    let mut rig = open_over(Fake::new(1, false, false).at(30));
    rig.type_over("45");
    let band = rig.bounds("delay-slider");
    rig.click(point(band.left() - px(2.0), band.center().y));
    assert_eq!(rig.delay.asked(), []);
    assert_eq!(rig.field(), "30");
}

/// Escape during a drag gives it up: the pointer chooses nothing more until
/// it is pressed again.
#[test]
fn escape_gives_up_a_drag() {
    let mut rig = open_over(Fake::new(1, false, false).at(30));
    let from = rig.on_slider(30);
    rig.cx.simulate_mouse_move(from, None, Modifiers::none());
    rig.cx
        .simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    // The first move begins the drag.
    for delay in [45, 60] {
        let to = rig.on_slider(delay);
        rig.cx
            .simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
        frames(&mut rig.cx, 1);
    }
    assert_eq!(rig.field(), "60");
    rig.press("escape");
    assert_eq!(rig.field(), "30");
    let on = rig.on_slider(300);
    rig.cx
        .simulate_mouse_move(on, MouseButton::Left, Modifiers::none());
    frames(&mut rig.cx, 1);
    assert_eq!(rig.field(), "30");
    rig.cx
        .simulate_mouse_up(on, MouseButton::Left, Modifiers::none());
    frames(&mut rig.cx, 2);
    assert_eq!(rig.delay.asked(), []);
    assert_eq!(rig.field(), "30");
}

/// Through a relay every channel has the same delay, whatever was saved for
/// each: neither the button nor the line says otherwise.
#[test]
fn a_relay_is_never_said_to_have_a_delay_per_channel() {
    let delay = Fake::new(2, false, false).at(60);
    {
        let mut delays = delay.delays.lock().unwrap();
        (delays.separate, delays.relayed) = (true, true);
    }
    let rig = open_over(delay);
    assert_eq!(rig.words(), "Delay, 1 min");
    assert_eq!(rig.said(), "All channels go out 1 min late.");
}

/// A delay chosen for one channel is never sent to the others because that
/// channel left the list, or the list could not be read.
#[test]
fn a_delay_typed_for_a_channel_that_goes_is_forgotten() {
    for (left, apart_again) in [(0, false), (1, true)] {
        let mut rig = open_over(Fake::new(2, false, false).at(300));
        rig.focus_on(|one, _| one.panel.focus.target.clone());
        rig.press("right");
        rig.click_on("delay-channel-1");
        rig.type_over("290");
        rig.delay.delays.lock().unwrap().channels.truncate(left);
        rig.cx.executor().advance_clock(POLL * 20);
        frames(&mut rig.cx, 3);
        assert_eq!(rig.drawn("delay-channels"), apart_again);
        rig.press("enter");
        assert_eq!(rig.delay.asked(), [], "{left} left");
    }
}

/// An emergency, or a stream whose every channel is suspended, comes before
/// the delays being separate.
#[test]
fn an_emergency_and_a_suspended_stream_are_said_first() {
    let said = |separate, output, holding| {
        let delay = Fake::new(2, false, false).at(60);
        {
            delay.readout.lock().unwrap().state.output = output;
            *delay.holding.lock().unwrap() = holding;
            delay.delays.lock().unwrap().separate = separate;
        }
        let mut rig = open_over(delay);
        rig.quick
            .update(&mut rig.cx, |one, cx| one.set_apart(false, cx));
        frames(&mut rig.cx, 2);
        rig.said()
    };
    assert!(said(true, OutputState::Delayed, true).starts_with("Emergency: held back."));
    let suspended = said(false, OutputState::Failed, false);
    assert!(suspended.starts_with("Suspended"), "{suspended}");
}

/// The question about one channel stays when a delay asked meanwhile for
/// another one is taken.
#[test]
fn a_question_stays_while_another_channel_changes() {
    let mut rig = open_over(Fake::new(2, true, false).at(300));
    rig.quick.update(&mut rig.cx, |one, cx| {
        let id = DestinationId::from_raw;
        one.send(Ask::Channel(id(1), StreamDelay::OFF), false, cx);
        one.send(Ask::Channel(id(2), seconds(600)), false, cx);
    });
    frames(&mut rig.cx, 3);
    assert_eq!(rig.delay.asked(), [Asked::One(2, seconds(600), false)]);
    assert!(rig.drawn("delay-question"));
    rig.click_on("delay-lower");
    assert_eq!(
        rig.delay.asked()[1..],
        [Asked::One(1, StreamDelay::OFF, true)]
    );
}

/// The shortcuts still work after a command from the background closed the
/// panel that had the focus.
#[test]
fn the_shortcuts_go_on_after_the_background_closed_the_panel() {
    use crate::views::production::actions::DELAY_INCREASE;
    let mut rig = open_over(Fake::new(1, false, false).at(30));
    rig.quick.update(&mut rig.cx, |one, cx| {
        one.background_shortcut(DelayShortcut::Increase, cx);
    });
    frames(&mut rig.cx, 3);
    assert!(!rig.is_open());
    assert_eq!(rig.delay.asked().len(), 1);
    rig.cx.simulate_keystrokes(DELAY_INCREASE.keys);
    frames(&mut rig.cx, 3);
    assert_eq!(rig.delay.asked().len(), 2);
}

/// Every control has a name whatever the panel shows, in both languages.
#[test]
fn every_state_of_the_panel_names_its_controls() {
    for language in Language::ALL {
        for (channels, relayed, asks, more) in [
            (2, false, true, false),
            (2, false, false, true),
            (0, false, false, false),
            (2, true, false, false),
        ] {
            let delay = Fake::new(channels, asks, false).at(300);
            delay.delays.lock().unwrap().relayed = relayed;
            {
                let mut readout = delay.readout.lock().unwrap();
                if more {
                    readout.state.output = OutputState::Delayed;
                }
            }
            let mut rig = rig(delay, 1440.0, 800.0, language);
            if asks {
                rig.type_over("0");
                rig.press("enter");
                assert!(rig.drawn("delay-question"));
            }
            if more {
                rig.click_on("delay-more");
                assert!(rig.drawn("delay-entries"));
            }
            rig.cx.simulate_accessibility_activation();
            frames(&mut rig.cx, 3);
            assert_eq!(tree(&mut rig.cx).unnamed_controls(), Vec::<String>::new());
        }
    }
}

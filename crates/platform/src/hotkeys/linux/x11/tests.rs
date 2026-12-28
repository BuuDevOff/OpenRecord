//! The keyboards and the repeats without a server, and the whole of it on
//! an X server of the test's own: Xvfb, with keys pressed by xdotool.

use std::io::{BufRead as _, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use openrecord_application::ports::global_hotkeys::Modifiers;

use super::*;

const NONE: Modifiers = Modifiers {
    control: false,
    alt: false,
    shift: false,
    platform: false,
};
const CONTROL: Modifiers = Modifiers {
    control: true,
    ..NONE
};
const CONTROL_SHIFT: Modifiers = Modifiers {
    shift: true,
    ..CONTROL
};

fn binding(id: u16, modifiers: Modifiers, key: ChordKey) -> HotkeyBinding {
    HotkeyBinding {
        id: HotkeyId(id),
        description: format!("action {id}"),
        chord: Chord { modifiers, key },
    }
}

/// Two levels a key: 10 is "&1", as on a French keyboard, 11 "aA", 12 F5,
/// 13 Alt, 14 Num Lock, 15 Super.
fn french() -> Keyboard {
    let keysyms = [
        [0x26, 0x31],
        [0x61, 0x41],
        [0xffc2, 0],
        [0xffe9, 0],
        [0xff7f, 0],
        [0xffeb, 0],
    ];
    // Shift, Lock, Control, Mod1 to Mod5.
    let modifiers = [0, 0, 0, 13, 14, 0, 15, 0];
    Keyboard::new(10, 2, keysyms.concat(), &modifiers)
}

#[test]
fn a_chord_is_where_the_keyboard_has_its_letter_or_digit() {
    let keyboard = french();
    let place = |modifiers, key| keyboard.place(Chord { modifiers, key });
    assert_eq!(place(CONTROL, ChordKey::Letter(b'A')), Some((11, 0x4)));
    assert_eq!(place(CONTROL, ChordKey::Digit(1)), Some((10, 0x4)));
    assert_eq!(place(NONE, ChordKey::Function(5)), Some((12, 0)));
    let alt = Modifiers { alt: true, ..NONE };
    assert_eq!(place(alt, ChordKey::Letter(b'A')), Some((11, 0x8)));
    let platform = Modifiers {
        platform: true,
        ..NONE
    };
    assert_eq!(place(platform, ChordKey::Letter(b'A')), Some((11, 0x40)));
    // Not on this keyboard, and not guarded.
    assert_eq!(place(CONTROL, ChordKey::Letter(b'Z')), None);
    assert_eq!(place(NONE, ChordKey::Letter(b'A')), None);
}

#[test]
fn every_combination_of_the_locks_is_grabbed_and_none_is_asked_for() {
    let keyboard = french();
    // Caps Lock, and Num Lock on Mod2; no Scroll Lock.
    assert_eq!(keyboard.lock_states(), [0, 0x2, 0x10, 0x12]);
    // Num Lock, the mouse's first button and the second layout.
    let state = KeyButMask::from(0x4_u16 | 0x10 | 0x100 | 0x2000);
    assert_eq!(keyboard.asked(state), 0x4);
}

#[test]
fn a_held_key_is_one_press() {
    let mut repeats = Repeats::default();
    assert!(repeats.is_a_press(27, 1_000));
    // Told as repeats.
    assert!(!repeats.is_a_press(27, 1_660));
    assert!(!repeats.is_a_press(27, 1_700));
    repeats.release(27, 1_710);
    assert!(repeats.is_a_press(27, 1_800));
    // Told as a release and a press at once.
    repeats.release(27, 2_460);
    assert!(!repeats.is_a_press(27, 2_460));
    // Its release was never told.
    assert!(repeats.is_a_press(27, 9_000));
}

/// An X server of the test's own, ended with it.
struct Server {
    process: Child,
    display: String,
}

impl Server {
    fn start() -> Self {
        // It chooses a free display and says which.
        let mut process = Command::new("Xvfb")
            .args(["-displayfd", "1", "-screen", "0", "640x480x24", "-noreset"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("Xvfb is installed");
        let mut number = String::new();
        BufReader::new(process.stdout.take().unwrap())
            .read_line(&mut number)
            .unwrap();
        Self {
            process,
            display: format!(":{}", number.trim()),
        }
    }

    fn run(&self, program: &str, arguments: &[&str]) {
        let status = Command::new(program)
            .args(arguments)
            .env("DISPLAY", &self.display)
            .status()
            .expect("the program is installed");
        assert!(status.success(), "{program} {arguments:?}");
    }

    fn press(&self, chord: &str) {
        self.run("xdotool", &["key", chord]);
    }

    fn register(&self, bindings: &[HotkeyBinding]) -> HotkeyRegistration {
        register(Some(&self.display), bindings, || {}).unwrap()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

fn is_active(registration: &HotkeyRegistration, index: usize) -> bool {
    matches!(registration.states[index].1, HotkeyState::Active { .. })
}

fn next(registration: &HotkeyRegistration) -> Option<u16> {
    let press = registration.pressed.recv_timeout(Duration::from_secs(2));
    press.ok().map(|id| id.0)
}

fn nothing(registration: &HotkeyRegistration) -> bool {
    let press = registration
        .pressed
        .recv_timeout(Duration::from_millis(400));
    press.is_err()
}

#[test]
#[ignore = "starts an X server of its own; needs xdotool"]
fn a_chord_is_heard_with_the_locks_on_and_given_back_live() {
    let server = Server::start();
    let bindings = [
        binding(1, CONTROL_SHIFT, ChordKey::Letter(b'R')),
        binding(2, NONE, ChordKey::Function(9)),
    ];
    let freed = Arc::new(AtomicBool::new(false));
    let told = Arc::clone(&freed);
    let registration = register(Some(&server.display), &bindings, move || {
        told.store(true, Ordering::SeqCst);
    })
    .unwrap();
    assert_eq!(
        registration.states[0].1,
        HotkeyState::Active {
            trigger: "Ctrl+Shift+R".into()
        }
    );
    server.press("ctrl+shift+r");
    assert_eq!(next(&registration), Some(1));
    server.press("F9");
    assert_eq!(next(&registration), Some(2));
    // Other modifiers are other chords.
    server.press("ctrl+r");
    server.press("ctrl+shift+alt+r");
    assert!(nothing(&registration));
    for lock in ["Num_Lock", "Caps_Lock"] {
        server.press(lock);
        server.press("ctrl+shift+r");
        assert_eq!(next(&registration), Some(1), "with {lock}");
    }
    let began = Instant::now();
    drop(registration);
    assert!(began.elapsed() < Duration::from_secs(1));
    assert!(freed.load(Ordering::SeqCst));
    // Free for the next one at once.
    assert!(is_active(&server.register(&bindings), 0));
}

#[test]
#[ignore = "starts an X server of its own; needs xdotool"]
fn a_held_key_is_one_press_live() {
    let server = Server::start();
    let registration = server.register(&[binding(1, CONTROL, ChordKey::Letter(b'R'))]);
    server.run("xdotool", &["keydown", "ctrl", "keydown", "r"]);
    std::thread::sleep(Duration::from_millis(1_500));
    server.run("xdotool", &["keyup", "r", "keyup", "ctrl"]);
    assert_eq!(next(&registration), Some(1));
    assert!(nothing(&registration));
    server.press("ctrl+r");
    assert_eq!(next(&registration), Some(1));
}

#[test]
#[ignore = "starts an X server of its own; needs xdotool"]
fn a_chord_of_another_program_is_taken_and_stays_its_own_live() {
    let server = Server::start();
    let chord = binding(1, CONTROL, ChordKey::Letter(b'R'));
    let first = server.register(std::slice::from_ref(&chord));
    let second = server.register(&[
        binding(5, CONTROL, ChordKey::Letter(b'R')),
        binding(6, CONTROL, ChordKey::Letter(b'T')),
        binding(7, CONTROL, ChordKey::Letter(b'T')),
        binding(8, NONE, ChordKey::Letter(b'T')),
    ]);
    assert_eq!(second.states[0].1, HotkeyState::Taken);
    assert!(is_active(&second, 1));
    assert_eq!(second.states[2].1, HotkeyState::Taken, "by the one before");
    assert_eq!(second.states[3].1, HotkeyState::Refused, "a plain letter");
    server.press("ctrl+r");
    assert_eq!(next(&first), Some(1));
    server.press("ctrl+t");
    assert_eq!(next(&second), Some(6));
    drop(first);
    drop(second);
    assert!(is_active(&server.register(&[chord]), 0));
}

#[test]
#[ignore = "starts an X server of its own; needs xdotool and setxkbmap"]
fn a_chord_follows_its_letter_to_another_layout_live() {
    let server = Server::start();
    let registration = server.register(&[
        binding(1, CONTROL, ChordKey::Letter(b'A')),
        binding(2, CONTROL, ChordKey::Digit(1)),
    ]);
    // The places of A on an American keyboard, and on a French one.
    let (american, french) = ("38", "24");
    server.press("ctrl+a");
    assert_eq!(next(&registration), Some(1));
    // The keyboard, and the one xdotool presses the keys of.
    server.run("setxkbmap", &["-device", "5", "fr"]);
    server.run("setxkbmap", &["fr"]);
    std::thread::sleep(Duration::from_millis(500));
    server.run(
        "xdotool",
        &["keydown", "ctrl", "key", french, "keyup", "ctrl"],
    );
    assert_eq!(next(&registration), Some(1));
    server.run(
        "xdotool",
        &["keydown", "ctrl", "key", american, "keyup", "ctrl"],
    );
    assert!(nothing(&registration), "Q is there now");
    // The digits are typed with Shift there; the key is the same.
    server.run(
        "xdotool",
        &["keydown", "ctrl", "key", "10", "keyup", "ctrl"],
    );
    assert_eq!(next(&registration), Some(2));
}

#[test]
#[ignore = "starts an X server of its own; needs xdotool and setxkbmap"]
fn a_chord_is_heard_in_the_second_of_two_layouts_live() {
    let server = Server::start();
    // The keyboard xdotool presses the keys of, and the one of all.
    for device in ["5", "3"] {
        server.run("setxkbmap", &["-device", device, "us,ru"]);
    }
    let registration = server.register(&[binding(1, CONTROL, ChordKey::Letter(b'A'))]);
    let (x, _) = x11rb::connect(Some(&server.display)).unwrap();
    x.xkb_use_extension(1, 0).unwrap().reply().unwrap();
    let press = || {
        server.run(
            "xdotool",
            &["keydown", "ctrl", "key", "38", "keyup", "ctrl"],
        );
    };
    press();
    assert_eq!(next(&registration), Some(1));
    let no_keys = ModMask::from(0_u16);
    for device in [5, 3] {
        x.xkb_latch_lock_state(
            device,
            no_keys,
            no_keys,
            true,
            xkb::Group::M2,
            no_keys,
            false,
            0,
        )
        .unwrap()
        .check()
        .unwrap();
    }
    let state = x.xkb_get_state(5).unwrap().reply().unwrap();
    assert_eq!(state.group, xkb::Group::M2, "the second layout is on");
    press();
    assert_eq!(next(&registration), Some(1));
}

#[test]
#[ignore = "starts an X server of its own"]
fn a_server_that_ends_ends_the_registration_live() {
    let server = Server::start();
    let registration = server.register(&[binding(1, CONTROL, ChordKey::Letter(b'R'))]);
    drop(server);
    let began = Instant::now();
    drop(registration);
    assert!(began.elapsed() < Duration::from_secs(5));
}

#[test]
fn a_display_that_is_not_there_is_said() {
    let refused = register(Some(":59317"), &[], || {});
    assert_eq!(refused.err(), Some(HotkeyError::Unavailable));
}

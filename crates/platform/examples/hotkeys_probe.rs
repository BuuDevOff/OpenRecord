//! Registers Ctrl+Shift+A, Ctrl+Shift+7, F9 and Ctrl+Shift+F9 with the
//! system for the seconds given (10 by default), and prints what became of
//! each and every press:
//! `cargo run -p openrecord-platform --example hotkeys_probe -- 20`.
//!
//! On macOS it runs an application's run loop on the main thread, as the
//! window does; it shows nothing. A second one running meanwhile finds the
//! chords taken.

use std::time::{Duration, Instant};

use openrecord_application::ports::global_hotkeys::{
    Chord, ChordKey, GlobalHotkeys as _, HotkeyBinding, HotkeyId, Modifiers,
};
use openrecord_platform::SystemGlobalHotkeys;

fn main() {
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::DEBUG)
        .init();
    let seconds = std::env::args().nth(1).and_then(|text| text.parse().ok());
    let length = Duration::from_secs(seconds.unwrap_or(10));
    let probe = std::thread::spawn(move || {
        probe(length);
        std::process::exit(0);
    });
    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
        let main = objc2::MainThreadMarker::new().expect("the main thread");
        let app = NSApplication::sharedApplication(main);
        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        app.run();
    }
    let _ = probe.join();
}

fn probe(length: Duration) {
    let guard = Modifiers {
        control: true,
        shift: true,
        ..Modifiers::default()
    };
    let bindings: Vec<HotkeyBinding> = [
        (guard, ChordKey::Letter(b'A')),
        (guard, ChordKey::Digit(7)),
        (Modifiers::default(), ChordKey::Function(9)),
        (guard, ChordKey::Function(9)),
    ]
    .into_iter()
    .zip(1..)
    .map(|((modifiers, key), id)| HotkeyBinding {
        id: HotkeyId(id),
        description: format!("Probe {id}"),
        chord: Chord { modifiers, key },
    })
    .collect();
    let hotkeys = SystemGlobalHotkeys::new();
    let registration = match hotkeys.register(&bindings) {
        Ok(registration) => registration,
        Err(error) => {
            println!("not registered: {error}");
            return;
        }
    };
    for (id, state) in &registration.states {
        println!("{}: {state:?}", id.0);
    }
    let end = Instant::now() + length;
    while let Ok(id) = registration.pressed.recv_deadline(end) {
        println!("pressed {}", id.0);
    }
    drop(registration);
    let again = hotkeys
        .register(&bindings)
        .map(|again| again.states.clone());
    println!("again: {again:?}");
}

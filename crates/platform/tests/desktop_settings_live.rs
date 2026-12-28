//! The settings of a Linux desktop, read from a Settings portal this test
//! stands in for, and followed as they change (ADR-0398). It takes the
//! portal's name on the session bus, so it runs by hand on a bus of its
//! own:
//!
//! `dbus-run-session -- cargo test -p openrecord-platform --test desktop_settings_live -- --ignored`

#![cfg(target_os = "linux")]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use openrecord_application::ports::system_contrast::SystemContrast;
use openrecord_application::ports::system_motion::SystemMotion;
use openrecord_platform::{SystemAnimations, SystemHighContrast};
use zbus::object_server::SignalEmitter;
use zbus::{fdo, OwnedVariant, Variant};

type Namespaces = HashMap<String, HashMap<String, OwnedVariant>>;

/// A portal whose animations and contrast the test sets.
#[derive(Clone, Default)]
struct Portal(Arc<Mutex<(bool, u32)>>);

#[allow(clippy::needless_pass_by_value, clippy::unnecessary_wraps)] // the shape of a D-Bus method
#[zbus::interface(name = "org.freedesktop.portal.Settings")]
impl Portal {
    fn read_all(&self, namespaces: Vec<String>) -> fdo::Result<Namespaces> {
        assert!(namespaces
            .iter()
            .any(|name| name == "org.freedesktop.appearance"));
        let (still, contrast) = *self.0.lock().unwrap();
        let own = |value: Variant<'static>| OwnedVariant::try_from(value).unwrap();
        Ok(HashMap::from([
            (
                "org.freedesktop.appearance".to_owned(),
                HashMap::from([("contrast".to_owned(), own(Variant::from(contrast)))]),
            ),
            (
                "org.gnome.desktop.interface".to_owned(),
                HashMap::from([("enable-animations".to_owned(), own(Variant::from(!still)))]),
            ),
        ]))
    }

    #[zbus(signal)]
    async fn setting_changed(
        emitter: &SignalEmitter<'_>,
        namespace: &str,
        key: &str,
        value: Variant<'_>,
    ) -> zbus::Result<()>;
}

#[test]
#[ignore = "takes the desktop portal's name on the session bus"]
fn the_settings_of_the_portal_are_read_and_followed_live() {
    let portal = Portal::default();
    let connection = zbus::block_on(
        zbus::connection::Builder::session()
            .serve_at("/org/freedesktop/portal/desktop", portal.clone())
            .name("org.freedesktop.portal.Desktop")
            .build(),
    )
    .expect("a session bus");

    let began = Instant::now();
    assert_eq!(SystemAnimations.reduces_motion(), Some(false));
    println!("first answer after {:?}", began.elapsed());
    assert!(!SystemHighContrast.high_contrast());

    *portal.0.lock().unwrap() = (true, 1);
    zbus::block_on(async {
        let emitter = SignalEmitter::new(&connection, "/org/freedesktop/portal/desktop").unwrap();
        Portal::setting_changed(
            &emitter,
            "org.freedesktop.appearance",
            "contrast",
            Variant::from(1_u32),
        )
        .await
        .unwrap();
    });
    let began = Instant::now();
    while SystemAnimations.reduces_motion() != Some(true) || !SystemHighContrast.high_contrast() {
        assert!(began.elapsed() < Duration::from_secs(10), "not followed");
        std::thread::sleep(Duration::from_millis(2));
    }
    println!("a change is seen after {:?}", began.elapsed());

    // Asked from the interface's thread: it only reads what is kept.
    let began = Instant::now();
    for _ in 0..1000 {
        assert_eq!(SystemAnimations.reduces_motion(), Some(true));
    }
    assert!(began.elapsed() < Duration::from_millis(500));
}

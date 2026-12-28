//! How a Linux desktop is set (ADR-0398): its animations and its contrast,
//! read from the Settings portal over D-Bus and kept as they change.
//!
//! The interface asks from its own thread, so nothing there waits for the
//! bus: a thread started at the first question reads the settings, then
//! follows the portal's `SettingChanged` signal for as long as the program
//! runs. The first question alone waits, at most [`FIRST_ANSWER`], so that
//! the window opens as the desktop is set. Without a session bus or a
//! portal nothing is known, and nothing is logged but that.
//!
//! | Setting | Where it is read |
//! |---|---|
//! | reduced motion | `org.freedesktop.appearance` `reduced-motion`; GNOME's `enable-animations`; KDE's `AnimationDurationFactor`, 0 for none |
//! | high contrast | `org.freedesktop.appearance` `contrast`; GNOME's `high-contrast`, or a theme named `HighContrast` |
//!
//! Source:
//! <https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Settings.html>.

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use futures::StreamExt;
use tracing::debug;
use zbus::{OwnedVariant, Proxy, Variant};

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const SETTINGS: &str = "org.freedesktop.portal.Settings";

const APPEARANCE: &str = "org.freedesktop.appearance";
const GNOME: &str = "org.gnome.desktop.interface";
const GNOME_A11Y: &str = "org.gnome.desktop.a11y.interface";
const KDE: &str = "org.kde.kdeglobals.KDE";

/// How long the first question waits for the desktop.
const FIRST_ANSWER: Duration = Duration::from_millis(250);
/// How long the portal may take to answer: it may have to be started.
const PORTAL_ANSWER: Duration = Duration::from_secs(20);

/// The settings by name, by namespace, as the portal hands them out.
type Namespaces = HashMap<String, HashMap<String, OwnedVariant>>;

/// What the desktop says; `None` for what it does not.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct DesktopSettings {
    /// The user asked for fewer or no animations.
    pub(crate) reduced_motion: Option<bool>,
    /// The user asked for more contrast.
    pub(crate) high_contrast: Option<bool>,
}

impl DesktopSettings {
    /// As the desktop is set now, without waiting for it but the first
    /// time.
    pub(crate) fn now() -> Self {
        static KEPT: OnceLock<(Arc<Kept>, Instant)> = OnceLock::new();
        let (kept, started) = KEPT.get_or_init(|| {
            let kept = Arc::new(Kept::default());
            let follower = Arc::clone(&kept);
            let spawned = std::thread::Builder::new()
                .name("openrecord-desktop-settings".into())
                .spawn(move || {
                    let ended = futures::executor::block_on(follow(&follower));
                    if let Err(error) = ended {
                        debug!(%error, "the desktop's settings are not followed");
                    }
                    follower.answered();
                });
            if spawned.is_err() {
                kept.answered();
            }
            (kept, Instant::now())
        });
        kept.read(FIRST_ANSWER.saturating_sub(started.elapsed()))
    }

    /// What `found` says.
    fn of(found: &Namespaces) -> Self {
        let value = |space: &str, key: &str| {
            found
                .get(space)
                .and_then(|space| space.get(key))
                .map(|value| plain(value))
        };
        let number = |space, key| match value(space, key) {
            Some(Variant::U32(number)) => Some(*number),
            _ => None,
        };
        let switch = |space, key| match value(space, key) {
            Some(Variant::Bool(on)) => Some(*on),
            _ => None,
        };
        let text = |space, key| match value(space, key) {
            Some(Variant::Str(text)) => Some(text.as_str().to_owned()),
            _ => None,
        };
        let factor = match value(KDE, "AnimationDurationFactor") {
            Some(Variant::F64(factor)) => Some(*factor),
            Some(Variant::Str(factor)) => factor.as_str().parse().ok(),
            _ => None,
        };
        Self {
            reduced_motion: any_of([
                number(APPEARANCE, "reduced-motion").map(|asked| asked == 1),
                switch(GNOME, "enable-animations").map(|on| !on),
                factor.map(|factor: f64| factor <= 0.0),
            ]),
            high_contrast: any_of([
                number(APPEARANCE, "contrast").map(|asked| asked == 1),
                switch(GNOME_A11Y, "high-contrast"),
                text(GNOME, "gtk-theme").map(|theme| theme.starts_with("HighContrast")),
            ]),
        }
    }
}

/// Whether one of the settings asks for it; `None` when none is there.
fn any_of(asked: [Option<bool>; 3]) -> Option<bool> {
    asked
        .into_iter()
        .flatten()
        .reduce(|one, other| one || other)
}

/// The value inside the variants around it: an older portal wraps twice.
fn plain<'a>(value: &'a Variant<'a>) -> &'a Variant<'a> {
    match value {
        Variant::Variant(inner) => plain(inner),
        value => value,
    }
}

/// The newest settings, and whether the desktop has answered.
#[derive(Debug, Default)]
struct Kept {
    newest: Mutex<(DesktopSettings, bool)>,
    changed: Condvar,
}

impl Kept {
    fn read(&self, patience: Duration) -> DesktopSettings {
        let newest = self.newest.lock().unwrap_or_else(PoisonError::into_inner);
        let (newest, _) = self
            .changed
            .wait_timeout_while(newest, patience, |(_, answered)| !*answered)
            .unwrap_or_else(PoisonError::into_inner);
        newest.0
    }

    fn write(&self, settings: DesktopSettings) {
        *self.newest.lock().unwrap_or_else(PoisonError::into_inner) = (settings, true);
        self.changed.notify_all();
    }

    /// Nothing more will come: nobody waits any longer.
    fn answered(&self) {
        self.newest.lock().unwrap_or_else(PoisonError::into_inner).1 = true;
        self.changed.notify_all();
    }
}

/// Read the settings into `kept`, now and after each change. Ends only
/// with an error, or with the bus.
async fn follow(kept: &Kept) -> zbus::Result<()> {
    let connection = zbus::connection::Builder::session()
        .method_timeout(PORTAL_ANSWER)
        .build()
        .await?;
    let portal = Proxy::new(&connection, PORTAL, PORTAL_PATH, SETTINGS).await?;
    // Before the first reading, so that no change is missed between them.
    let mut changes = portal.receive_signal("SettingChanged").await?;
    loop {
        let found: Namespaces = portal
            .call("ReadAll", &(vec![APPEARANCE, GNOME, GNOME_A11Y, KDE],))
            .await?;
        kept.write(DesktopSettings::of(&found));
        loop {
            let Some(change) = changes.next().await else {
                return Ok(());
            };
            // Namespace, name, value: other settings change often.
            let ours = change
                .body()
                .deserialize::<(String, String, OwnedVariant)>()
                .is_ok_and(|(space, _, _)| [APPEARANCE, GNOME, GNOME_A11Y, KDE].contains(&&*space));
            if ours {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(settings: &[(&str, &str, Variant<'static>)]) -> DesktopSettings {
        let mut all = Namespaces::new();
        for (space, key, value) in settings {
            all.entry((*space).to_owned()).or_default().insert(
                (*key).to_owned(),
                OwnedVariant::try_from(value.try_clone().unwrap()).unwrap(),
            );
        }
        DesktopSettings::of(&all)
    }

    #[test]
    fn each_desktop_says_it_its_own_way() {
        assert_eq!(found(&[]), DesktopSettings::default());
        for asked in [
            (APPEARANCE, "reduced-motion", Variant::from(1_u32)),
            (GNOME, "enable-animations", Variant::from(false)),
            (KDE, "AnimationDurationFactor", Variant::from("0")),
            (KDE, "AnimationDurationFactor", Variant::from(0.0_f64)),
        ] {
            assert_eq!(found(&[asked]).reduced_motion, Some(true));
        }
        for asked in [
            (APPEARANCE, "contrast", Variant::from(1_u32)),
            (GNOME_A11Y, "high-contrast", Variant::from(true)),
            (GNOME, "gtk-theme", Variant::from("HighContrastInverse")),
        ] {
            assert_eq!(found(&[asked]).high_contrast, Some(true));
        }
        let plain = found(&[
            (APPEARANCE, "contrast", Variant::from(0_u32)),
            (GNOME, "enable-animations", Variant::from(true)),
            (GNOME, "gtk-theme", Variant::from("Adwaita")),
            (KDE, "AnimationDurationFactor", Variant::from("0.5")),
        ]);
        assert_eq!(plain.reduced_motion, Some(false));
        assert_eq!(plain.high_contrast, Some(false));
    }

    #[test]
    fn a_value_wrapped_twice_or_of_another_kind_is_no_surprise() {
        let wrapped = Variant::Variant(Box::new(Variant::from(1_u32)));
        assert_eq!(
            found(&[(APPEARANCE, "contrast", wrapped)]).high_contrast,
            Some(true)
        );
        let odd = found(&[(GNOME, "enable-animations", Variant::from("maybe"))]);
        assert_eq!(odd.reduced_motion, None);
    }

    #[test]
    fn nobody_waits_once_the_desktop_answered_or_will_not() {
        let kept = Kept::default();
        let began = Instant::now();
        assert_eq!(
            kept.read(Duration::from_millis(30)),
            DesktopSettings::default()
        );
        assert!(began.elapsed() >= Duration::from_millis(25), "it waited");
        kept.answered();
        let began = Instant::now();
        assert_eq!(
            kept.read(Duration::from_secs(20)),
            DesktopSettings::default()
        );
        let settings = DesktopSettings {
            reduced_motion: Some(true),
            high_contrast: None,
        };
        kept.write(settings);
        assert_eq!(kept.read(Duration::from_secs(20)), settings);
        assert!(began.elapsed() < Duration::from_secs(10));
    }
}

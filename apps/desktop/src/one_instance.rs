//! One Open Record per user (ADR-0314).
//!
//! [`begin`] is asked after the elevated virtual camera step had its
//! chance to exit and before the start is counted or any setting is read:
//! when Open Record runs already, its window comes forward and this start
//! ends there. It therefore never counts as a start that did not finish,
//! which three quick starts used to do.
//!
//! The name the two meet under is a digest of the per-user config
//! directory: it belongs to the user whose settings files are shared, and
//! says nothing about them. An instance that hangs does not answer and
//! the start goes on; one that is ending is waited for, as an update's
//! restart needs.

use std::ffi::OsString;
use std::path::Path;
use std::time::Duration;

use openrecord_application::services::safe_mode::safe_mode_asked;
use openrecord_platform::single_instance::{claim, Claim, Instance, Waits};
use openrecord_ui::UiServices;
use tracing::info;

use crate::lifecycle::{FirstSteps, Run, EXIT_BUDGET};

/// How long this start waits for the Open Record that runs. Design
/// choices, not measured figures: an answer takes a message to the
/// window's thread, so five seconds without one is a window that hangs;
/// an exit is bounded by its own budget; a start opens its window long
/// before a minute.
const WAITS: Waits = Waits {
    answer: Duration::from_secs(5),
    ending: EXIT_BUDGET.saturating_add(Duration::from_secs(5)),
    starting: Duration::from_secs(60),
};

/// Begin this run, or `None` when the Open Record that runs took over:
/// the process then ends. Without a config directory nothing is shared,
/// and every start goes on.
pub fn begin(first: &FirstSteps) -> Option<(Run, Alone)> {
    begin_with(first.config_dir(), std::env::args_os(), WAITS, || {
        first.begin_run()
    })
}

/// [`begin`] for the settings in `config_dir`, with the process arguments
/// `args`; `start` runs only when this start goes on.
fn begin_with<T>(
    config_dir: Option<&Path>,
    args: impl IntoIterator<Item = OsString>,
    waits: Waits,
    start: impl FnOnce() -> T,
) -> Option<(T, Alone)> {
    let instance = match config_dir {
        Some(dir) => match claim(&name(dir), safe_mode_asked(args), waits) {
            Claim::Ours(instance) => Some(instance),
            Claim::HandedOver => {
                info!("Open Record runs already: its window came forward");
                return None;
            }
        },
        None => None,
    };
    Some((start(), Alone(instance)))
}

/// The name of the instance whose settings are in `config_dir`: the
/// 64-bit FNV-1a digest of the path, in lower case as Windows compares
/// paths.
fn name(config_dir: &Path) -> String {
    let digest = config_dir
        .to_string_lossy()
        .to_lowercase()
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |digest, byte| {
            (digest ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
    format!("BuuDevOff.OpenRecord.{digest:016x}")
}

/// This process as the user's only Open Record, until dropped at the very
/// end of the run.
#[derive(Debug)]
pub struct Alone(Option<Instance>);

impl Alone {
    /// Let the window of `services` answer the starts that come after
    /// this one, and the clicks on its notifications.
    pub fn hand_to(&self, services: &mut UiServices) {
        if let Some(instance) = &self.0 {
            openrecord_platform::toast::on_click(instance.bring_forward());
        }
        services.startup.second_starts = self.0.as_ref().map(Instance::second_starts);
    }

    /// The window closed: a start waits for the end of the run from now
    /// on, so that it never opens files this one still writes.
    pub fn window_closed(&self) {
        if let Some(instance) = &self.0 {
            instance.ending();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_is_the_users_and_says_nothing_about_them() {
        let one = name(Path::new(r"C:\Users\Somebody\AppData\Roaming\OpenRecord"));
        assert_eq!(
            one,
            name(Path::new(r"c:\users\somebody\appdata\roaming\openrecord"))
        );
        assert_ne!(
            one,
            name(Path::new(r"C:\Users\Other\AppData\Roaming\OpenRecord"))
        );
        assert!(!one.to_lowercase().contains("somebody"));
        assert!(one
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'.'));
    }

    #[test]
    fn a_start_without_a_config_folder_goes_on() {
        let (started, alone) = begin_with(None, [], WAITS, || true).expect("nothing is shared");
        assert!(started);
        let mut services = UiServices::in_memory();
        alone.hand_to(&mut services);
        assert!(services.startup.second_starts.is_none());
        alone.window_closed();
    }

    /// What `main` does, over a config folder of the test's own: the first
    /// start counts itself and hands the later ones to its window; three
    /// more in a row are handed over without touching the folder, and the
    /// next run is a normal one.
    #[cfg(any(windows, unix))]
    #[test]
    fn three_quick_starts_are_handed_over_and_never_make_a_safe_start() {
        use futures::executor::block_on;
        use openrecord_telemetry::state_files::START_HISTORY_FILE;

        /// Longer than any machine takes.
        const PATIENT: Waits = Waits {
            answer: Duration::from_secs(120),
            ending: Duration::from_secs(120),
            starting: Duration::from_secs(120),
        };
        let args = |safe: bool| {
            let mut args = vec![OsString::from("openrecord")];
            args.extend(safe.then(|| OsString::from("--safe-mode")));
            args
        };
        let dir =
            std::env::temp_dir().join(format!("openrecord-one-instance-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let history = || std::fs::read_to_string(dir.join(START_HISTORY_FILE)).unwrap();
        let begin = |safe: bool| {
            begin_with(Some(&dir), args(safe), PATIENT, || {
                Run::begin(Some(&dir), args(safe), false)
            })
        };

        let (run, alone) = begin(false).expect("the first start");
        assert!(!run.mode().is_safe());
        assert_eq!(history(), "unfinished-starts 1\n");
        let mut services = UiServices::in_memory();
        services.startup = run.startup_services();
        alone.hand_to(&mut services);
        let mut window = services
            .startup
            .second_starts
            .as_ref()
            .and_then(|starts| starts.take())
            .expect("the window takes the starts");

        std::thread::scope(|scope| {
            for safe in [false, false, true] {
                let start = scope.spawn(move || begin(safe).is_none());
                let asked = block_on(window.next()).expect("the start reached the window");
                assert_eq!(asked.asked_for_safe_mode(), safe);
                asked.answer();
                assert!(start.join().unwrap(), "handed over");
                assert_eq!(history(), "unfinished-starts 1\n", "not counted");
            }
            assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);

            // The window closes; a start then waits for the exit, and is
            // a normal one that counts after it.
            alone.window_closed();
            let next = scope.spawn(move || {
                let (run, _alone) = begin(false).expect("it goes on");
                run.mode().is_safe()
            });
            run.settled();
            drop(alone);
            assert!(!next.join().unwrap());
        });
        assert_eq!(history(), "unfinished-starts 1\n", "the next run's own");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

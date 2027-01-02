//! Opens one of the windows people see first, with nothing behind it, for
//! `tools/ci/photograph-windows.ps1` to take a picture of on a CI runner:
//! nothing is installed and nothing is kept.
//!
//! `pictures <setup|working|installed|uninstall|update> <en|fr>`, or
//! `pictures app <en|fr> <dark|light>` for the app itself, whose page is
//! `OPENRECORD_UI_START` (debug builds). `alpha` in place of `app` is a
//! version that needs its reports (ADR-0380), closed while none is allowed.

// Without it a console opens, over the window.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
fn main() {
    windows_only::main();
}

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
mod windows_only {
    use std::sync::Arc;
    use std::time::Duration;

    use openrecord_application::ports::preferences::{AppearancePreferences, AppearanceTheme};
    use openrecord_application::ports::program_setup::{
        FolderLook, Found, ProgramSetup, SetupChoices, SetupDone, SetupProblem,
    };
    use openrecord_application::ports::system_languages::FixedLanguages;
    use openrecord_platform::{SystemAnimations, SystemHighContrast, SystemWindowBackdrop};
    use openrecord_setup::place;
    use openrecord_ui::{run, run_setup, SetupSystem, SetupTask, ThemeSettings, UiServices};

    /// A computer where it takes `takes` to install.
    struct Computer {
        takes: Duration,
    }

    impl Computer {
        fn work(&self) -> SetupDone {
            std::thread::sleep(self.takes);
            SetupDone { camera: true }
        }
    }

    impl ProgramSetup for Computer {
        fn find(&self) -> Found {
            Found {
                version: env!("CARGO_PKG_VERSION").to_owned(),
                installed: None,
                camera: Some(false),
                desktop: false,
                folder: format!("C:\\Program Files\\{}", place::FOLDER),
                needs: 180 * 1024 * 1024,
            }
        }
        /// As the installer completes and reads a folder, on a disk with
        /// room; no disk is looked at.
        fn look(&self, folder: &str) -> FolderLook {
            let folder = place::completed(folder);
            FolderLook {
                problem: place::check(&folder).err(),
                free: Some(200 * 1024 * 1024 * 1024),
                folder,
            }
        }
        fn install(&self, _: SetupChoices) -> Result<SetupDone, SetupProblem> {
            Ok(self.work())
        }
        fn update(&self) -> Result<SetupDone, SetupProblem> {
            Ok(self.work())
        }
        fn uninstall(&self) -> Result<SetupDone, SetupProblem> {
            Ok(self.work())
        }
        fn open(&self) {}
    }

    pub fn main() {
        let asked: Vec<String> = std::env::args().skip(1).collect();
        let asked: Vec<&str> = asked.iter().map(String::as_str).collect();
        let (what, language, theme) = match asked[..] {
            [what, language] => (what, language, "dark"),
            [what, language, theme] => (what, language, theme),
            _ => panic!("pictures <window> <language> [theme]"),
        };
        let languages = Arc::new(FixedLanguages::new([language]));
        if what == "app" || what == "alpha" {
            let mut services = UiServices::in_memory();
            services.system_languages = languages;
            services.startup.needs_telemetry = what == "alpha";
            services.window_backdrop = Arc::new(SystemWindowBackdrop::new());
            let theme = if theme == "light" {
                AppearanceTheme::Light
            } else {
                AppearanceTheme::Dark
            };
            services
                .preferences
                .save_appearance(AppearancePreferences {
                    theme,
                    ..ThemeSettings::default().to_preferences()
                })
                .expect("kept in memory");
            run(services, |opened| assert!(opened, "the window opened"));
            return;
        }
        let (task, takes) = match what {
            "setup" => (SetupTask::Install, 0),
            "working" => (SetupTask::Install, 120),
            "installed" => (SetupTask::Install, 1),
            "uninstall" => (SetupTask::Uninstall, 0),
            "update" => (SetupTask::Update, 120),
            _ => panic!("no window is called {what}"),
        };
        let system = SetupSystem {
            languages,
            contrast: Arc::new(SystemHighContrast),
            motion: Arc::new(SystemAnimations),
            backdrop: Arc::new(SystemWindowBackdrop::new()),
        };
        let computer = Computer {
            takes: Duration::from_secs(takes),
        };
        let _ = run_setup(Arc::new(computer), task, &system);
    }
}

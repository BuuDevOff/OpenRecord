//! A notification area and a list of programs the system starts, in memory.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use openrecord_application::ports::notification_area::{
    AreaCommandSender, AreaCommands, AreaMenu, NativeWindow, NotificationArea,
};
use openrecord_application::ports::system_start::{SystemStart, SystemStartError, SystemStarts};

use super::BackgroundServices;

/// The icon and what was asked of it.
pub struct FakeArea {
    pub shown: AtomicBool,
    pub menus: Mutex<Vec<AreaMenu>>,
    /// Each time the windows were hidden (`true`) or shown again.
    pub hidden: Mutex<Vec<bool>>,
    pub user: AreaCommandSender,
    commands: Mutex<Option<AreaCommands>>,
}

impl FakeArea {
    pub fn new() -> Arc<Self> {
        let (user, commands) = AreaCommands::channel();
        Arc::new(Self {
            shown: AtomicBool::new(true),
            menus: Mutex::default(),
            hidden: Mutex::default(),
            user,
            commands: Mutex::new(Some(commands)),
        })
    }

    pub fn menu(&self) -> AreaMenu {
        self.menus.lock().unwrap().last().expect("a menu").clone()
    }

    pub fn hidden(&self) -> Vec<bool> {
        self.hidden.lock().unwrap().clone()
    }
}

impl NotificationArea for FakeArea {
    fn show(&self, menu: AreaMenu) {
        self.menus.lock().unwrap().push(menu);
    }

    fn is_shown(&self) -> bool {
        self.shown.load(Ordering::SeqCst)
    }

    fn commands(&self) -> Option<AreaCommands> {
        self.commands.lock().unwrap().take()
    }

    fn set_hidden(&self, _windows: &[NativeWindow], hidden: bool) {
        self.hidden.lock().unwrap().push(hidden);
    }
}

/// What the system starts; `Err` refuses every change.
pub struct FakeStarts(pub Mutex<Result<SystemStart, SystemStartError>>);

impl SystemStarts for FakeStarts {
    fn state(&self) -> Result<SystemStart, SystemStartError> {
        *self.0.lock().unwrap()
    }

    fn set(&self, on: bool) -> Result<(), SystemStartError> {
        let mut state = self.0.lock().unwrap();
        // What the user turned off in the system stays off.
        if (*state)? != SystemStart::Refused {
            *state = Ok(if on {
                SystemStart::On
            } else {
                SystemStart::Off
            });
        }
        Ok(())
    }
}

/// The services over `area` and `starts`, with nothing on air.
pub fn services(area: &Arc<FakeArea>, starts: Option<Arc<FakeStarts>>) -> BackgroundServices {
    BackgroundServices {
        area: Arc::clone(area) as _,
        on_air: Arc::new(|| false),
        starts: starts.map(|starts| starts as _),
        started_by_system: false,
    }
}

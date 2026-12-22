//! Platform integration stand-ins (ADR-0065): they notify, keep awake,
//! register and prompt nothing.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use crossbeam_channel::{bounded, Sender};

use crate::ports::global_hotkeys::{
    Chord, ChordKey, GlobalHotkeys, HotkeyBinding, HotkeyError, HotkeyId, HotkeyRegistration,
    HotkeyState,
};
use crate::ports::keep_awake::{AwakeHold, AwakeReason, KeepAwake, KeepAwakeError};
use crate::ports::notifications::{Notice, NoticeTopic, NotifyError, SystemNotifier};
use crate::ports::system_permissions::{
    PermissionRequestError, SystemPermission, SystemPermissionState, SystemPermissions,
};

/// Keeps what was posted and withdrawn, for tests. It shows nothing.
#[derive(Debug, Default)]
pub struct InMemoryNotifier {
    posted: Mutex<Vec<Notice>>,
    withdrawn: Mutex<Vec<NoticeTopic>>,
    unavailable: AtomicBool,
}

impl InMemoryNotifier {
    /// Every notice posted, oldest first.
    #[must_use]
    pub fn posted(&self) -> Vec<Notice> {
        self.posted
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Every topic withdrawn, oldest first.
    #[must_use]
    pub fn withdrawn(&self) -> Vec<NoticeTopic> {
        self.withdrawn
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Answer [`NotifyError::Unavailable`] from now on, or stop doing so.
    pub fn set_unavailable(&self, unavailable: bool) {
        self.unavailable.store(unavailable, Ordering::SeqCst);
    }

    fn check(&self) -> Result<(), NotifyError> {
        if self.unavailable.load(Ordering::SeqCst) {
            Err(NotifyError::Unavailable)
        } else {
            Ok(())
        }
    }
}

impl SystemNotifier for InMemoryNotifier {
    fn post(&self, notice: &Notice) -> Result<(), NotifyError> {
        self.check()?;
        self.posted
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(notice.clone());
        Ok(())
    }

    fn withdraw(&self, topic: NoticeTopic) -> Result<(), NotifyError> {
        self.check()?;
        self.withdrawn
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(topic);
        Ok(())
    }
}

#[derive(Debug, Default)]
struct HoldCounts {
    recording: usize,
    streaming: usize,
    taken: usize,
    refusal: Option<KeepAwakeError>,
}

impl HoldCounts {
    fn live(&mut self, reason: AwakeReason) -> &mut usize {
        match reason {
            AwakeReason::Recording => &mut self.recording,
            AwakeReason::Streaming => &mut self.streaming,
        }
    }
}

/// Counts live holds per reason and can be told to refuse. It keeps
/// nothing awake.
#[derive(Debug, Default)]
pub struct InMemoryKeepAwake {
    counts: Arc<Mutex<HoldCounts>>,
}

impl InMemoryKeepAwake {
    /// Holds for `reason` taken and not yet dropped.
    #[must_use]
    pub fn held(&self, reason: AwakeReason) -> usize {
        *self
            .counts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .live(reason)
    }

    /// Holds taken since creation, dropped or not.
    #[must_use]
    pub fn taken(&self) -> usize {
        self.counts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .taken
    }

    /// Refuse every hold with `refusal` from now on; `None` accepts again.
    pub fn refuse(&self, refusal: Option<KeepAwakeError>) {
        self.counts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .refusal = refusal;
    }
}

impl KeepAwake for InMemoryKeepAwake {
    fn hold(&self, reason: AwakeReason) -> Result<AwakeHold, KeepAwakeError> {
        let mut counts = self.counts.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(refusal) = counts.refusal {
            return Err(refusal);
        }
        *counts.live(reason) += 1;
        counts.taken += 1;
        let shared = Arc::clone(&self.counts);
        Ok(AwakeHold::new(move || {
            let mut counts = shared.lock().unwrap_or_else(PoisonError::into_inner);
            let live = counts.live(reason);
            *live = live.saturating_sub(1);
        }))
    }
}

/// Presses a test may queue before the oldest is read.
const PRESS_QUEUE: usize = 16;

#[derive(Debug)]
struct LiveHotkeys {
    sender: Sender<HotkeyId>,
    active: Vec<HotkeyId>,
}

/// Follows the Windows adapter of ADR-0065: marks active every allowed
/// chord without the Windows key and other than F12, both reserved by the
/// system, and refused every other one; lets a test press them, and
/// pretend another program holds a chord. It registers nothing with the
/// system.
#[derive(Debug, Default)]
pub struct InMemoryGlobalHotkeys {
    live: Arc<Mutex<Option<LiveHotkeys>>>,
    /// Chords another program holds: they read as taken.
    elsewhere: Mutex<Vec<Chord>>,
    /// Registrations made, alive or not.
    registrations: AtomicUsize,
}

impl InMemoryGlobalHotkeys {
    /// From the next registration on, `chord` reads as held by another
    /// program, as when `RegisterHotKey` fails.
    pub fn hold_elsewhere(&self, chord: Chord) {
        self.elsewhere
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(chord);
    }

    /// How many registrations were made, alive or not.
    #[must_use]
    pub fn registrations(&self) -> usize {
        self.registrations.load(Ordering::SeqCst)
    }

    /// Press the hotkey `id`. Returns whether a registration is alive, `id`
    /// is active in it and the press was queued.
    pub fn press(&self, id: HotkeyId) -> bool {
        let live = self.live.lock().unwrap_or_else(PoisonError::into_inner);
        live.as_ref()
            .is_some_and(|live| live.active.contains(&id) && live.sender.try_send(id).is_ok())
    }

    /// Whether a registration is alive.
    #[must_use]
    pub fn is_registered(&self) -> bool {
        self.live
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
    }
}

impl GlobalHotkeys for InMemoryGlobalHotkeys {
    fn register(&self, bindings: &[HotkeyBinding]) -> Result<HotkeyRegistration, HotkeyError> {
        let mut live = self.live.lock().unwrap_or_else(PoisonError::into_inner);
        if live.is_some() {
            return Err(HotkeyError::Busy);
        }
        self.registrations.fetch_add(1, Ordering::SeqCst);
        let elsewhere = self
            .elsewhere
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let states: Vec<(HotkeyId, HotkeyState)> = bindings
            .iter()
            .map(|binding| {
                let state = if !windows_accepts(binding.chord) {
                    HotkeyState::Refused
                } else if elsewhere.contains(&binding.chord) {
                    HotkeyState::Taken
                } else {
                    HotkeyState::Active {
                        trigger: trigger(binding.chord),
                    }
                };
                (binding.id, state)
            })
            .collect();
        let active = states
            .iter()
            .filter(|(_, state)| matches!(state, HotkeyState::Active { .. }))
            .map(|(id, _)| *id)
            .collect();
        let (sender, pressed) = bounded(PRESS_QUEUE);
        *live = Some(LiveHotkeys { sender, active });
        let shared = Arc::clone(&self.live);
        Ok(HotkeyRegistration::new(states, pressed, move || {
            *shared.lock().unwrap_or_else(PoisonError::into_inner) = None;
        }))
    }
}

/// What the Windows adapter registers (ADR-0065): an allowed chord, not
/// with the Windows key and not F12, which `RegisterHotKey`'s page
/// reserves for the system and the debugger. The adapter refuses the
/// others without asking the system.
fn windows_accepts(chord: Chord) -> bool {
    chord.is_allowed() && !chord.modifiers.platform && chord.key != ChordKey::Function(12)
}

/// The chord as Windows users read it, for example "Ctrl+Shift+R". Never
/// called with the Windows key, which [`windows_accepts`] refuses.
fn trigger(chord: Chord) -> String {
    let modifiers = chord.modifiers;
    let mut parts: Vec<String> = [
        (modifiers.control, "Ctrl"),
        (modifiers.alt, "Alt"),
        (modifiers.shift, "Shift"),
    ]
    .into_iter()
    .filter(|(held, _)| *held)
    .map(|(_, name)| name.to_owned())
    .collect();
    parts.push(match chord.key {
        ChordKey::Letter(letter) => char::from(letter).to_string(),
        ChordKey::Digit(digit) => digit.to_string(),
        ChordKey::Function(number) => format!("F{number}"),
    });
    parts.join("+")
}

#[derive(Debug)]
struct PermissionTable {
    states: [SystemPermissionState; 2],
    pages: [Option<String>; 2],
    answer: Result<SystemPermissionState, PermissionRequestError>,
    requests: usize,
}

fn slot(permission: SystemPermission) -> usize {
    match permission {
        SystemPermission::Notifications => 0,
        SystemPermission::GlobalHotkeys => 1,
    }
}

/// States set by the test, and a configured answer that
/// [`SystemPermissions::request`] turns `NotDetermined` into. It prompts
/// nothing.
#[derive(Debug)]
pub struct InMemorySystemPermissions {
    table: Mutex<PermissionTable>,
}

impl Default for InMemorySystemPermissions {
    /// Every state `Unknown`, no settings page, and `Granted` as the answer.
    fn default() -> Self {
        Self {
            table: Mutex::new(PermissionTable {
                states: [SystemPermissionState::Unknown; 2],
                pages: [None, None],
                answer: Ok(SystemPermissionState::Granted),
                requests: 0,
            }),
        }
    }
}

impl InMemorySystemPermissions {
    /// Set where `permission` stands.
    pub fn set_state(&self, permission: SystemPermission, state: SystemPermissionState) {
        self.table
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .states[slot(permission)] = state;
    }

    /// What a request turns `NotDetermined` into, or the error it fails
    /// with.
    pub fn set_answer(&self, answer: Result<SystemPermissionState, PermissionRequestError>) {
        self.table
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .answer = answer;
    }

    /// Set the settings page of `permission`.
    pub fn set_settings_page(&self, permission: SystemPermission, page: Option<String>) {
        self.table
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pages[slot(permission)] = page;
    }

    /// How many times a permission was requested.
    #[must_use]
    pub fn requests(&self) -> usize {
        self.table
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .requests
    }
}

impl SystemPermissions for InMemorySystemPermissions {
    fn state(&self, permission: SystemPermission) -> SystemPermissionState {
        self.table
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .states[slot(permission)]
    }

    fn request(
        &self,
        permission: SystemPermission,
    ) -> Result<SystemPermissionState, PermissionRequestError> {
        let mut table = self.table.lock().unwrap_or_else(PoisonError::into_inner);
        table.requests += 1;
        let current = table.states[slot(permission)];
        if current != SystemPermissionState::NotDetermined {
            return Ok(current);
        }
        let answer = table.answer?;
        table.states[slot(permission)] = answer;
        Ok(answer)
    }

    fn settings_page(&self, permission: SystemPermission) -> Option<String> {
        self.table
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pages[slot(permission)]
        .clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::global_hotkeys::Modifiers;

    #[test]
    fn the_notifier_keeps_what_was_posted_and_withdrawn() {
        let notifier = InMemoryNotifier::default();
        let notice = Notice {
            topic: NoticeTopic::Storage,
            title: "Disk space is low".into(),
            body: "The recording will stop before the disk is full.".into(),
        };
        notifier.post(&notice).unwrap();
        notifier.withdraw(NoticeTopic::Storage).unwrap();
        assert_eq!(notifier.posted(), vec![notice.clone()]);
        assert_eq!(notifier.withdrawn(), vec![NoticeTopic::Storage]);
        notifier.set_unavailable(true);
        assert_eq!(notifier.post(&notice), Err(NotifyError::Unavailable));
        assert_eq!(
            notifier.withdraw(NoticeTopic::Stream),
            Err(NotifyError::Unavailable)
        );
        assert_eq!(notifier.posted().len(), 1);
    }

    fn binding(id: u16, modifiers: Modifiers, key: ChordKey) -> HotkeyBinding {
        HotkeyBinding {
            id: HotkeyId(id),
            description: "Start or stop recording".into(),
            chord: Chord { modifiers, key },
        }
    }

    #[test]
    fn hotkeys_register_once_and_report_presses() {
        let hotkeys = InMemoryGlobalHotkeys::default();
        let control_shift = Modifiers {
            control: true,
            shift: true,
            ..Modifiers::default()
        };
        let registration = hotkeys
            .register(&[
                binding(1, control_shift, ChordKey::Letter(b'R')),
                binding(2, Modifiers::default(), ChordKey::Letter(b'R')),
                binding(3, Modifiers::default(), ChordKey::Function(9)),
            ])
            .unwrap();
        assert_eq!(
            registration.states,
            vec![
                (
                    HotkeyId(1),
                    HotkeyState::Active {
                        trigger: "Ctrl+Shift+R".into()
                    }
                ),
                (HotkeyId(2), HotkeyState::Refused),
                (
                    HotkeyId(3),
                    HotkeyState::Active {
                        trigger: "F9".into()
                    }
                ),
            ]
        );
        assert!(matches!(hotkeys.register(&[]), Err(HotkeyError::Busy)));
        assert!(hotkeys.press(HotkeyId(1)));
        assert!(!hotkeys.press(HotkeyId(2)), "a refused chord never fires");
        assert!(hotkeys.press(HotkeyId(3)));
        assert_eq!(registration.pressed.try_recv(), Ok(HotkeyId(1)));
        assert_eq!(registration.pressed.try_recv(), Ok(HotkeyId(3)));
        assert!(registration.pressed.try_recv().is_err());
        for _ in 0..PRESS_QUEUE {
            assert!(hotkeys.press(HotkeyId(1)));
        }
        assert!(!hotkeys.press(HotkeyId(1)), "presses past the bound drop");

        drop(registration);
        assert!(!hotkeys.is_registered());
        assert!(!hotkeys.press(HotkeyId(1)));
        let again = hotkeys
            .register(&[binding(
                7,
                Modifiers {
                    alt: true,
                    ..Modifiers::default()
                },
                ChordKey::Digit(4),
            )])
            .unwrap();
        assert_eq!(
            again.states,
            vec![(
                HotkeyId(7),
                HotkeyState::Active {
                    trigger: "Alt+4".into()
                }
            )]
        );
    }

    #[test]
    fn a_chord_another_program_holds_reads_as_taken_and_never_fires() {
        let hotkeys = InMemoryGlobalHotkeys::default();
        let control_alt = Modifiers {
            control: true,
            alt: true,
            ..Modifiers::default()
        };
        let held = Chord {
            modifiers: control_alt,
            key: ChordKey::Letter(b'R'),
        };
        hotkeys.hold_elsewhere(held);
        let registration = hotkeys
            .register(&[
                binding(1, control_alt, ChordKey::Letter(b'R')),
                binding(2, control_alt, ChordKey::Letter(b'S')),
            ])
            .unwrap();
        assert_eq!(registration.states[0], (HotkeyId(1), HotkeyState::Taken));
        assert!(matches!(
            registration.states[1],
            (HotkeyId(2), HotkeyState::Active { .. })
        ));
        assert!(!hotkeys.press(HotkeyId(1)));
        assert!(hotkeys.press(HotkeyId(2)));
        assert_eq!(hotkeys.registrations(), 1);
    }

    #[test]
    fn hotkeys_refuse_what_the_windows_adapter_refuses() {
        let hotkeys = InMemoryGlobalHotkeys::default();
        let alt_win = Modifiers {
            alt: true,
            platform: true,
            ..Modifiers::default()
        };
        let control = Modifiers {
            control: true,
            ..Modifiers::default()
        };
        let registration = hotkeys
            .register(&[
                binding(1, alt_win, ChordKey::Digit(4)),
                binding(2, Modifiers::default(), ChordKey::Function(12)),
                binding(3, control, ChordKey::Function(12)),
                binding(4, Modifiers::default(), ChordKey::Function(11)),
            ])
            .unwrap();
        // Allowed by the port, reserved on Windows: the Windows key and
        // F12 with any modifiers.
        assert!(Chord {
            modifiers: alt_win,
            key: ChordKey::Digit(4)
        }
        .is_allowed());
        assert_eq!(
            registration.states,
            vec![
                (HotkeyId(1), HotkeyState::Refused),
                (HotkeyId(2), HotkeyState::Refused),
                (HotkeyId(3), HotkeyState::Refused),
                (
                    HotkeyId(4),
                    HotkeyState::Active {
                        trigger: "F11".into()
                    }
                ),
            ]
        );
        assert!(!hotkeys.press(HotkeyId(1)));
        assert!(!hotkeys.press(HotkeyId(2)));
        assert!(hotkeys.press(HotkeyId(4)));
    }

    #[test]
    fn a_request_answers_only_what_is_not_determined() {
        let permissions = InMemorySystemPermissions::default();
        assert_eq!(
            permissions.state(SystemPermission::Notifications),
            SystemPermissionState::Unknown
        );
        assert_eq!(
            permissions.request(SystemPermission::Notifications),
            Ok(SystemPermissionState::Unknown)
        );
        permissions.set_state(
            SystemPermission::GlobalHotkeys,
            SystemPermissionState::NotDetermined,
        );
        permissions.set_answer(Err(PermissionRequestError::Failed));
        assert_eq!(
            permissions.request(SystemPermission::GlobalHotkeys),
            Err(PermissionRequestError::Failed)
        );
        assert_eq!(
            permissions.state(SystemPermission::GlobalHotkeys),
            SystemPermissionState::NotDetermined
        );
        permissions.set_answer(Ok(SystemPermissionState::Denied));
        assert_eq!(
            permissions.request(SystemPermission::GlobalHotkeys),
            Ok(SystemPermissionState::Denied)
        );
        assert_eq!(
            permissions.state(SystemPermission::GlobalHotkeys),
            SystemPermissionState::Denied
        );
        assert_eq!(permissions.requests(), 3);
        assert_eq!(
            permissions.settings_page(SystemPermission::Notifications),
            None
        );
        permissions.set_settings_page(
            SystemPermission::Notifications,
            Some("ms-settings:notifications".into()),
        );
        assert_eq!(
            permissions.settings_page(SystemPermission::Notifications),
            Some("ms-settings:notifications".into())
        );
        assert_eq!(
            permissions.settings_page(SystemPermission::GlobalHotkeys),
            None
        );
    }
}

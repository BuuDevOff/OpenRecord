//! Open Record — platform integration.
//!
//! Houses the per-OS implementations of file dialogs, notifications,
//! clipboard, global and in-app hotkeys, DPI scaling, multi-monitor
//! awareness, accessibility hooks and window lifecycle, the resource
//! monitor ([`SystemResourceMonitor`]), the clock recordings are named
//! after ([`clock::local_time`]), the compositor settings that keep the
//! window's blurred backdrop ([`SystemWindowBackdrop`]) and the tracker
//! that tells whether a part of a window can be seen
//! ([`SystemExposureTracker`]), the display languages the user prefers
//! ([`SystemDisplayLanguages`]), the system's high-contrast and
//! transparency settings ([`SystemHighContrast`]), its animation setting
//! ([`SystemAnimations`]), the system's version and window
//! transparency for the capability report ([`SystemPlatformCapabilities`]),
//! the recycle bin the recordings library deletes to
//! ([`SystemRecycleBin`]), system notifications ([`SystemToasts`]), the
//! shortcuts that work while the app is in the background
//! ([`SystemGlobalHotkeys`]), the request that keeps the system awake while
//! a recording or a stream runs ([`SystemKeepAwake`]), whether notifications and global shortcuts are
//! allowed ([`SystemPermissionsAdapter`]) and, on Windows, the launcher that confines
//! plugin processes to their limits (`SystemPluginLauncher`, ADR-0269).
//! The web pages of browser sources are each drawn by a process of its own
//! ([`browser_source`], ADR-0313).
//!
//! See `TASK.md` sections 3 and 13.
//!
//! `unsafe` is denied crate-wide. Only the FFI modules of the resource
//! monitor (`resources/windows/ffi.rs`, `resources/macos/ffi.rs`), of the
//! clock (`clock/win32.rs`), of the window backdrop (`backdrop/win32.rs`),
//! of the exposure tracker (`exposure/windows/ffi.rs`), of the display
//! languages (`languages/win32.rs`), of the high-contrast and
//! transparency settings (`contrast/win32.rs`), of the animation setting (`motion/win32.rs`),
//! of the capability probe (`capabilities/win32.rs`) and of the recycle
//! bin (`recycle_bin/win32.rs` with its `volume.rs` and `sink.rs`), of
//! the toasts' app id (`toast/win32.rs`) and of Notification Center
//! (`toast/macos.rs`), of the clip notice
//! (`clip_notice/win32.rs`, `clip_notice/macos.rs`), of the notification
//! area (`notification_area/win32.rs`), of the start with the system
//! (`system_start/win32.rs`), of the package of the Store
//! (`package/win32.rs`, ADR-0472), of the global hotkeys
//! (`hotkeys/win32.rs`, `hotkeys/macos.rs` with its `carbon.rs` and
//! `keys.rs`), of the keep-awake power request
//! (`keep_awake/win32.rs`, `keep_awake/macos.rs`), of the instance guard
//! (`single_instance/win32.rs`), of the programs the rules wait for
//! (`programs/win32.rs`, ADR-0466) and of the plugin launcher
//! (`plugin_launcher/win32.rs`) allow it, and outside Windows those of the
//! clock (`clock/unix.rs`), of NVIDIA's library (`resources/nvml.rs`), of
//! the exposure tracker, the recycle bin and the computer
//! (`exposure/macos.rs`, `recycle_bin/macos.rs`, `computer/macos.rs`,
//! ADR-0398) and of the requests to quit (`system_quit/macos.rs`,
//! ADR-0489), with
//! `clippy::undocumented_unsafe_blocks` enabled (ADR-0015, ADR-0027,
//! ADR-0032, ADR-0034, ADR-0065, ADR-0118, ADR-0157, ADR-0161, ADR-0167,
//! ADR-0228, ADR-0241, ADR-0247, ADR-0248, ADR-0269, ADR-0397, same policy as ADR-0008 for
//! the capture crate). So do the modules that watch the keyboard, the mouse
//! and the gamepads (`inputs/win32.rs` with its folder, ADR-0461) and those that draw a browser source's page
//! (`browser_source/webview/`, ADR-0313).

#![deny(unsafe_code)]
#![deny(missing_docs)]

pub mod backdrop;
pub mod browser_source;
pub mod capabilities;
pub mod clip_notice;
pub mod clock;
pub mod computer;
pub mod contrast;
#[cfg(target_os = "linux")]
mod dbus;
#[cfg(target_os = "linux")]
mod desktop_settings;
pub mod exposure;
pub mod hotkeys;
pub mod inputs;
pub mod keep_awake;
pub mod languages;
pub mod media_sessions;
pub mod motion;
pub mod notification_area;
pub mod package;
pub mod permissions;
#[cfg(windows)]
pub mod plugin_launcher;
pub mod processor;
pub mod programs;
pub mod recycle_bin;
pub mod resources;
pub mod single_instance;
pub mod system_quit;
pub mod system_start;
pub mod toast;
#[cfg(target_os = "linux")]
mod x11;

pub use backdrop::SystemWindowBackdrop;
pub use capabilities::SystemPlatformCapabilities;
pub use clip_notice::SystemClipSignals;
pub use computer::{thread_time, Computer};
pub use contrast::SystemHighContrast;
pub use exposure::SystemExposureTracker;
pub use hotkeys::SystemGlobalHotkeys;
pub use keep_awake::SystemKeepAwake;
pub use languages::SystemDisplayLanguages;
pub use media_sessions::SystemMediaSessions;
pub use motion::SystemAnimations;
pub use notification_area::SystemNotificationArea;
pub use permissions::SystemPermissionsAdapter;
#[cfg(windows)]
pub use plugin_launcher::SystemPluginLauncher;
pub use processor::processor_name;
pub use programs::SystemPrograms;
pub use recycle_bin::SystemRecycleBin;
pub use resources::SystemResourceMonitor;
pub use system_quit::SystemQuitRequests;
pub use system_start::SystemStartup;
pub use toast::SystemToasts;

#[cfg(target_os = "windows")]
pub mod windows;

#[cfg(target_os = "linux")]
pub mod linux;

#[cfg(target_os = "macos")]
pub mod macos;

//! The Open Record installer and uninstaller (ADR-0371).

// No console window beside its own.
#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    #[cfg(windows)]
    std::process::exit(openrecord_setup::windows::run());
    #[cfg(not(windows))]
    {
        eprintln!("This installer is for Windows.");
        std::process::exit(1);
    }
}

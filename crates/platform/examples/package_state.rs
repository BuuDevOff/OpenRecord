//! What Windows says to a program of the Store's package (ADR-0472), without
//! a window. Run by hand inside a registered package; writes the answers to
//! the file given, and switches the startup task on, then off.

#[cfg(windows)]
fn main() {
    use std::fmt::Write as _;

    use openrecord_platform::{package, system_start, toast, SystemToasts};

    let mut said = String::new();
    let _ = writeln!(said, "packaged: {}", package::is_packaged());
    let _ = writeln!(said, "started by the task: {}", package::started_by_task());
    let _ = writeln!(said, "app id kept: {}", toast::adopt_app_user_model_id());
    let _ = writeln!(said, "toasts: {:?}", SystemToasts::open().map(|_| "open"));
    if package::is_packaged() {
        let program = std::env::current_exe().expect("this program");
        let starts = system_start::of_this_copy(&program).expect("Windows starts programs");
        let _ = writeln!(said, "start: {:?}", starts.state());
        let _ = writeln!(said, "on: {:?} {:?}", starts.set(true), starts.state());
        let _ = writeln!(said, "off: {:?} {:?}", starts.set(false), starts.state());
    }
    let local = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").expect("a folder"));
    let probe = local.join("OpenRecordPackageProbe.txt");
    let _ = writeln!(said, "write in AppData: {:?}", std::fs::write(&probe, "x"));
    let out = std::env::args_os().nth(1).expect("the file to write");
    std::fs::write(out, said).expect("write the answers");
}

#[cfg(not(windows))]
fn main() {}

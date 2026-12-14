//! Live check of the exposure tracker (ADR-0034) against the window of an
//! Open Record instance the caller started.
//!
//! ```text
//! cargo run -p openrecord-platform --example exposure_probe -- <pid>
//! cargo run -p openrecord-platform --example exposure_probe -- <pid> cost
//! ```
//!
//! Without `cost`, it watches the middle half of the instance's client area
//! and records every answer the tracker publishes, with the time since the
//! action that caused it: a window of its own over part of the region, over
//! all of it, moved away, hidden; two of its own windows together; one
//! raised from below the instance without moving; the instance minimised
//! and restored. With `cost`, it times single checks of that region with
//! the instance on top of the Z order and at its bottom.
//!
//! It moves, shows and hides only the windows it creates, and minimises,
//! restores, raises and lowers only the window of `<pid>`. It never reads a
//! window's title, class or process name. Windows only.
//!
//! It puts windows on the screen for several seconds and takes over the
//! instance's window: run it only on a desktop nobody is using.

#[cfg(windows)]
mod live;

#[cfg(windows)]
fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "openrecord_platform=debug".into()),
        )
        .init();
    let mut args = std::env::args().skip(1);
    let Some(pid) = args.next().and_then(|pid| pid.parse::<u32>().ok()) else {
        eprintln!("usage: exposure_probe <pid of an Open Record instance you started> [cost]");
        std::process::exit(2);
    };
    let cost = args.next().is_some_and(|mode| mode == "cost");
    if let Err(error) = live::run(pid, cost) {
        eprintln!("exposure_probe: {error}");
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("exposure_probe runs on Windows only: other platforms answer Unknown.");
}

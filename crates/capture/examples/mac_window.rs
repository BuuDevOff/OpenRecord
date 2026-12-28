//! A window for the live tests of the macOS capture to capture, in a
//! process of its own (`tests/sck_live.rs`, ADR-0385).
//!
//! It changes colour ten times a second, says `ready <window number>` on its
//! standard output, and obeys the lines of its standard input: `size <width>
//! <height>` in points, and `close`. It ends when its input does.

#[cfg(target_os = "macos")]
mod window {
    use std::io::{BufRead, Write};
    use std::sync::mpsc::{self, TryRecvError};

    use objc2::{MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSColor, NSWindow,
        NSWindowStyleMask,
    };
    use objc2_foundation::{ns_string, NSDate, NSPoint, NSRect, NSRunLoop, NSSize};

    pub fn run() {
        let main = MainThreadMarker::new().expect("the main thread");
        let app = NSApplication::sharedApplication(main);
        app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
        app.finishLaunching();
        let frame = NSRect::new(NSPoint::new(120.0, 120.0), NSSize::new(480.0, 320.0));
        // SAFETY: a window of this program's own, on the main thread, kept
        // by its variable and not released by closing.
        let window = unsafe {
            let window = NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(main),
                frame,
                NSWindowStyleMask::Titled | NSWindowStyleMask::Resizable,
                NSBackingStoreType::Buffered,
                false,
            );
            window.setReleasedWhenClosed(false);
            window
        };
        window.setTitle(ns_string!("Open Record capture test"));
        window.orderFrontRegardless();

        let (lines, orders) = mpsc::channel();
        std::thread::spawn(move || {
            for line in std::io::stdin().lock().lines().map_while(Result::ok) {
                if lines.send(line).is_err() {
                    return;
                }
            }
        });
        let mut said = false;
        for step in 0_u32.. {
            let red = if step % 2 == 0 { 1.0 } else { 0.8 };
            window.setBackgroundColor(Some(&NSColor::colorWithSRGBRed_green_blue_alpha(
                red, 0.0, 0.0, 1.0,
            )));
            NSRunLoop::currentRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.1));
            if !said {
                said = true;
                println!("ready {}", window.windowNumber());
                let _ = std::io::stdout().flush();
            }
            match orders.try_recv() {
                Ok(line) => {
                    let words: Vec<&str> = line.split_whitespace().collect();
                    match words[..] {
                        ["size", width, height] => window.setContentSize(NSSize::new(
                            width.parse().expect("a width"),
                            height.parse().expect("a height"),
                        )),
                        ["close"] => window.close(),
                        _ => eprintln!("unknown order"),
                    }
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => return,
            }
        }
    }
}

#[cfg(target_os = "macos")]
fn main() {
    window::run();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("mac_window runs on macOS only.");
}

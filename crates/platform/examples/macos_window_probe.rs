//! Checks on a real Mac desktop what the exposure tracker says of a window
//! as it is shown, covered, minimised and closed (ADR-0398). AppKit only
//! speaks to the main thread, which a test does not have, hence an example.
//! It opens two windows and ends with an error when an answer is wrong:
//!
//! `cargo run -p openrecord-platform --example macos_window_probe`

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("This probe is for macOS.");
}

#[cfg(target_os = "macos")]
fn main() {
    probe::run();
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)] // what AppKit declares unsafe
mod probe {
    use std::time::{Duration, Instant};

    use objc2::rc::Retained;
    use objc2::{MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSEventMask, NSView,
        NSWindow, NSWindowStyleMask,
    };
    use objc2_foundation::{NSDate, NSDefaultRunLoopMode, NSPoint, NSRect, NSSize, NSString};
    use openrecord_application::ports::exposure::{
        ClientRect, Exposure, ExposureTracker, ExposureWatch, NativeWindow,
    };
    use openrecord_platform::{
        Computer, SystemAnimations, SystemExposureTracker, SystemHighContrast,
        SystemPlatformCapabilities,
    };

    const REGION: ClientRect = ClientRect::new(20, 20, 220, 170);

    fn window(
        main: MainThreadMarker,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    ) -> Retained<NSWindow> {
        let frame = NSRect::new(NSPoint::new(x, y), NSSize::new(width, height));
        // SAFETY: a plain window; it is kept by this program, so it must not
        // release itself when it closes, which is set right after.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(main),
                frame,
                NSWindowStyleMask::Titled
                    | NSWindowStyleMask::Closable
                    | NSWindowStyleMask::Miniaturizable,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        // SAFETY: as above.
        unsafe { window.setReleasedWhenClosed(false) };
        window.setTitle(&NSString::from_str("Open Record probe"));
        window
    }

    /// Handle AppKit's events for `time`, as a program's main loop does: the
    /// window server tells what covers a window with one.
    fn turn(time: Duration) {
        let main = MainThreadMarker::new().expect("the main thread");
        let app = NSApplication::sharedApplication(main);
        let until = NSDate::dateWithTimeIntervalSinceNow(time.as_secs_f64());
        // SAFETY: a name AppKit defines and never changes.
        let mode = unsafe { NSDefaultRunLoopMode };
        while let Some(event) = app.nextEventMatchingMask_untilDate_inMode_dequeue(
            NSEventMask::Any,
            Some(&until),
            mode,
            true,
        ) {
            app.sendEvent(&event);
        }
    }

    fn expect(watch: &ExposureWatch, wanted: Exposure, when: &str) {
        let began = Instant::now();
        while watch.exposure() != wanted && began.elapsed() < Duration::from_secs(10) {
            turn(Duration::from_millis(20));
        }
        println!("{when}: {:?} after {:?}", watch.exposure(), began.elapsed());
        assert_eq!(watch.exposure(), wanted, "{when}");
    }

    pub fn run() {
        use openrecord_application::ports::system_capabilities::PlatformCapabilities;
        use openrecord_application::ports::system_contrast::SystemContrast;
        use openrecord_application::ports::system_motion::SystemMotion;

        println!("{:?}", Computer::read());
        println!(
            "reduced motion {:?}, contrast {}, reduced transparency {}, transparency {:?}",
            SystemAnimations.reduces_motion(),
            SystemHighContrast.high_contrast(),
            SystemHighContrast.reduces_transparency(),
            SystemPlatformCapabilities.window_transparency(),
        );

        let main = MainThreadMarker::new().expect("the main thread");
        let app = NSApplication::sharedApplication(main);
        app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
        app.finishLaunching();

        let watched = window(main, 200.0, 200.0, 400.0, 300.0);
        watched.makeKeyAndOrderFront(None);
        turn(Duration::from_millis(500));
        let view: Retained<NSView> = watched.contentView().expect("a view");
        let native = NativeWindow::from_raw(Retained::as_ptr(&view) as isize);

        let tracker = SystemExposureTracker::new();
        let watch = tracker.watch(native, REGION);
        expect(&watch, Exposure::Visible, "shown");
        println!("refresh rate: {:?}", watch.refresh_rate());

        let cover = window(main, 100.0, 100.0, 700.0, 550.0);
        cover.orderFrontRegardless();
        expect(&watch, Exposure::Covered, "under another window");
        cover.orderOut(None);
        expect(&watch, Exposure::Visible, "uncovered");

        watched.miniaturize(None);
        expect(&watch, Exposure::Minimized, "minimised");
        watched.deminiaturize(None);
        expect(&watch, Exposure::Visible, "restored");

        let elsewhere =
            std::thread::spawn(move || SystemExposureTracker::check_now(native, REGION))
                .join()
                .expect("the thread ends");
        assert_eq!(elsewhere, Exposure::Unknown, "away from the main thread");

        watched.close();
        expect(&watch, Exposure::Hidden, "closed");
        drop(watch);
        println!("all as expected");
    }
}

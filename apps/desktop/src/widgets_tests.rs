//! The canvases the app composes hold the chat and the alerts its views
//! use (ADR-0331), built by the composition root's own functions. What
//! they draw is in `recording/windows/widget_tests.rs`. Nothing is
//! started: no window, capture, encoder or camera is opened.

use std::sync::Arc;

use openrecord_application::ports::program::StillImageLoader;
use openrecord_capture::ImageFileLoader;
use openrecord_media_core::{MediaClock, SystemMediaClock};
use openrecord_ui::UiServices;

use crate::sound;

/// How many hold the chat and the alerts of `services`.
fn holders(services: &UiServices) -> (usize, usize) {
    (
        Arc::strong_count(&services.chat),
        Arc::strong_count(&services.alerts),
    )
}

#[test]
fn every_canvas_of_the_app_holds_the_chat_and_the_alerts_of_the_views() {
    let services = UiServices::in_memory();
    let alone = holders(&services);
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let images: Arc<dyn StillImageLoader> = Arc::new(ImageFileLoader::new());
    let audio = Arc::new(sound::AppAudio::unavailable(
        sound::NoSound::NoDevices,
        sound::AudioEncoders::platform(),
    ));
    // Composed on Windows only so far.
    let held = if cfg!(windows) {
        (alone.0 + 1, alone.1 + 1)
    } else {
        alone
    };

    // Record, Go Live and the canvases beside them.
    let program = crate::program_and_canvases(&services, &clock, &audio, &images);
    assert_eq!(holders(&services), held, "the program");
    drop(program);
    assert_eq!(holders(&services), alone, "let go with the program");

    // The virtual camera.
    let camera = crate::fed_camera(&services, images, &clock);
    assert_eq!(holders(&services), held, "the camera");
    drop(camera);
    assert_eq!(holders(&services), alone, "let go with the camera");

    // A widget joins no chat by itself.
    assert!(services.chat.channels().is_empty());
}

//! Live checks of the Media Foundation video device catalog (ADR-0108).
//!
//! Both tests are ignored: they talk to the machine's real devices. Run
//! them by hand on a machine whose owner agrees, with
//! `cargo test -p openrecord-capture --test mf_video_devices_live -- --ignored`.
//! The first only lists devices from their attributes. The second
//! activates the first device's media source to read its modes (no stream
//! is started), which Windows may show as camera access in its privacy
//! settings. Device names and ids are not printed.

#![cfg(windows)]

use openrecord_application::ports::video_devices::{VideoDeviceCatalog, VideoDeviceError};
use openrecord_application::services::video_devices::{negotiate_mode, ModeRequest};
use openrecord_capture::windows::video_devices::MediaFoundationVideoDevices;

#[test]
#[ignore = "lists the machine's real video devices"]
fn lists_video_devices_without_activating_them() {
    let catalog = MediaFoundationVideoDevices::new();
    let devices = catalog.devices().expect("listing video devices");
    println!("{} video device(s)", devices.len());
    for device in &devices {
        assert_ne!(device.id.as_str(), "");
    }
}

#[test]
#[ignore = "activates the first real video device's media source to read its modes"]
fn reads_the_modes_of_the_first_device_and_negotiates_one() {
    let catalog = MediaFoundationVideoDevices::new();
    let devices = catalog.devices().expect("listing video devices");
    let Some(device) = devices.first() else {
        println!("no video device: nothing to read");
        return;
    };
    match catalog.modes(&device.id) {
        Ok(modes) => {
            println!("{} mode(s)", modes.len());
            for mode in &modes {
                println!(
                    "{}x{} {}/{} {}",
                    mode.width, mode.height, mode.frame_rate.num, mode.frame_rate.den, mode.format
                );
            }
            match negotiate_mode(&modes, &ModeRequest::default()) {
                Ok(chosen) => println!("default request: mode {}", chosen.index),
                Err(refusal) => println!("default request refused: {refusal}"),
            }
        }
        Err(VideoDeviceError::AccessDenied) => println!("camera access is off in Settings"),
        Err(error) => panic!("reading modes failed: {error}"),
    }
}

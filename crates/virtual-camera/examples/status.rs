//! Print the virtual camera status of this machine.
//!
//! Read-only: it reads the OS version and the installation's registry
//! keys (or sysfs on Linux). It never creates a camera.
//!
//! ```text
//! cargo run -p openrecord-virtual-camera --example status
//! ```

use openrecord_application::ports::virtual_camera::VirtualCameraStatus;

fn main() {
    let camera = openrecord_virtual_camera::platform_virtual_camera();
    match camera.status() {
        VirtualCameraStatus::Unsupported { reason } => println!("unsupported: {reason}"),
        VirtualCameraStatus::NotInstalled { reason } => println!("not installed: {reason}"),
        VirtualCameraStatus::Ready => println!("ready"),
        VirtualCameraStatus::Running => println!("running"),
    }
}

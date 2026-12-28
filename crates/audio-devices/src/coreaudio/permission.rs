//! The user's permission to record a microphone (macOS).

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::sync::Once;

use block2::RcBlock;
use objc2::msg_send;
use objc2::runtime::{AnyClass, Bool};
use objc2_foundation::{ns_string, NSBundle, NSString};
use openrecord_application::ports::audio::AudioDeviceError;

#[link(name = "AVFoundation", kind = "framework")]
unsafe extern "C" {
    static AVMediaTypeAudio: Option<&'static NSString>;
}

/// `AVAuthorizationStatus`.
const NOT_DETERMINED: isize = 0;
const RESTRICTED: isize = 1;
const DENIED: isize = 2;
const AUTHORIZED: isize = 3;

/// Why the microphone may not be read in the state `status`, `None` when
/// it may. `declared` tells whether the application says what it wants the
/// microphone for, without which macOS ends it when it asks.
fn refusal(status: isize, declared: bool) -> Option<&'static str> {
    match status {
        AUTHORIZED => None,
        DENIED => Some(
            "macOS does not let Open Record use the microphone; allow it in System Settings, \
             Privacy & Security, Microphone",
        ),
        RESTRICTED => Some("the microphone is blocked by a restriction set on this Mac"),
        _ if !declared => Some(
            "this copy of Open Record cannot ask for the microphone: its Info.plist does not say \
             what it is for",
        ),
        _ => Some(
            "macOS is asking whether Open Record may use the microphone; it starts once you allow \
             it",
        ),
    }
}

/// Whether macOS lets this application read the microphone. The first call
/// makes macOS ask the user when nobody has answered yet, and does not
/// wait for the answer.
///
/// # Errors
///
/// [`AudioDeviceError::Unsupported`] saying what to do.
pub fn microphone() -> Result<(), AudioDeviceError> {
    // SAFETY: a constant of the framework linked above.
    let audio = unsafe { AVMediaTypeAudio };
    let (Some(class), Some(audio)) = (AnyClass::get(c"AVCaptureDevice"), audio) else {
        return Err(AudioDeviceError::Unsupported(
            "macOS could not tell whether the microphone may be used".into(),
        ));
    };
    // SAFETY: `+[AVCaptureDevice authorizationStatusForMediaType:]`
    // (macOS 10.14) takes a media type and returns an NSInteger.
    let status: isize = unsafe { msg_send![class, authorizationStatusForMediaType: audio] };
    let declared = declared();
    if status == NOT_DETERMINED && declared {
        static ASKED: Once = Once::new();
        ASKED.call_once(|| {
            let answered = RcBlock::new(|allowed: Bool| {
                tracing::info!(
                    allowed = allowed.as_bool(),
                    "microphone permission answered"
                );
            });
            // SAFETY: a media type and a block taking a BOOL, which the
            // method copies; the reason macOS shows is declared.
            unsafe {
                let () = msg_send![
                    class,
                    requestAccessForMediaType: audio,
                    completionHandler: &*answered
                ];
            };
        });
    }
    refusal(status, declared).map_or(Ok(()), |why| Err(AudioDeviceError::Unsupported(why.into())))
}

/// Whether the application says what it wants the microphone for. A program
/// outside a bundle, run from a terminal, asks in the terminal's name.
fn declared() -> bool {
    let bundle = NSBundle::mainBundle();
    bundle.bundleIdentifier().is_none()
        || bundle
            .objectForInfoDictionaryKey(ns_string!("NSMicrophoneUsageDescription"))
            .is_some()
}

/// Whether instances of `class` answer `selector`.
pub fn answers(class: &AnyClass, selector: objc2::runtime::Sel) -> bool {
    class.instance_method(selector).is_some()
}

#[cfg(test)]
mod tests {
    use objc2::sel;

    use super::*;

    #[test]
    fn every_refusal_says_what_to_do() {
        assert_eq!(refusal(AUTHORIZED, false), None);
        let denied = refusal(DENIED, true).unwrap();
        assert!(denied.contains("System Settings"), "{denied}");
        assert!(refusal(RESTRICTED, true).unwrap().contains("restriction"));
        assert!(refusal(NOT_DETERMINED, true).unwrap().contains("asking"));
        let silent = refusal(NOT_DETERMINED, false).unwrap();
        assert!(silent.contains("Info.plist"), "{silent}");
    }

    #[test]
    #[ignore = "makes macOS ask for the microphone when nobody has answered yet"]
    fn the_permission_is_read_live() {
        println!("microphone: {:?}", microphone());
    }

    #[test]
    fn a_class_is_asked_for_its_methods() {
        let class = AnyClass::get(c"NSBundle").unwrap();
        assert!(answers(class, sel!(bundleIdentifier)));
        assert!(!answers(class, sel!(initStereoMixdownOfProcesses:)));
    }
}

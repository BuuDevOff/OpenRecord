//! The English table of the upload and the relay (ADR-0179): their
//! section on the Destinations page of Settings.

use super::Key;

/// The keys of the upload and the relay with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (
        Key::DestinationPlainRtmp,
        "RTMP is not encrypted: anyone on the way can read the stream key. Choose RTMPS \
         when the service offers it.",
    ),
    (Key::UploadSection, "Upload and relay"),
    (
        Key::UploadUnavailable,
        "The upload and the relay cannot be set in this build.",
    ),
    (Key::UploadReading, "Reading the upload settings…"),
    (
        Key::UploadReadFailed,
        "Could not read the upload settings: {reason}",
    ),
    (Key::UploadSpeed, "Upload speed (kb/s)"),
    (
        Key::UploadSpeedHelp,
        "Go Live warns before it starts when the stream needs more than this. Leave it empty \
         if you do not know it.",
    ),
    (
        Key::UploadSpeedNotANumber,
        "Type a whole number of kb/s, or leave the field empty.",
    ),
    (Key::UploadSpeedOutOfRange, "Type a number from 1 to {max}."),
    (Key::UploadSpeedSave, "Save upload speed"),
    (Key::UploadRelay, "Relay"),
    (
        Key::UploadRelayHelp,
        "A relay is a server of yours that receives the stream once and forwards it to your \
         channels. While it is on, Go Live sends the stream to the relay only.",
    ),
    (Key::UploadRelayUrl, "Relay server URL"),
    (
        Key::UploadRelayUrlHelp,
        "An rtmp:// or rtmps:// address, without the stream key.",
    ),
    (
        Key::UploadRelayUrlRefused,
        "This address cannot be used: {reason}.",
    ),
    (Key::UploadRelayKeyField, "Relay stream key"),
    (
        Key::UploadRelayKeyNew,
        "Paste the relay's stream key, if it takes one",
    ),
    (
        Key::UploadRelayKeySaved,
        "A key is saved; type a new one to replace it",
    ),
    (Key::UploadRelaySwitch, "Stream through the relay"),
    (
        Key::UploadRelaySwitchHelp,
        "Off: Go Live sends the stream to each enabled destination itself.",
    ),
    (Key::UploadRelaySave, "Save relay"),
    (Key::UploadRelayRemove, "Remove relay"),
    (
        Key::UploadSaved,
        "Saved. Go Live uses it from its next start.",
    ),
    (Key::UploadNotSaved, "Could not save the change: {reason}"),
    (
        Key::SearchWordsUpload,
        "Bandwidth, speed, relay, restream, server",
    ),
];

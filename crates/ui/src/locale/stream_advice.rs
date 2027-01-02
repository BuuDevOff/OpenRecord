//! What to do about a channel that failed, said after why: on its row of
//! the Channels panel and in its notification.

use openrecord_application::ports::streaming::StreamFailure;

use super::{text, Key, Language};

/// What the user can do about `failure`, in whole sentences.
pub(crate) fn stream_advice(failure: StreamFailure, language: Language) -> &'static str {
    let key = match failure {
        // Its canvas turned off reads the same as a missing key.
        StreamFailure::NotConfigured => Key::StreamDoSetup,
        StreamFailure::Rejected => Key::StreamDoKey,
        StreamFailure::UnsupportedProtocol | StreamFailure::UnsupportedCodec => Key::StreamDoCodec,
        StreamFailure::NoAacEncoder => Key::StreamDoAac,
        StreamFailure::InvalidServerUrl | StreamFailure::HostNotFound => Key::StreamDoAddress,
        StreamFailure::ConnectionRefused
        | StreamFailure::TimedOut
        | StreamFailure::Handshake
        | StreamFailure::Protocol => Key::StreamDoServer,
        StreamFailure::ConnectionLost | StreamFailure::Stalled => Key::StreamDoNetwork,
        StreamFailure::Certificate | StreamFailure::Tls => Key::StreamDoCertificate,
        StreamFailure::PluginNotRunning
        | StreamFailure::PluginBehind
        | StreamFailure::PluginRefused => Key::StreamDoPlugin,
        StreamFailure::Internal => Key::StreamDoAgain,
    };
    text(key, language)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_failure_says_what_to_do_in_each_language() {
        for failure in StreamFailure::ALL {
            let english = stream_advice(failure, Language::English);
            assert!(english.ends_with('.'), "{english}");
            for language in Language::ALL.into_iter().skip(1) {
                let said = stream_advice(failure, language);
                assert!(said.ends_with('.'), "{said}");
                assert_ne!(english, said);
            }
        }
        // Some platforms close the connection of a wrong key without a word.
        for (language, key) in [
            (Language::English, "stream"),
            (Language::French, "stream"),
            (Language::Portuguese, "chave de transmissão"),
            (Language::Spanish, "clave de transmisión"),
            (Language::German, "Streamschlüssel"),
            (Language::Russian, "ключ потока"),
        ] {
            let lost = stream_advice(StreamFailure::ConnectionLost, language);
            assert!(lost.contains(key), "{lost}");
        }
        assert!(stream_advice(StreamFailure::ConnectionLost, Language::English).contains("key"));
        // A channel whose canvas is off, and a WHIP one turned on during a
        // recording that goes out with a delay, need more than their key or
        // their codec looked at.
        for (failure, english, french) in [
            (
                StreamFailure::NotConfigured,
                "this canvas is on",
                "ce canevas est allumé",
            ),
            (
                StreamFailure::UnsupportedCodec,
                "stop the recording",
                "pendant un enregistrement, arrêtez-le",
            ),
        ] {
            assert!(stream_advice(failure, Language::English).contains(english));
            assert!(stream_advice(failure, Language::French).contains(french));
        }
    }
}

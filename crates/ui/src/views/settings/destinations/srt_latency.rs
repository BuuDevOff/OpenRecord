//! The latency of an SRT destination, and what SRT and WHIP carry
//! (ADR-0312).
//!
//! The latency is an option of the server address
//! (`srt://host:port?latency=200`), the way SRT tools write it, so it is
//! saved with the address and nowhere else. The form shows it in a field
//! of its own: it is taken out of the address when an edit opens, and put
//! back when the form is saved.

use gpui::{div, prelude::*, Context, Div, Entity};
use openrecord_domain::platform::PlatformInfo;
use openrecord_domain::stream::srt::{
    parse_latency, split_latency, with_latency, SrtOptionProblem, SrtOptions, DEFAULT_LATENCY_MS,
    MAX_LATENCY_MS, MIN_LATENCY_MS,
};
use openrecord_domain::stream::{Destination, Protocol};

use super::form::{automatic_endpoint, FormModel};
use crate::components::{field, FieldMessage, FieldState, TextInput};
use crate::locale::{fill, text, Key, Language};
use crate::theme::Palette;
use crate::tokens::{px, spacing};
use crate::views::settings::page::note;

/// Longest text the field takes, in bytes: more than a latency needs, so
/// one written in microseconds is said, not cut.
const FIELD_BYTES: usize = 12;

/// The latency field of the form.
#[derive(Debug)]
pub(super) struct Latency {
    pub input: Entity<TextInput>,
    /// Why the text was refused by the last validation.
    pub error: Option<String>,
}

/// `destination` without the latency its address asks for, and that
/// latency as written. An address that is then a documented one of
/// `platform` is shown as such.
pub(super) fn taken_out(
    destination: &Destination,
    platform: &PlatformInfo,
) -> (Destination, String) {
    let mut shown = destination.clone();
    let Some(url) = destination
        .ingest_url
        .as_deref()
        .filter(|_| destination.protocol == Protocol::Srt)
    else {
        return (shown, String::new());
    };
    let (address, latency) = split_latency(url);
    let Some(latency) = latency else {
        return (shown, String::new());
    };
    let automatic = automatic_endpoint(platform, Protocol::Srt);
    shown.ingest_url =
        (automatic.map(|endpoint| endpoint.url) != Some(address.as_str())).then_some(address);
    (shown, latency.to_owned())
}

/// The latency typed: `None` for an empty field.
pub(super) fn check(typed: &str, language: Language) -> Result<Option<u32>, String> {
    let typed = typed.trim();
    if typed.is_empty() {
        return Ok(None);
    }
    parse_latency(typed)
        .map(Some)
        .ok_or_else(|| range_text(Key::TransportLatencyWrong, language))
}

/// The address to save for an SRT destination: `ingest_url`, or the
/// platform's own server, asking for `latency`.
pub(super) fn put_back(
    ingest_url: Option<String>,
    latency: Option<u32>,
    platform: &PlatformInfo,
) -> Option<String> {
    let Some(latency) = latency else {
        return ingest_url;
    };
    let automatic = || automatic_endpoint(platform, Protocol::Srt).map(|e| e.url.to_owned());
    ingest_url
        .or_else(automatic)
        .map(|url| with_latency(&url, latency))
}

/// Why the address `url`, or one of its options, is refused, if it is.
pub(super) fn options_error(url: &str, language: Language) -> Option<String> {
    let key = match SrtOptions::of_url(url).err()? {
        SrtOptionProblem::Server => Key::TransportSrtServer,
        SrtOptionProblem::Latency => Key::TransportLatencyWrong,
        SrtOptionProblem::KeyLength => Key::TransportSrtKeyLength,
        SrtOptionProblem::Mode => Key::TransportSrtMode,
        SrtOptionProblem::Secret => Key::TransportSrtSecret,
    };
    Some(range_text(key, language))
}

fn range_text(key: Key, language: Language) -> String {
    fill(
        key,
        language,
        &[
            ("min", &MIN_LATENCY_MS.to_string()),
            ("max", &MAX_LATENCY_MS.to_string()),
            ("default", &DEFAULT_LATENCY_MS.to_string()),
        ],
    )
}

impl Latency {
    pub(super) fn new<V: 'static>(saved: &str, cx: &mut Context<'_, V>) -> Self {
        let input = cx.new(|cx| {
            TextInput::named(
                Key::TransportLatencyAutomatic,
                Key::TransportLatency,
                FIELD_BYTES,
                cx,
            )
            .with_text(saved)
        });
        Self { input, error: None }
    }

    /// The field and its message, for [`section`].
    pub(super) fn shown(&self) -> (Entity<TextInput>, Option<String>) {
        (self.input.clone(), self.error.clone())
    }

    /// Check the field and the options of the address `url`, for an SRT
    /// destination: the latency typed, if any, or a refusal, whose message
    /// is shown where it belongs. Another protocol has no latency.
    pub(super) fn validate<V: 'static>(
        &mut self,
        model: &mut FormModel,
        url: &str,
        cx: &mut Context<'_, V>,
    ) -> Result<Option<u32>, ()> {
        self.error = None;
        let mut latency = None;
        if model.protocol == Protocol::Srt {
            let language = crate::locale::language(cx);
            match check(self.input.read(cx).text(), language) {
                Ok(typed) => latency = typed,
                Err(error) => self.error = Some(error),
            }
            if model.url_required() && model.errors.url.is_none() {
                model.errors.url = options_error(url, language);
            }
        }
        let state = if self.error.is_some() {
            FieldState::Invalid
        } else {
            FieldState::Normal
        };
        self.input
            .update(cx, |input, cx| input.set_state(state, cx));
        if self.error.is_none() && model.errors.url.is_none() {
            Ok(latency)
        } else {
            Err(())
        }
    }
}

/// Under the server: what the protocol carries, and for SRT the latency.
/// Nothing for RTMP, which carries whatever the app streams.
pub(super) fn section(
    protocol: Protocol,
    (latency, error): (Entity<TextInput>, Option<String>),
    language: Language,
    palette: &Palette,
) -> Option<Div> {
    let carries = match protocol {
        Protocol::Rtmp | Protocol::Rtmps | Protocol::Plugin => return None,
        Protocol::Srt => Key::TransportSrtCarries,
        Protocol::Whip => Key::TransportWhipCarries,
    };
    let section = div()
        .flex()
        .flex_col()
        .gap(px(spacing::M))
        .child(note(text(carries, language), palette));
    Some(if protocol == Protocol::Srt {
        section.child(field(
            text(Key::TransportLatency, language),
            latency,
            FieldMessage::error_or_help(error, range_text(Key::TransportLatencyHelp, language)),
            palette,
        ))
    } else {
        section
    })
}

#[cfg(test)]
mod tests {
    use openrecord_domain::ids::DestinationId;
    use openrecord_domain::platform::{find, PlatformId};

    use super::*;

    fn destination(platform: &str, url: Option<&str>) -> Destination {
        Destination {
            id: DestinationId::from_raw(1),
            platform: PlatformId::new(platform),
            channel: "nova".to_owned(),
            protocol: Protocol::Srt,
            ingest_url: url.map(str::to_owned),
            enabled: true,
        }
    }

    #[test]
    fn a_latency_goes_out_of_the_address_and_back() {
        let restream = find(&PlatformId::new("restream")).unwrap();
        let server = automatic_endpoint(restream, Protocol::Srt).unwrap().url;
        let saved = put_back(None, Some(400), restream);
        assert_eq!(
            saved.as_deref(),
            Some(format!("{server}?latency=400").as_str())
        );
        // The platform's own server again, not an address of the user's.
        let (shown, latency) = taken_out(&destination("restream", saved.as_deref()), restream);
        assert_eq!((shown.ingest_url, latency.as_str()), (None, "400"));

        let own = "srt://ingest.example:9000?pbkeylen=32";
        let saved = put_back(Some(own.to_owned()), Some(400), restream);
        let (shown, latency) = taken_out(&destination("restream", saved.as_deref()), restream);
        assert_eq!(shown.ingest_url.as_deref(), Some(own));
        assert_eq!(latency, "400");
        // Without one, nothing changes.
        assert_eq!(put_back(None, None, restream), None);
        assert_eq!(
            put_back(Some(own.to_owned()), None, restream).as_deref(),
            Some(own)
        );
        let (shown, latency) = taken_out(&destination("restream", Some(own)), restream);
        assert_eq!(shown.ingest_url.as_deref(), Some(own));
        assert_eq!(latency, "");
    }

    #[test]
    fn the_open_field_follows_a_change_of_language() {
        use crate::locale::{choose, LanguageChoice};

        let app = gpui::TestAppContext::single();
        let latency = app.update(|cx| {
            let mut field = None;
            let _form = cx.new(|cx| field = Some(Latency::new("250", cx)));
            field.expect("made")
        });
        for language in [Language::French, Language::English] {
            app.update(|cx| choose(LanguageChoice::Fixed(language), cx));
            app.update(|cx| {
                assert_eq!(
                    latency.input.read(cx).labels(),
                    [
                        text(Key::TransportLatencyAutomatic, language),
                        text(Key::TransportLatency, language),
                    ]
                );
            });
        }
    }

    #[test]
    fn a_latency_is_a_number_in_range_or_nothing() {
        let language = Language::English;
        assert_eq!(check("  ", language), Ok(None));
        assert_eq!(check(" 200 ", language), Ok(Some(200)));
        for typed in ["19", "8001", "200000", "2 s", "-5"] {
            let error = check(typed, language).unwrap_err();
            assert!(error.contains("20") && error.contains("8000"), "{error}");
        }
    }

    #[test]
    fn an_address_without_a_port_is_said_before_going_live() {
        for language in [Language::English, Language::French] {
            for url in ["srt://ingest.example", "srt://ingest.example:9000/live"] {
                let message = options_error(url, language).unwrap();
                assert!(message.contains("srt://"), "{message}");
            }
        }
    }

    /// Reordered pictures and a pipeline that already runs end in "codec
    /// not accepted" at Go Live: what to do is said here, in the words of
    /// Settings > Output.
    #[test]
    fn what_whip_needs_is_said_in_the_words_of_the_output_page() {
        for (language, recording) in [
            (Language::English, "recording"),
            (Language::French, "enregistrement"),
        ] {
            let carries = text(Key::TransportWhipCarries, language).to_lowercase();
            let b_frames = text(Key::OutputEncoderBFrames, language).to_lowercase();
            assert!(carries.contains(&b_frames), "{carries}");
            assert!(carries.contains(recording), "{carries}");
        }
    }

    #[test]
    fn options_a_caller_cannot_honour_are_said_in_both_languages() {
        for language in [Language::English, Language::French] {
            let error = |query: &str| options_error(&format!("srt://h:1?{query}"), language);
            assert_eq!(error("latency=200&pbkeylen=16"), None);
            for query in ["latency=5", "pbkeylen=7", "mode=listener", "streamid=x"] {
                let message = error(query).unwrap();
                assert!(!message.contains('{'), "{message}");
            }
        }
    }
}

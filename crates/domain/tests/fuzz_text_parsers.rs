//! Malformed and randomized text for the domain's parsers
//! (`docs/security/fuzzing.md`): recording file name templates and the
//! names they render, plugin identifiers, versions and version ranges,
//! the app's own version, Instant Delay entries, track language codes and
//! the options of SRT addresses. All of them read text a user typed or a file or server gave.
//!
//! Each must parse or refuse without a panic or a hang. Rendered file
//! names must also keep the promise of `naming.rs` whatever the template
//! and the scene and canvas names: no character a file name cannot hold
//! on Windows, macOS or Linux, no leading or trailing space or dot, and
//! at most 255 bytes.

#[path = "../../../tests/fuzz/harness.rs"]
mod harness;

use openrecord_domain::audio_routing::Language;
use openrecord_domain::naming::{FileNameTemplate, NameFields};
use openrecord_domain::plugin::{PluginId, PluginVersion};
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_domain::stream::srt::{
    split_latency, with_latency, SrtOptions, MAX_LATENCY_MS, MIN_LATENCY_MS,
};
use openrecord_domain::version::Version;

const ITERATIONS: usize = 20_000;

fn seeds(texts: &[&str]) -> Vec<Vec<u8>> {
    texts.iter().map(|text| text.as_bytes().to_vec()).collect()
}

/// Checks the promises of `FileNameTemplate::file_name` for `name`.
fn assert_safe(name: &str) {
    assert!(name.len() <= 255, "{} bytes", name.len());
    assert!(
        !name
            .chars()
            .any(|c| c.is_control()
                || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')),
        "a character a file name cannot hold"
    );
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    assert!(!stem.is_empty(), "an empty stem");
    assert!(
        !stem.starts_with([' ', '.']) && !stem.ends_with([' ', '.']),
        "a stem that starts or ends with a space or a dot"
    );
}

#[test]
fn fuzz_file_name_templates_and_the_names_they_render() {
    let seeds = seeds(&[
        FileNameTemplate::DEFAULT,
        "{date}_{time} {canvas} - {scene} #{counter}",
        "{{literal}} {scene}",
        "CON",
    ]);
    harness::check("file name template", seeds, ITERATIONS, |input| {
        let text = String::from_utf8_lossy(input);
        // The input is also used as the scene's and the canvas's names.
        let half = text.len() / 2;
        let split = (half..=text.len())
            .find(|&at| text.is_char_boundary(at))
            .unwrap_or(text.len());
        let (canvas, scene) = text.split_at(split);
        let fields = NameFields {
            year: 2026,
            month: 12,
            day: 22,
            hour: 9,
            minute: 5,
            second: 7,
            canvas: Some(canvas),
            scene: Some(scene),
        };
        let templates = [
            FileNameTemplate::parse(&text).ok(),
            Some(FileNameTemplate::parse("{scene} {canvas} {counter}").unwrap()),
        ];
        for template in templates.into_iter().flatten() {
            let _ = template.to_string();
            for attempt in [1, 2, template.max_attempts()] {
                assert_safe(&template.file_name(&fields, attempt, "mkv"));
            }
        }
    });
}

#[test]
fn fuzz_plugin_identifiers_and_versions() {
    let seeds = seeds(&[
        "org.example.chat-filter",
        "1.2.0",
        "0.0.3-beta.1+build.7",
        "4294967295.0.0",
    ]);
    harness::check("plugin text", seeds, ITERATIONS, |input| {
        let text = String::from_utf8_lossy(input);
        let _ = PluginId::parse(&text);
        if let Ok(version) = PluginVersion::parse(&text) {
            let _ = version.to_string();
        }
        let _ = text.parse::<Version>();
    });
}

#[test]
fn fuzz_instant_delay_entries_and_language_codes() {
    let seeds = seeds(&["0", "90", "1200", "01:30", "20:00", "und", "fra"]);
    harness::check("delay and language", seeds, ITERATIONS, |input| {
        let text = String::from_utf8_lossy(input);
        let _ = StreamDelay::parse(&text);
        let _ = StreamDelay::parse_seconds(&text);
        let _ = StreamDelay::parse_minutes_seconds(&text);
        let _ = Language::parse(&text);
    });
}

#[test]
fn fuzz_srt_addresses_and_their_latency() {
    let seeds = seeds(&[
        "srt://ingest.example:9000",
        "srt://ingest.example:9000?latency=200&pbkeylen=16",
        "srt://[::1]:9000/?mode=caller&transtype=live&latency=20",
        "srt://ingest.example:9000?passphrase=x&streamid=y",
    ]);
    harness::check("srt address", seeds, ITERATIONS, |input| {
        let url = String::from_utf8_lossy(input);
        if let Ok(options) = SrtOptions::of_url(&url) {
            let latency = options.latency_ms.unwrap_or(MIN_LATENCY_MS);
            assert!((MIN_LATENCY_MS..=MAX_LATENCY_MS).contains(&latency));
        }
        // What the destination form writes is what it reads back.
        let asked = with_latency(&url, 350);
        let (address, latency) = split_latency(&asked);
        assert_eq!(latency, Some("350"));
        assert_eq!(split_latency(&address).1, None);
    });
}

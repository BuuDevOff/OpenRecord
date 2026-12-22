//! Malformed and randomized replies for the platform APIs' JSON reader
//! (`docs/security/fuzzing.md`): this crate reads the replies of the
//! title and category updates with its own small reader, so a server's
//! answer reaches hand-written parsing code.
//!
//! The seeds are replies shaped as the platforms send them. Each case
//! must be read or refused without a panic or a hang, and every string
//! the writer escapes must read back as itself.

use super::{parse, string, Value, MAX_DEPTH};
use crate::message::fuzz_tests::harness;

const ITERATIONS: usize = 20_000;

fn replies() -> Vec<Vec<u8>> {
    [
        r#"{"items":[{"id":"abc","snippet":{"title":"Live \"now\" \u00e9\ud83c\udfae","categoryId":"20","tags":["a","b"],"defaultLanguage":null}}]}"#,
        r#"{"data":[{"broadcaster_id":"123","game_id":"509658","title":"x","is_branded_content":false,"delay":0}]}"#,
        "  [1, -2.5e+3, true, false, null, {}, []]\n",
        r#"{"error":{"code":403,"message":"forbidden","errors":[{"reason":"quotaExceeded"}]}}"#,
    ]
    .iter()
    .map(|reply| reply.as_bytes().to_vec())
    .collect()
}

#[test]
fn fuzz_platform_replies() {
    let seeds = replies();
    for seed in &seeds {
        assert!(parse(seed).is_some());
    }
    harness::check("platform json", seeds, ITERATIONS, |input| {
        let _ = parse(input);
    });
}

#[test]
fn fuzz_written_strings_read_back() {
    let seeds = vec![
        b"plain".to_vec(),
        "配信 🎮 é \" \\ \n\t\u{1}".as_bytes().to_vec(),
    ];
    harness::check("json strings", seeds, ITERATIONS, |input| {
        let text = String::from_utf8_lossy(input);
        assert_eq!(
            parse(string(&text).as_bytes()),
            Some(Value::String(text.into_owned()))
        );
    });
}

#[test]
fn nesting_past_the_limit_is_refused() {
    let deep = format!("{}{}", "[".repeat(100_000), "]".repeat(100_000));
    assert_eq!(parse(deep.as_bytes()), None);
    let objects = "{\"a\":".repeat(MAX_DEPTH + 2);
    assert_eq!(parse(objects.as_bytes()), None);
}

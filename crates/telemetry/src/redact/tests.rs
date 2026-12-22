use std::ffi::OsString;

use super::*;

fn redact(text: &str) -> String {
    Redactor::new().redact(text)
}

#[test]
fn a_stream_url_keeps_its_server_and_loses_its_key() {
    assert_eq!(
        redact("connect to rtmp://live.twitch.tv/app/live_123456789_AbCdEfGh failed"),
        "connect to rtmp://live.twitch.tv/<redacted> failed"
    );
    assert_eq!(
        redact("url=rtmps://user:pa55word@a.rtmp.youtube.com:443/live2?key=x"),
        "url=rtmps://a.rtmp.youtube.com:443/<redacted>"
    );
    assert_eq!(redact("https://example.com"), "https://example.com");
}

#[test]
fn named_secrets_lose_their_values() {
    assert_eq!(
        redact("stream_key=abc123 token=xyz client_secret=s3cr3t mode=cbr"),
        "stream_key=<redacted> token=<redacted> client_secret=<redacted> mode=cbr"
    );
    assert_eq!(
        redact("Authorization: Bearer eyJhbGciOi.payload.sig"),
        "Authorization: Bearer <redacted>"
    );
    assert_eq!(
        redact("password = hunter2, retry"),
        "password = <redacted>, retry"
    );
    assert_eq!(
        redact("access_token: abc&x=1"),
        "access_token: <redacted>&x=1"
    );
    assert_eq!(
        redact("a=1&passphrase=p&b=2"),
        "a=1&passphrase=<redacted>&b=2"
    );
    // Words that only mention a secret keep the sentence.
    assert_eq!(
        redact("the password was refused"),
        "the password was refused"
    );
}

#[test]
fn quoted_strings_lose_their_contents() {
    assert_eq!(
        redact(r#"Window { title: "Secret project - Editor", id: 7 }"#),
        r#"Window { title: "<redacted>", id: 7 }"#
    );
    assert_eq!(
        redact(r#"Os { code: 5, kind: PermissionDenied, message: "Access \"x\" denied" }"#),
        r#"Os { code: 5, kind: PermissionDenied, message: "<redacted>" }"#
    );
    assert_eq!(redact(r#"empty: """#), r#"empty: """#);
}

#[test]
fn absolute_paths_are_removed_and_source_locations_kept() {
    assert_eq!(
        redact(r"cannot open C:\Users\Someone\Videos\clip.mp4 now"),
        "cannot open <path> now"
    );
    assert_eq!(redact("cannot open C:/Users/x/a.mkv"), "cannot open <path>");
    assert_eq!(redact(r"share \\server\videos\a.mp4"), "share <path>");
    assert_eq!(redact("read /home/someone/.config/x.json"), "read <path>");
    assert_eq!(redact("path=/Users/someone/Movies"), "<path>");
    assert_eq!(redact("in ~/Videos/a.mp4"), "in <path>");
    assert_eq!(
        redact("at crates/ui/src/app.rs:10:5"),
        "at crates/ui/src/app.rs:10:5"
    );
    // A division or a lone slash is not a path.
    assert_eq!(redact("4/2 and a / b"), "4/2 and a / b");
}

#[test]
fn opaque_words_shaped_like_keys_are_removed() {
    assert_eq!(
        redact("key live_987654321_ZyXwVuTsRqPo here"),
        "key <redacted> here"
    );
    // Long identifiers without digits and short hashes stay.
    assert_eq!(
        redact("__rust_end_short_backtrace h1a2b3c4d5e6f7a8"),
        "__rust_end_short_backtrace h1a2b3c4d5e6f7a8"
    );
}

#[test]
fn given_values_are_removed_as_whole_words() {
    let redactor = Redactor::new()
        .with_value("Studio Mic (USB)")
        .with_value("Bob")
        .with_value("ab");
    assert_eq!(
        redactor.redact("device Studio Mic (USB) lost by bob; Bobby stays, ab stays"),
        "device <redacted> lost by <redacted>; Bobby stays, ab stays"
    );
}

#[test]
fn the_home_directory_user_and_computer_names_are_removed() {
    let redactor = Redactor::from_identity(
        [OsString::from(r"C:\Users\Jane Doe")],
        [OsString::from("Jane Doe"), OsString::from("JANES-PC")],
    );
    assert_eq!(
        redactor.redact(r"failed at C:\Users\Jane Doe\AppData\x.json on janes-pc"),
        "failed at <path> on <redacted>"
    );
    // The same home with forward slashes, as Rust may print it.
    assert_eq!(
        redactor.redact("C:/Users/Jane Doe/Videos/a b.mp4 by Jane Doe"),
        "<path> b.mp4 by <redacted>"
    );
    assert!(!redactor
        .redact("Jane Doe opened /home/Jane Doe/x")
        .contains("Jane"));
}

#[test]
fn text_without_anything_to_remove_is_unchanged() {
    let text = "called `Option::unwrap()` on a `None` value at crates/x/src/lib.rs:3:9";
    assert_eq!(redact(text), text);
    assert_eq!(redact(""), "");
    assert_eq!(redact("é ü 日本"), "é ü 日本");
}

#[test]
fn multibyte_text_around_every_separator_never_panics() {
    // A panic inside the panic hook would abort the process: redaction
    // must hold for any text.
    let redactor = Redactor::new().with_value("Jäne").with_value("日本語");
    let wide = ["é", "«", "日", "😀", "\u{301}"];
    let separators = [
        "://", "=", ":", "\"", "/", "\\", "@", "&", " ", "~/", "C:\\", "\\\\",
    ];
    for a in wide {
        for b in wide {
            for separator in separators {
                for text in [
                    format!("{a}{separator}{b}"),
                    format!("{a}{a}{separator}"),
                    format!("{separator}{b}{b}"),
                    format!("x{a}{separator}{b}y{separator}{a}"),
                    format!("key{separator}{a}{b} Bearer {b}"),
                    format!("{a}https{separator}h{b}/p?q={a}"),
                    format!("Jäne{separator}{a} 日本語{separator}{b}"),
                ] {
                    let _ = redactor.redact(&text);
                }
            }
        }
    }
    assert_eq!(redact("«https://h/p»"), "«https://h/<redacted>");
}

#[test]
fn random_text_of_tricky_characters_never_panics() {
    let alphabet: Vec<char> = "aZ09_-.:/\\\"'=&@?#~ \n\t<>()[]{},;éß日😀\u{301}«»Cc"
        .chars()
        .collect();
    let redactor = Redactor::new()
        .with_value("C:\\Users\\Zé")
        .with_value("aZé");
    // A fixed linear congruential sequence: the same texts on every run.
    let mut state: u64 = 0x2545_F491_4F6C_DD1D;
    for _ in 0..20_000 {
        let mut text = String::new();
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        let len = (state >> 58) as usize;
        for _ in 0..len {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            text.push(alphabet[(state >> 33) as usize % alphabet.len()]);
        }
        let _ = redactor.redact(&text);
    }
}

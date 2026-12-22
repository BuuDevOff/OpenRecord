//! Malformed and randomized input for the Twitch chat reader
//! (`docs/security/fuzzing.md`): the byte stream cut into lines, the IRC
//! lines with their tags, and the lines turned into chat events.
//!
//! The seeds are lines shaped as Twitch's chat server sends them: tagged
//! `PRIVMSG`s with emotes and badges, a `/me` action, `CLEARMSG`,
//! `CLEARCHAT` with and without a user, the notices of subscriptions,
//! gifts and raids, a cheer, `PING` and the welcome. Each
//! input must be read without a panic or a hang, and:
//!
//! - the line reader gives the same lines whether the bytes come at once
//!   or in pieces, never a line holding a line feed, never more than
//!   [`MAX_LINE_BYTES`] of input in one line;
//! - a message's segments, read back as text, give its text (without the
//!   `/me` wrapper), whole or cut at the message limit, whatever the
//!   `emotes` tag says;
//! - every emote picture is on Twitch's picture host.

use openrecord_domain::chat::{Segment, UnixMillis};

use super::irc::{IrcMessage, LineReader, MAX_LINE_BYTES};
use super::twitch_alerts::{alert_for, Gifts};
use super::twitch_events::{event_for, TWITCH_PICTURE_HOST};
use crate::message::fuzz_tests::harness;
use openrecord_application::ports::chat::ChatEvent;

const ITERATIONS: usize = 4000;

/// Lines as Twitch sends them, each ended by CR LF.
fn lines() -> Vec<&'static str> {
    vec![
        "@badge-info=;badges=broadcaster/1,subscriber/12;color=#1E90FF;\
         display-name=Streamer;emotes=25:0-4,12-16/1902:6-10;id=b34ccfc7-4977-403a-8a94-33c6bac34fb8;\
         mod=0;room-id=1337;subscriber=1;tmi-sent-ts=1507246572675;turbo=0;user-id=1337;\
         user-type= :streamer!streamer@streamer.tmi.twitch.tv PRIVMSG #channel :Kappa Keepo Kappa\r\n",
        "@badges=moderator/1;color=;display-name=;emotes=;id=1;tmi-sent-ts=x;user-id= \
         :someone!someone@someone.tmi.twitch.tv PRIVMSG #channel :\u{1}ACTION waves \u{e9}\u{1}\r\n",
        "@emotes=300:0-1;display-name=A\\sB\\:C\\\\D\\ :a!a@a PRIVMSG #c :\u{1F600}\u{1F600} x\r\n",
        "@login=someone;target-msg-id=abc-123;tmi-sent-ts=1 :tmi.twitch.tv CLEARMSG #channel :gone\r\n",
        "@ban-duration=600;room-id=1;target-user-id=42;tmi-sent-ts=2 \
         :tmi.twitch.tv CLEARCHAT #channel :someone\r\n",
        "@room-id=1;tmi-sent-ts=3 :tmi.twitch.tv CLEARCHAT #channel\r\n",
        "@display-name=Nova;login=nova;msg-id=resub;msg-param-cumulative-months=14;\
         tmi-sent-ts=4;user-id=42 :tmi.twitch.tv USERNOTICE #channel :a year already\r\n",
        "@display-name=Nova;msg-id=submysterygift;msg-param-mass-gift-count=2;user-id=42 \
         :tmi.twitch.tv USERNOTICE #channel\r\n",
        "@display-name=Nova;msg-id=subgift;user-id=42 :tmi.twitch.tv USERNOTICE #channel\r\n",
        "@login=orion;msg-id=raid;msg-param-displayName=Orion;msg-param-viewerCount=15 \
         :tmi.twitch.tv USERNOTICE #channel\r\n",
        "@bits=100;display-name=Nova;room-id=1;source-room-id=1 \
         :nova!nova@nova PRIVMSG #channel :Cheer100 gg\r\n",
        "PING :tmi.twitch.tv\r\n",
        ":tmi.twitch.tv 001 justinfan12345 :Welcome, GLHF!\r\n",
        ":tmi.twitch.tv CAP * ACK :twitch.tv/tags twitch.tv/commands\r\n",
    ]
}

/// The lines `reader` gives for `pieces`, fed one after the other.
fn read_lines<'a>(pieces: impl IntoIterator<Item = &'a [u8]>) -> Vec<String> {
    let mut reader = LineReader::default();
    let mut out = Vec::new();
    for piece in pieces {
        reader.feed(piece, |line| out.push(line.to_owned()));
    }
    out
}

/// The text a `PRIVMSG` shows: its last parameter without the `/me`
/// wrapper, as `twitch_events` reads it.
fn shown_text(raw: &str) -> &str {
    raw.strip_prefix("\u{1}ACTION ")
        .map_or(raw, |action| action.strip_suffix('\u{1}').unwrap_or(action))
}

/// Parse `line` and turn it into an event, checking what the event says
/// against the line. `gifts` is what the lines before announced.
fn check_line(line: &str, gifts: &mut Gifts) {
    let Some(message) = IrcMessage::parse(line) else {
        return;
    };
    let _ = message.nick();
    let _ = message.tag("emotes");
    if let Some(alert) = alert_for(&message, gifts, UnixMillis::from_millis(0)) {
        assert_eq!(alert.platform().as_str(), "twitch");
    }
    let Some(event) = event_for(&message, UnixMillis::from_millis(0)) else {
        return;
    };
    let ChatEvent::Message(chat) = event else {
        return;
    };
    let text = shown_text(message.param(1).unwrap_or_default());
    let shown = chat.plain_text();
    if chat.is_truncated() {
        assert!(text.starts_with(&shown), "a cut message is not a prefix");
    } else {
        assert_eq!(shown, text, "segments do not give the text back");
    }
    for segment in chat.segments() {
        if let Segment::Emote {
            image: Some(image), ..
        } = segment
        {
            let host = format!("https://{TWITCH_PICTURE_HOST}/");
            assert!(
                image.as_str().starts_with(&host),
                "an emote picture left Twitch's host"
            );
        }
    }
}

#[test]
fn fuzz_chat_lines_and_events() {
    let seeds = lines()
        .into_iter()
        .map(|line| line.as_bytes().to_vec())
        .collect();
    harness::check("chat lines", seeds, ITERATIONS, |input| {
        let text = String::from_utf8_lossy(input);
        let mut gifts = Gifts::default();
        for line in text.split('\n') {
            check_line(line.strip_suffix('\r').unwrap_or(line), &mut gifts);
        }
    });
}

/// The `emotes` tag with ranges and identifiers drawn at random, against
/// texts of one-, two-, three- and four-byte characters.
#[test]
fn fuzz_emote_ranges() {
    let mut rng = harness::Rng::new(harness::seed_for("emote ranges"));
    let texts = [
        "Kappa Keepo",
        "\u{e9}t\u{e9} \u{1F600}x",
        "",
        "a",
        "\u{4E2D}\u{6587}  \u{1}",
    ];
    let total = harness::iterations(ITERATIONS);
    harness::run(
        "emote ranges",
        total,
        move |_| {
            let mut tag = String::new();
            for emote in 0..=rng.below(4) {
                if emote > 0 {
                    tag.push('/');
                }
                let id = ["25", "emotesv2_abc", "../x", "a b", "", "%2F"][rng.below(6)];
                tag.push_str(id);
                tag.push(':');
                for range in 0..=rng.below(4) {
                    if range > 0 {
                        tag.push(',');
                    }
                    let mut number = || match rng.below(4) {
                        0 => rng.interesting().to_string(),
                        1 => "-1".to_owned(),
                        _ => rng.below(14).to_string(),
                    };
                    let (start, end) = (number(), number());
                    tag.push_str(&start);
                    tag.push('-');
                    tag.push_str(&end);
                }
            }
            let text = texts[rng.below(texts.len())];
            format!("@emotes={tag};id=1 :a!a@a PRIVMSG #c :{text}").into_bytes()
        },
        |input| check_line(&String::from_utf8_lossy(input), &mut Gifts::default()),
    );
}

/// The reader gives the same lines for the bytes at once and in random
/// pieces, keeps no line feed in a line and drops a line past its limit.
#[test]
fn fuzz_the_line_reader() {
    let mut seeds: Vec<Vec<u8>> = vec![lines().concat().into_bytes()];
    // A line just under the limit, one just over it, then a short one.
    let mut long = vec![b'a'; MAX_LINE_BYTES - 2];
    long.extend_from_slice(b"\r\n");
    long.extend(std::iter::repeat_n(b'b', MAX_LINE_BYTES + 1));
    long.extend_from_slice(b"\r\nPING :x\r\n");
    seeds.push(long);
    seeds.push(vec![
        0xFF, 0xFE, b'\n', 0xC3, b'\r', b'\n', b'\r', b'\r', b'\n',
    ]);
    harness::check_with(
        "chat line reader",
        seeds,
        64,
        ITERATIONS,
        harness::mutate,
        |input| {
            let whole = read_lines([input]);
            let mut gifts = Gifts::default();
            for line in &whole {
                assert!(!line.contains('\n'), "a line holds a line feed");
                assert!(!line.is_empty(), "an empty line was given");
                // Each byte replaced by at most one three-byte U+FFFD.
                assert!(line.len() <= 3 * MAX_LINE_BYTES, "a line past its limit");
                check_line(line, &mut gifts);
            }
            // The same bytes in pieces cut where the input's own bytes
            // say, so a case replays exactly.
            let mut pieces = Vec::new();
            let mut rest = input;
            while !rest.is_empty() {
                let cut = (usize::from(rest[0]) % 7 + 1).min(rest.len());
                let (piece, tail) = rest.split_at(cut);
                pieces.push(piece);
                rest = tail;
            }
            assert_eq!(read_lines(pieces), whole, "pieces give other lines");
        },
    );
}

/// Lines past the limit are dropped whole, however the bytes come.
#[test]
fn a_line_past_the_limit_is_dropped_whatever_the_pieces() {
    let mut bytes = vec![b'x'; MAX_LINE_BYTES + 1];
    bytes.extend_from_slice(b"\r\nPING :ok\r\n");
    for piece in [1, 2, 3, 1000, MAX_LINE_BYTES, bytes.len()] {
        let lines = read_lines(bytes.chunks(piece));
        assert_eq!(lines, vec!["PING :ok".to_owned()], "pieces of {piece}");
    }
}

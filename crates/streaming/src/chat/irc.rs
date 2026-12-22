//! IRC lines with IRCv3 message tags, as Twitch's chat server sends them.
//!
//! A line is `[@tags ][:prefix ]COMMAND[ params][ :trailing]`, ended by
//! CR LF (RFC 1459 section 2.3.1; message tags from the IRCv3 Message
//! Tags specification). Tag values are unescaped as that specification
//! says: `\:` is `;`, `\s` a space, `\\` a backslash, `\r` and `\n` CR and
//! LF, a backslash before any other character is dropped, and a trailing
//! lone backslash is dropped.
//!
//! Everything here is untrusted input: the parser never panics on any
//! line, and [`LineReader`] keeps at most [`MAX_LINE_BYTES`] of a line in
//! memory.

/// Most bytes of one line kept. Twitch documents at most 8,191 bytes of
/// tags plus a 512-byte IRC message; a longer line is dropped whole.
pub(crate) const MAX_LINE_BYTES: usize = 16 * 1024;

/// One parsed line.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct IrcMessage<'a> {
    tags: Vec<(&'a str, String)>,
    prefix: Option<&'a str>,
    /// The command, such as `PRIVMSG` or `001`.
    pub(crate) command: &'a str,
    /// The parameters, the trailing one last.
    pub(crate) params: Vec<&'a str>,
}

impl<'a> IrcMessage<'a> {
    /// The line without its CR LF, or `None` if it has no command.
    pub(crate) fn parse(line: &'a str) -> Option<Self> {
        let mut rest = line;
        let mut tags = Vec::new();
        if let Some(after) = rest.strip_prefix('@') {
            let (raw, tail) = after.split_once(' ')?;
            tags = raw
                .split(';')
                .filter(|tag| !tag.is_empty())
                .map(|tag| match tag.split_once('=') {
                    Some((key, value)) => (key, unescape(value)),
                    None => (tag, String::new()),
                })
                .collect();
            rest = tail.trim_start_matches(' ');
        }
        let mut prefix = None;
        if let Some(after) = rest.strip_prefix(':') {
            let (raw, tail) = after.split_once(' ')?;
            prefix = Some(raw);
            rest = tail.trim_start_matches(' ');
        }
        let (command, mut rest) = match rest.split_once(' ') {
            Some((command, tail)) => (command, tail),
            None => (rest, ""),
        };
        if command.is_empty() {
            return None;
        }
        let mut params = Vec::new();
        loop {
            rest = rest.trim_start_matches(' ');
            if rest.is_empty() {
                break;
            }
            if let Some(trailing) = rest.strip_prefix(':') {
                params.push(trailing);
                break;
            }
            let Some((param, tail)) = rest.split_once(' ') else {
                params.push(rest);
                break;
            };
            params.push(param);
            rest = tail;
        }
        Some(Self {
            tags,
            prefix,
            command,
            params,
        })
    }

    /// The value of tag `key`, unescaped; `None` if the tag is absent, and
    /// `Some("")` if it has no value.
    pub(crate) fn tag(&self, key: &str) -> Option<&str> {
        self.tags
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, value)| value.as_str())
    }

    /// The tag's value when it is present and not empty.
    pub(crate) fn non_empty_tag(&self, key: &str) -> Option<&str> {
        self.tag(key).filter(|value| !value.is_empty())
    }

    /// The nick of the prefix `nick!user@host`, or the whole prefix.
    pub(crate) fn nick(&self) -> Option<&'a str> {
        let prefix = self.prefix?;
        Some(prefix.split_once('!').map_or(prefix, |(nick, _)| nick))
    }

    /// Parameter `index`.
    pub(crate) fn param(&self, index: usize) -> Option<&'a str> {
        self.params.get(index).copied()
    }
}

/// A tag value with the IRCv3 escapes undone.
fn unescape(value: &str) -> String {
    if !value.contains('\\') {
        return value.to_owned();
    }
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some(':') => out.push(';'),
            Some('s') => out.push(' '),
            Some('r') => out.push('\r'),
            Some('n') => out.push('\n'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

/// Cuts a byte stream into lines ended by LF (a CR before it is dropped),
/// keeping at most [`MAX_LINE_BYTES`] of a line: a longer line is dropped
/// up to its end. Invalid UTF-8 is replaced, never refused.
#[derive(Debug, Default)]
pub(crate) struct LineReader {
    buffer: Vec<u8>,
    discarding: bool,
}

impl LineReader {
    /// Take `data`, calling `line` with each complete line in order.
    pub(crate) fn feed(&mut self, data: &[u8], mut line: impl FnMut(&str)) {
        let mut rest = data;
        while !rest.is_empty() {
            let Some(end) = rest.iter().position(|&b| b == b'\n') else {
                if !self.discarding {
                    self.buffer.extend_from_slice(rest);
                    if self.buffer.len() > MAX_LINE_BYTES {
                        self.buffer = Vec::new();
                        self.discarding = true;
                    }
                }
                return;
            };
            let (head, tail) = (&rest[..end], &rest[end + 1..]);
            rest = tail;
            if self.discarding {
                self.discarding = false;
                continue;
            }
            self.buffer.extend_from_slice(head);
            if self.buffer.len() <= MAX_LINE_BYTES {
                let bytes = self.buffer.strip_suffix(b"\r").unwrap_or(&self.buffer);
                if !bytes.is_empty() {
                    line(&String::from_utf8_lossy(bytes));
                }
            }
            self.buffer.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tagged_privmsg_parses() {
        let line = "@badge-info=;badges=broadcaster/1;color=#FF0000;display-name=Nova;id=abc \
                    :nova!nova@nova.tmi.twitch.tv PRIVMSG #nova :Hello there :) ok";
        let message = IrcMessage::parse(line).expect("parsed");
        assert_eq!(message.command, "PRIVMSG");
        assert_eq!(message.params, ["#nova", "Hello there :) ok"]);
        assert_eq!(message.nick(), Some("nova"));
        assert_eq!(message.tag("badge-info"), Some(""));
        assert_eq!(message.non_empty_tag("badge-info"), None);
        assert_eq!(message.tag("display-name"), Some("Nova"));
        assert_eq!(message.tag("missing"), None);
    }

    #[test]
    fn lines_without_tags_or_prefix_parse() {
        let ping = IrcMessage::parse("PING :tmi.twitch.tv").expect("parsed");
        assert_eq!(ping.command, "PING");
        assert_eq!(ping.params, ["tmi.twitch.tv"]);
        assert_eq!(ping.nick(), None);

        let welcome =
            IrcMessage::parse(":tmi.twitch.tv 001 justinfan1 :Welcome, GLHF!").expect("parsed");
        assert_eq!(welcome.command, "001");
        assert_eq!(welcome.params, ["justinfan1", "Welcome, GLHF!"]);
        assert_eq!(welcome.nick(), Some("tmi.twitch.tv"));

        let bare = IrcMessage::parse("RECONNECT").expect("parsed");
        assert_eq!(bare.command, "RECONNECT");
        assert_eq!(bare.params.len(), 0);

        let spaced = IrcMessage::parse(":a  CLEARCHAT   #nova").expect("parsed");
        assert_eq!(spaced.command, "CLEARCHAT");
        assert_eq!(spaced.params, ["#nova"]);
    }

    #[test]
    fn tag_values_are_unescaped() {
        let message = IrcMessage::parse(
            r"@a=one\stwo;b=semi\:colon;c=back\\slash;d=cr\rlf\n;e=x\qy;f=end\;g CMD",
        )
        .expect("parsed");
        assert_eq!(message.tag("a"), Some("one two"));
        assert_eq!(message.tag("b"), Some("semi;colon"));
        assert_eq!(message.tag("c"), Some(r"back\slash"));
        assert_eq!(message.tag("d"), Some("cr\rlf\n"));
        assert_eq!(message.tag("e"), Some("xqy"));
        assert_eq!(message.tag("f"), Some("end"));
        assert_eq!(message.tag("g"), Some(""));
    }

    #[test]
    fn hostile_lines_never_panic() {
        for line in [
            "",
            "@",
            "@tags-without-command",
            ":",
            ":prefix-only",
            "@a=b :p",
            " ",
            "@\\ :\\ \\",
            "@a=\\ PRIVMSG",
            "PRIVMSG :",
            "@=;=;;= :!@ X",
            "\u{0}\u{202e}",
        ] {
            let _ = IrcMessage::parse(line);
        }
        assert_eq!(IrcMessage::parse(""), None);
        assert_eq!(IrcMessage::parse("@only-tags"), None);
    }

    #[test]
    fn the_reader_cuts_lines_across_reads() {
        let mut reader = LineReader::default();
        let mut lines = Vec::new();
        reader.feed(b"PING :a\r\nPRIV", |l| lines.push(l.to_owned()));
        reader.feed(b"MSG #x :y\r", |l| lines.push(l.to_owned()));
        reader.feed(b"\n\r\nlast\n", |l| lines.push(l.to_owned()));
        assert_eq!(lines, ["PING :a", "PRIVMSG #x :y", "last"]);
    }

    #[test]
    fn an_overlong_line_is_dropped_whole() {
        let mut reader = LineReader::default();
        let mut lines = Vec::new();
        let long = vec![b'a'; MAX_LINE_BYTES + 10];
        reader.feed(b"first\r\n", |l| lines.push(l.to_owned()));
        // In pieces, without an end, then ended.
        for chunk in long.chunks(1000) {
            reader.feed(chunk, |l| lines.push(l.to_owned()));
        }
        assert!(reader.buffer.len() <= MAX_LINE_BYTES);
        reader.feed(b"tail of the long one\r\nnext\r\n", |l| {
            lines.push(l.to_owned());
        });
        // In one piece with its end.
        let mut whole = long.clone();
        whole.extend_from_slice(b"\r\nafter\r\n");
        reader.feed(&whole, |l| lines.push(l.to_owned()));
        assert_eq!(lines, ["first", "next", "after"]);
    }

    #[test]
    fn invalid_utf8_is_replaced() {
        let mut reader = LineReader::default();
        let mut lines = Vec::new();
        reader.feed(b"a\xffb\r\n", |l| lines.push(l.to_owned()));
        assert_eq!(lines, ["a\u{fffd}b"]);
    }
}

//! A streaming server's address in a `Debug` text.
//!
//! The stream key has a field and a store of its own, but a user can
//! paste one into the address, where nothing tells it from the path
//! (ADR-0014). Every type that holds such an address prints it through
//! [`ServerOrigin`].

use std::fmt;

/// Prints `scheme://host[:port]` of a server URL, and `/<redacted>` in
/// place of a path, query or fragment, which may hold a pasted key. The
/// text need not be a valid URL: with a user name or password in it only
/// the scheme is printed, and without a scheme nothing is.
pub struct ServerOrigin<'a>(pub &'a str);

impl fmt::Debug for ServerOrigin<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Some((scheme, rest)) = self.0.split_once("://") else {
            return f.write_str("<redacted>");
        };
        if !scheme.bytes().all(|byte| byte.is_ascii_alphabetic()) {
            return f.write_str("<redacted>");
        }
        if rest.contains('@') {
            return write!(f, "{scheme}://<redacted>");
        }
        match rest.find(['/', '?', '#', '\\']) {
            Some(end) => write!(f, "{scheme}://{}/<redacted>", &rest[..end]),
            None => write!(f, "{scheme}://{rest}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_scheme_and_the_host_of_an_address_print() {
        for (url, printed) in [
            ("rtmp://host:1935/app/KEY", "rtmp://host:1935/<redacted>"),
            ("srt://host:9000?streamid=KEY", "srt://host:9000/<redacted>"),
            ("https://host#KEY", "https://host/<redacted>"),
            ("rtmp://host\\KEY", "rtmp://host/<redacted>"),
            ("rtmp://host", "rtmp://host"),
            ("rtmp://me:KEY@host/app", "rtmp://<redacted>"),
            // A slash in the password ends no host.
            ("rtmp://me:KEY/1@host/app", "rtmp://<redacted>"),
            ("KEY", "<redacted>"),
            ("KEY_1 rtmp://host", "<redacted>"),
        ] {
            assert_eq!(format!("{:?}", ServerOrigin(url)), printed);
        }
    }
}

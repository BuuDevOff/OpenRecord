//! What is answered to each address the page asks for (ADR-0399).
//!
//! The browser pauses every request, and the ones a redirect leads to,
//! until it is told what to do with it.

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde_json::{json, Value};

use super::pipe::Message;
use crate::browser_source::local_files::{path_of, LocalFolder};
use crate::browser_source::policy::{is_local, may_load};

/// The answer to a paused request.
#[derive(Debug, PartialEq)]
pub(super) struct Answer {
    /// The command.
    pub method: &'static str,
    /// Its parameters.
    pub params: Value,
    /// The status of what was served from the folder.
    pub served: Option<u16>,
}

/// What a page asks to load.
#[derive(Debug, Clone, Copy)]
pub(super) struct Asked<'a> {
    /// The browser's number of the request.
    pub request: &'a str,
    /// The address.
    pub address: &'a str,
    /// Whether the page or a frame goes there; else it is a part of one.
    pub document: bool,
    /// The `Range` header.
    pub range: Option<&'a str>,
}

impl<'a> Asked<'a> {
    /// What the event `paused` asks.
    pub(super) fn of(paused: &'a Message) -> Self {
        let headers = paused.body.pointer("/request/headers");
        let range = headers.and_then(Value::as_object).and_then(|headers| {
            headers
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case("range"))
                .and_then(|(_, value)| value.as_str())
        });
        Self {
            request: paused.text("/requestId"),
            address: paused.text("/request/url"),
            document: paused.text("/resourceType") == "Document",
            range,
        }
    }

    /// The answer to it. `folder`: the one of the local page, for the page
    /// itself; `None` for a site, and for a frame of another site in a
    /// local page.
    pub(super) fn answer(&self, folder: Option<&LocalFolder>) -> Answer {
        if !self.allowed(folder.is_some()) {
            // Said to be aborted, a page that asked to go there stays.
            return Answer {
                method: "Fetch.failRequest",
                params: json!({ "requestId": self.request, "errorReason": "Aborted" }),
                served: None,
            };
        }
        match folder {
            Some(folder) if is_local(self.address) => self.serve(folder),
            _ => Answer {
                method: "Fetch.continueRequest",
                params: json!({ "requestId": self.request }),
                served: None,
            },
        }
    }

    fn allowed(&self, local: bool) -> bool {
        // A part of a page may also be written in the page itself.
        may_load(self.address, local)
            || (!self.document
                && ["data:", "blob:"]
                    .iter()
                    .any(|scheme| self.address.starts_with(scheme)))
    }

    fn serve(&self, folder: &LocalFolder) -> Answer {
        let header = |name: &str, value: &str| json!({ "name": name, "value": value });
        let Some(file) = folder.read(path_of(self.address), self.range) else {
            return Answer {
                method: "Fetch.fulfillRequest",
                params: json!({
                    "requestId": self.request,
                    "responseCode": 404,
                    "responseHeaders": [header("Content-Type", "text/plain")],
                }),
                served: Some(404),
            };
        };
        let mut headers = vec![
            header("Content-Type", file.mime),
            header("Content-Length", &file.bytes.len().to_string()),
            header("Accept-Ranges", "bytes"),
            // An edited page shows its new files when it is reloaded.
            header("Cache-Control", "no-store"),
        ];
        if let Some(range) = &file.range {
            headers.push(header("Content-Range", range));
        }
        Answer {
            method: "Fetch.fulfillRequest",
            params: json!({
                "requestId": self.request,
                "responseCode": file.status(),
                "responseHeaders": headers,
                "body": STANDARD.encode(&file.bytes),
            }),
            served: Some(file.status()),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::*;
    use crate::browser_source::policy::LOCAL_HOST;

    fn asked(address: &str, document: bool) -> Asked<'_> {
        Asked {
            request: "R",
            address,
            document,
            range: None,
        }
    }

    #[test]
    fn a_site_reaches_the_web_only() {
        for (address, document, method) in [
            ("https://a.example/x", true, "Fetch.continueRequest"),
            ("http://127.0.0.1:4455/", false, "Fetch.continueRequest"),
            ("data:image/png;base64,AA", false, "Fetch.continueRequest"),
            ("data:text/html,x", true, "Fetch.failRequest"),
            ("file:///etc/passwd", true, "Fetch.failRequest"),
            ("file:///etc/passwd", false, "Fetch.failRequest"),
            ("chrome://settings/", true, "Fetch.failRequest"),
            ("ftp://a.example/", false, "Fetch.failRequest"),
            (
                "https://openrecord-page.example/a",
                false,
                "Fetch.failRequest",
            ),
            (
                "https://openrecord-page.example/a",
                true,
                "Fetch.failRequest",
            ),
        ] {
            let answer = asked(address, document).answer(None);
            assert_eq!(answer.method, method, "{address}");
            assert_eq!(answer.params["requestId"], "R");
        }
    }

    #[test]
    fn a_local_page_is_served_its_folder() {
        let folder: PathBuf =
            std::env::temp_dir().join(format!("openrecord-requests-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("a b.css"), "p{}").unwrap();
        let local = LocalFolder::new(&folder).unwrap();
        let address = format!("https://{LOCAL_HOST}/a%20b.css?v=1#x");
        let answer = asked(&address, false).answer(Some(&local));
        assert_eq!(answer.method, "Fetch.fulfillRequest");
        assert_eq!(answer.served, Some(200));
        assert_eq!(answer.params["body"], STANDARD.encode("p{}"));
        assert_eq!(answer.params["responseHeaders"][0]["value"], "text/css");

        let mut part = asked(&address, false);
        part.range = Some("bytes=1-1");
        let answer = part.answer(Some(&local));
        assert_eq!(answer.params["responseCode"], 206);
        assert_eq!(answer.params["body"], STANDARD.encode("{"));

        let missing = format!("https://{LOCAL_HOST}/none");
        assert_eq!(asked(&missing, true).answer(Some(&local)).served, Some(404));
        let web = asked("https://a.example/", false).answer(Some(&local));
        assert_eq!(web.method, "Fetch.continueRequest");
        fs::remove_dir_all(&folder).unwrap();
    }
}

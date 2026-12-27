//! Crash and error reports over HTTPS (ADR-0367), here because this crate
//! already has the HTTPS client. A report is one request with the fields
//! of [`FaultReport`] and the version of Windows: no cookie, no identifier
//! of the user or of the computer, and no redirect is followed.

use std::fmt;

use openrecord_application::ports::fault_reports::{
    FaultKind, FaultPart, FaultReport, FaultReports, NotReceived, MAX_MESSAGE, MAX_TEXT,
};
use openrecord_application::ports::system_capabilities::{OsFamily, OsVersion, WINDOWS_11_BUILD};
use serde_json::{json, Value};
use ureq::Agent;

use crate::oauth::https_agent;

/// [`FaultReports`] sent to one address.
pub struct HttpsFaultReports {
    agent: Agent,
    address: String,
    os: &'static str,
}

impl fmt::Debug for HttpsFaultReports {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HttpsFaultReports").finish_non_exhaustive()
    }
}

impl HttpsFaultReports {
    /// Reports to `address`, an `https` address, from a computer that
    /// runs `os`. Connects to nothing.
    #[must_use]
    pub fn new(address: &str, os: Option<OsVersion>) -> Self {
        Self::at(address, os, true)
    }

    fn at(address: &str, os: Option<OsVersion>, https_only: bool) -> Self {
        Self {
            agent: https_agent(https_only),
            address: address.to_owned(),
            os: system_name(os),
        }
    }
}

/// What a report says of the system.
pub(crate) fn system_name(os: Option<OsVersion>) -> &'static str {
    match os {
        Some(os) if os.family == OsFamily::Windows && os.build >= WINDOWS_11_BUILD => "windows-11",
        Some(os) if os.family == OsFamily::Windows && os.major == 10 => "windows-10",
        _ => "other",
    }
}

/// Send `body` to `address`, and say what the server made of it.
pub(crate) fn post(agent: &Agent, address: &str, body: &Value) -> Result<(), NotReceived> {
    let response = agent
        .post(address)
        .header("Content-Type", "application/json")
        .send(body.to_string())
        .map_err(|_| NotReceived::Later)?;
    match response.status().as_u16() {
        200..=299 => Ok(()),
        400 | 413 | 415 | 422 => Err(NotReceived::Refused),
        _ => Err(NotReceived::Later),
    }
}

impl FaultReports for HttpsFaultReports {
    fn send(&self, report: &FaultReport) -> Result<(), NotReceived> {
        let body = json!({
            "event": match report.kind {
                FaultKind::Crash => "crash",
                FaultKind::Error => "error",
            },
            "version": report.version,
            "os": self.os,
            "part": match report.part {
                FaultPart::Capture => "capture",
                FaultPart::Audio => "audio",
                FaultPart::Encoder => "encoder",
                FaultPart::Output => "output",
                FaultPart::Interface => "interface",
                FaultPart::Other => "other",
            },
            "message": start(&report.message, MAX_MESSAGE),
            "trace": start(&report.trace, MAX_TEXT),
            "log": end(&report.log, MAX_TEXT),
        });
        post(&self.agent, &self.address, &body)
    }
}

/// The start of `text`, of at most `most` UTF-16 units.
fn start(text: &str, most: usize) -> &str {
    let mut units = 0;
    let end = text.char_indices().find(|(_, c)| {
        units += c.len_utf16();
        units > most
    });
    end.map_or(text, |(at, _)| &text[..at])
}

/// The end of `text`, of at most `most` UTF-16 units.
fn end(text: &str, most: usize) -> &str {
    let mut units = 0;
    let before = text.char_indices().rev().find(|(_, c)| {
        units += c.len_utf16();
        units > most
    });
    before.map_or(text, |(at, c)| &text[at + c.len_utf8()..])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_server::{Reply, TestServer};

    fn report() -> FaultReport {
        FaultReport {
            kind: FaultKind::Crash,
            version: "0.1.0-alpha.2".into(),
            part: FaultPart::Encoder,
            message: "the encoder is gone".into(),
            trace: "0: openrecord_nvenc::session::open".into(),
            log: "WARN the encoder is gone\n".into(),
        }
    }

    fn windows(build: u32) -> OsVersion {
        OsVersion {
            family: OsFamily::Windows,
            major: 10,
            minor: 0,
            build,
        }
    }

    #[test]
    fn a_report_says_nothing_of_the_user_and_the_answer_is_read() {
        let server = TestServer::start(vec![
            Reply::status("/ok", 204),
            Reply::status("/bad", 400),
            Reply::status("/busy", 429),
            Reply::redirect("/moved", "/ok"),
        ]);
        let send = |path: &str| {
            HttpsFaultReports::at(&server.url(path), Some(windows(26_100)), false).send(&report())
        };
        assert_eq!(send("/ok"), Ok(()));
        assert_eq!(send("/bad"), Err(NotReceived::Refused));
        assert_eq!(send("/busy"), Err(NotReceived::Later));
        assert_eq!(send("/moved"), Err(NotReceived::Later));
        let head = server.requests()[0].to_lowercase();
        assert!(head.starts_with("post /ok "), "{head}");
        assert!(head.contains("user-agent: openrecord\r\n"), "{head}");
        assert!(!head.contains("cookie") && !head.contains("authorization"));
        // Without a server, it is for later; a plain address is refused.
        let gone = HttpsFaultReports::at("http://127.0.0.1:1/", None, false);
        assert_eq!(gone.send(&report()), Err(NotReceived::Later));
        let plain = HttpsFaultReports::new(&server.url("/ok"), None);
        assert_eq!(plain.send(&report()), Err(NotReceived::Later));
    }

    #[test]
    fn the_system_is_named_by_its_version_alone() {
        let named = |os| HttpsFaultReports::at("", os, false).os;
        assert_eq!(named(Some(windows(26_100))), "windows-11");
        assert_eq!(named(Some(windows(19_045))), "windows-10");
        assert_eq!(named(None), "other");
    }

    #[test]
    fn long_texts_are_cut_as_the_server_counts() {
        assert_eq!(start("a😀b", 3), "a😀");
        assert_eq!(start("a😀b", 2), "a");
        assert_eq!(end("a😀b", 3), "😀b");
        assert_eq!(end("a😀b", 2), "b");
        assert_eq!(start("same", 4), "same");
        assert_eq!(end("same", 4), "same");
    }

    /// Against a real server, by hand:
    /// `OPENRECORD_REPORTS_URL=http://127.0.0.1:8787/api/telemetry`.
    #[test]
    #[ignore = "needs the website's server on this computer"]
    fn the_real_server_takes_a_report() {
        let address = std::env::var("OPENRECORD_REPORTS_URL").expect("an address");
        let mut long = report();
        long.trace = "é".repeat(MAX_TEXT + 5);
        long.log = "😀".repeat(MAX_TEXT);
        let server = HttpsFaultReports::at(&address, Some(windows(26_100)), false);
        assert_eq!(server.send(&report()), Ok(()));
        assert_eq!(server.send(&long), Ok(()));
        long.version = "not a version".into();
        assert_eq!(server.send(&long), Err(NotReceived::Refused));
    }
}

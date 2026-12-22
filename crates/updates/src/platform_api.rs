//! Requests to a streaming platform's official API with the user's sign-in
//! (TASK.md section 9, ADR-0190, ADR-0189): the same HTTPS client as the
//! sign-in itself, with an access token beside each request.
//!
//! No token, URL, body or server text reaches a log, an error or `Debug`
//! output.

use std::fmt;

use openrecord_application::ports::destinations::Secret;
use ureq::http::Request;
use ureq::Agent;

use crate::oauth::https_agent;

/// The largest answer read.
const MAX_BODY: u64 = 1024 * 1024;

/// Why there is no answer: the platform could not be reached, or its
/// answer could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoAnswer;

/// Sends requests over HTTPS. Servers are verified with the operating
/// system's trust store and redirects are never followed, so a token is
/// sent to the address asked for only.
pub struct PlatformApiClient {
    agent: Agent,
}

impl fmt::Debug for PlatformApiClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PlatformApiClient")
    }
}

impl Default for PlatformApiClient {
    fn default() -> Self {
        Self::new()
    }
}

impl PlatformApiClient {
    /// A client that speaks HTTPS only.
    #[must_use]
    pub fn new() -> Self {
        Self {
            agent: https_agent(true),
        }
    }

    /// A client that also speaks plain HTTP, for the tests' server on the
    /// loopback interface.
    #[cfg(test)]
    fn plain_http_for_tests() -> Self {
        Self {
            agent: https_agent(false),
        }
    }

    /// Send `method` to `url` with `headers`, `body` when there is one and
    /// `Authorization: Bearer <token>`; the status and the body answered,
    /// whatever the status.
    ///
    /// # Errors
    ///
    /// [`NoAnswer`].
    pub fn send(
        &self,
        method: &str,
        url: &str,
        headers: &[(&'static str, String)],
        body: Option<&str>,
        token: &Secret,
    ) -> Result<(u16, Vec<u8>), NoAnswer> {
        let mut request = Request::builder()
            .method(method)
            .uri(url)
            .header("Accept", "application/json")
            .header("Authorization", format!("Bearer {}", token.expose()));
        for (name, value) in headers {
            request = request.header(*name, value);
        }
        let answered = match body {
            Some(body) => request
                .body(body)
                .map_err(|_| NoAnswer)
                .and_then(|request| self.agent.run(request).map_err(|_| NoAnswer)),
            None => request
                .body(())
                .map_err(|_| NoAnswer)
                .and_then(|request| self.agent.run(request).map_err(|_| NoAnswer)),
        };
        let mut response = answered?;
        let status = response.status().as_u16();
        let body = response
            .body_mut()
            .with_config()
            .limit(MAX_BODY)
            .read_to_vec()
            .map_err(|_| NoAnswer)?;
        Ok((status, body))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_server::{Reply, TestServer};

    #[test]
    fn a_request_carries_the_token_its_headers_and_comes_back_whatever_the_status() {
        let server = TestServer::start(vec![
            Reply::ok("/users", b"{\"data\":[]}"),
            Reply::status("/channels", 403),
        ]);
        let client = PlatformApiClient::plain_http_for_tests();
        let token = Secret::new("loopback-token");
        let headers = [("Client-Id", "loopbackclient".to_owned())];
        assert_eq!(
            client.send("GET", &server.url("/users"), &headers, None, &token),
            Ok((200, b"{\"data\":[]}".to_vec()))
        );
        let body = Some("{\"title\":\"Late\"}");
        assert_eq!(
            client
                .send("PATCH", &server.url("/channels"), &headers, body, &token)
                .map(|(status, _)| status),
            Ok(403)
        );
        let requests = server.requests();
        assert!(requests[0].starts_with("GET /users "), "{}", requests[0]);
        assert!(
            requests[1].starts_with("PATCH /channels "),
            "{}",
            requests[1]
        );
        for request in &requests {
            let head = request.to_ascii_lowercase();
            assert!(head.contains("authorization: bearer loopback-token"));
            assert!(head.contains("client-id: loopbackclient"));
        }
    }

    #[test]
    fn a_token_is_never_sent_without_encryption_nor_to_a_redirect() {
        let server = TestServer::start(vec![
            Reply::redirect("/moved", "/users"),
            Reply::ok("/users", b"{}"),
        ]);
        let token = Secret::new("loopback-token");
        // The app's client refuses plain HTTP before it connects.
        let sent = PlatformApiClient::new().send("GET", &server.url("/users"), &[], None, &token);
        assert_eq!(sent, Err(NoAnswer));
        assert_eq!(server.requests(), Vec::<String>::new());
        let client = PlatformApiClient::plain_http_for_tests();
        let _ = client.send("GET", &server.url("/moved"), &[], None, &token);
        assert_eq!(server.requests().len(), 1, "the redirect is not followed");
        let shown = format!("{client:?}");
        assert!(!shown.contains("loopback-token"));
    }
}

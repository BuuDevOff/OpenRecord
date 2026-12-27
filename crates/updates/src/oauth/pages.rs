//! What the browser shows once the platform sent it back: the look of the
//! website, all in one file, as nothing may be loaded.

/// The page, before its words.
const PAGE: &str = include_str!("page.html");

/// What the page says of a sign-in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Page {
    /// The platform answered. Sent before the code is exchanged and the
    /// sign-in stored, which can still fail: it must not say that the
    /// account is linked.
    Answered,
    /// The callback was refused or was not one.
    Refused,
}

impl Page {
    /// The page, in French or in English. Its words are fixed: nothing of
    /// the request is in it.
    pub(super) fn html(self, french: bool) -> String {
        let [title, text, next] = match (self, french) {
            (Self::Answered, false) => [
                "Go back to Open Record",
                "The platform has answered. Open Record finishes the sign-in and shows whether \
                 your account is connected.",
                "You can close this tab.",
            ],
            (Self::Answered, true) => [
                "Retournez dans Open Record",
                "La plateforme a répondu. Open Record termine la connexion et vous dit si votre \
                 compte est relié.",
                "Vous pouvez fermer cet onglet.",
            ],
            (Self::Refused, false) => [
                "The sign-in did not go through",
                "No account was connected.",
                "Go back to Open Record and try again.",
            ],
            (Self::Refused, true) => [
                "La connexion n’a pas abouti",
                "Aucun compte n’a été relié.",
                "Retournez dans Open Record et réessayez.",
            ],
        };
        let look = match self {
            Self::Answered => "answered",
            Self::Refused => "refused",
        };
        PAGE.replace("{lang}", if french { "fr" } else { "en" })
            .replace("{look}", look)
            .replace("{title}", title)
            .replace("{text}", text)
            .replace("{next}", next)
    }
}

/// Whether the browser that sent `head` asks for French first.
pub(super) fn wants_french(head: &str) -> bool {
    head.split("\r\n")
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("accept-language"))
        .and_then(|(_, languages)| languages.trim().get(..2))
        .is_some_and(|first| first.eq_ignore_ascii_case("fr"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_page_is_whole_and_loads_nothing() {
        for page in [Page::Answered, Page::Refused] {
            for french in [false, true] {
                let html = page.html(french);
                for mark in ["{lang}", "{look}", "{title}", "{text}", "{next}"] {
                    assert!(!html.contains(mark), "{mark}");
                }
                for load in ["http", "src=", "<script", "@import", "<link"] {
                    assert!(!html.contains(load), "{load}");
                }
            }
        }
    }

    #[test]
    fn the_browser_chooses_the_language() {
        let head = |languages| format!("GET / HTTP/1.1\r\naccept-language: {languages}\r\n\r\n");
        assert!(wants_french(&head("fr-FR,fr;q=0.9,en;q=0.8")));
        assert!(!wants_french(&head("en-US,fr;q=0.5")));
        assert!(!wants_french("GET / HTTP/1.1\r\nAccept-Language:\r\n\r\n"));
        assert!(!wants_french("GET / HTTP/1.1\r\n\r\n"));
    }
}

//! Where a page may go (ADR-0313): `http` and `https` addresses, and the
//! folder of the local file the user chose, under a reserved name.
//!
//! A local page is not opened as `file://`: its folder is served to it
//! alone under [`LOCAL_HOST`], a name no site can have, so nothing else of
//! the disk is behind any address the page can write.

use std::path::{Component, Path};

use openrecord_application::ports::browser_page::BrowserPage;

/// The name a local page's folder is served under. `.example` is reserved
/// (RFC 2606): no site can answer to it.
pub const LOCAL_HOST: &str = "openrecord-page.example";

/// Where the page is, and the folder served to it for a local file.
///
/// Holds the address: never logged, and no [`Debug`](std::fmt::Debug).
pub(crate) struct Target {
    /// The page's address.
    pub address: String,
    /// The folder of the local file the user chose, served under
    /// [`LOCAL_HOST`] to this page alone.
    pub folder: Option<String>,
}

impl Target {
    /// The target of `page`; `None` when it may not be opened.
    #[must_use]
    pub(crate) fn of(page: &BrowserPage) -> Option<Self> {
        match page {
            BrowserPage::Address(address) => may_load(address, false).then(|| Self {
                address: address.clone(),
                folder: None,
            }),
            BrowserPage::File(file) => {
                let (folder, address) = local_page(Path::new(file))?;
                Some(Self {
                    address,
                    folder: Some(folder.to_str()?.to_owned()),
                })
            }
        }
    }
}

/// Whether the page, or a frame in it, may load `target`. `local`: a
/// local file was chosen.
#[must_use]
pub fn may_load(target: &str, local: bool) -> bool {
    // What a frame holds before its content, or inside the page itself.
    if matches!(target, "about:blank" | "about:srcdoc") {
        return true;
    }
    let Some(rest) = ["http://", "https://"].into_iter().find_map(|scheme| {
        let start = target.get(..scheme.len())?;
        start
            .eq_ignore_ascii_case(scheme)
            .then(|| &target[scheme.len()..])
    }) else {
        return false;
    };
    local || !is_local_host(rest)
}

/// Whether `target`, a web address, is under [`LOCAL_HOST`].
#[must_use]
pub fn is_local(target: &str) -> bool {
    target
        .split_once("://")
        .is_some_and(|(_, rest)| is_local_host(rest))
}

/// Whether `rest`, an address after its scheme, names [`LOCAL_HOST`].
fn is_local_host(rest: &str) -> bool {
    let authority = rest.split(['/', '?', '#', '\\']).next().unwrap_or(rest);
    let host = authority.rsplit('@').next().unwrap_or(authority);
    let host = host.split(':').next().unwrap_or(host);
    host.trim_end_matches('.').eq_ignore_ascii_case(LOCAL_HOST)
}

/// The address of the local page `file` under [`LOCAL_HOST`], with its
/// folder; `None` when it has no name or no folder.
#[must_use]
pub fn local_page(file: &Path) -> Option<(&Path, String)> {
    let folder = file.parent().filter(|_| file.is_absolute())?;
    let Some(Component::Normal(name)) = file.components().next_back() else {
        return None;
    };
    let name = name.to_str()?;
    let mut address = format!("https://{LOCAL_HOST}/");
    for byte in name.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            address.push(char::from(byte));
        } else {
            address.push('%');
            for half in [byte >> 4, byte & 0xF] {
                address.push(char::from(b"0123456789ABCDEF"[usize::from(half)]));
            }
        }
    }
    Some((folder, address))
}

/// The script that adds `css` after the page's own style sheets, on the
/// page itself and not on the frames in it.
///
/// The sheet is adopted rather than written as an element, so a page's
/// content policy does not refuse it.
#[must_use]
pub fn style_script(css: &str) -> String {
    format!(
        "(() => {{ if (window !== window.top) return; \
         const sheet = new CSSStyleSheet(); sheet.replaceSync({}); \
         document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet]; }})();",
        script_string(css)
    )
}

/// `text` as a string of a script, safe whatever it holds.
fn script_string(text: &str) -> String {
    let mut quoted = String::with_capacity(text.len() + 2);
    quoted.push('"');
    for unit in text.encode_utf16() {
        match char::from_u32(u32::from(unit)) {
            Some(c) if c.is_ascii_alphanumeric() || " .,;:-_#(){}%!*+/=@".contains(c) => {
                quoted.push(c);
            }
            _ => {
                quoted.push_str("\\u");
                for shift in [12, 8, 4, 0] {
                    let half = usize::from((unit >> shift) & 0xF);
                    quoted.push(char::from(b"0123456789abcdef"[half]));
                }
            }
        }
    }
    quoted.push('"');
    quoted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_web_and_the_chosen_folder_are_reached() {
        for allowed in [
            "https://overlay.example/a?b#c",
            "HTTP://127.0.0.1:8080/",
            "about:blank",
            "about:srcdoc",
        ] {
            assert!(may_load(allowed, false), "{allowed}");
            assert!(may_load(allowed, true), "{allowed}");
        }
        for refused in [
            "file:///C:/Users/a/secrets.txt",
            "javascript:alert(1)",
            "data:text/html,x",
            "blob:https://a.example/1",
            "edge://settings",
            "about:config",
            "ms-settings:privacy",
            "ftp://a.example/",
            "view-source:https://a.example/",
            "\\\\server\\share",
            "",
            "é",
        ] {
            assert!(!may_load(refused, false), "{refused}");
            assert!(!may_load(refused, true), "{refused}");
        }
    }

    #[test]
    fn a_site_cannot_reach_the_name_local_pages_use() {
        for target in [
            format!("https://{LOCAL_HOST}/goal.html"),
            format!("http://{LOCAL_HOST}"),
            format!("https://{}:443/x", LOCAL_HOST.to_uppercase()),
            format!("https://{LOCAL_HOST}./x"),
            format!("https://a@{LOCAL_HOST}/x"),
        ] {
            assert!(!may_load(&target, false), "{target}");
            assert!(may_load(&target, true), "{target}");
        }
        assert!(may_load("https://example/?openrecord-page.example", false));
    }

    #[test]
    fn a_local_page_is_named_by_its_file_alone() {
        #[cfg(windows)]
        let (file, folder) = (
            r"D:\Mes pages\but #1 é 100%.html",
            Path::new(r"D:\Mes pages"),
        );
        #[cfg(not(windows))]
        let (file, folder) = (
            "/srv/Mes pages/but #1 é 100%.html",
            Path::new("/srv/Mes pages"),
        );
        assert_eq!(
            local_page(Path::new(file)),
            Some((
                folder,
                "https://openrecord-page.example/but%20%231%20%C3%A9%20100%25.html".to_owned()
            ))
        );
        assert_eq!(local_page(Path::new("page.html")), None, "not absolute");
        assert_eq!(local_page(Path::new("/")), None);
    }

    #[test]
    fn a_style_sheet_cannot_leave_its_string() {
        let script = style_script("a::after { content: \"\\\"\"; }\n</script>é");
        let start = script.find("replaceSync(\"").unwrap() + "replaceSync(\"".len();
        let end = script.find("\"); document").unwrap();
        let inside = &script[start..end];
        assert!(!inside.contains(['"', '\n', '<', '\'']), "{inside}");
        assert!(inside.contains("\\u0022"));
        assert!(inside.contains("\\u005c"));
        assert!(inside.contains("\\u00e9"));
    }
}

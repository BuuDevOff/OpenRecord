//! Malformed and randomized answers to the update check
//! (`docs/security/fuzzing.md`): the release list of the GitHub API and
//! a release's `SHA256SUMS.txt`, both read from the network.
//!
//! The seeds are answers shaped as GitHub and `sha256sum` write them.
//! Each case must be read or refused without a panic or a hang.

// Also used by the sign-in's checks (`oauth/fuzz_tests.rs`): a file may
// be loaded as one module only.
#[path = "../../../tests/fuzz/harness.rs"]
pub(crate) mod harness;
#[path = "../../../tests/fuzz/json.rs"]
pub(crate) mod json;

use openrecord_application::services::chat::pictures::{ChatPicture, MAX_PICTURE_SIDE};

use crate::checksums::sha256_of;
use crate::github::parse;

const ITERATIONS: usize = 4000;

const LIST: &str = r#"[
  {"tag_name": "v0.2.0", "draft": false, "prerelease": true,
   "html_url": "https://example.test/releases/tag/v0.2.0",
   "assets": [
     {"name": "OpenRecord-0.2.0-windows-x64-setup.exe", "size": 7000000,
      "browser_download_url": "https://example.test/download/v0.2.0/setup.exe"},
     {"name": "SHA256SUMS.txt", "size": 500,
      "browser_download_url": "https://example.test/download/v0.2.0/SHA256SUMS.txt"}
   ]},
  {"tag_name": "v0.3.0-rc.1+build.5", "draft": true, "html_url": "https://example.test/draft", "assets": []},
  {"tag_name": "nightly", "draft": false, "html_url": "https://example.test/nightly", "assets": []},
  {"tag_name": "v0.1.0", "draft": false, "html_url": "https://example.test/v0.1.0"}
]"#;

const SUMS: &str = "\
5f862c3518d766b04c3697e7588b76616cce4bcf2719a52665001e32d9229554  OpenRecord-0.2.0-windows-x64-setup.exe
c5cf3dca0bff5b4877f11172a1e2f0cd38a12cab77b5fbb5be846f21e2e71231 *OpenRecord-0.2.0-linux-x64.AppImage
";

#[test]
fn fuzz_the_release_list() {
    assert_eq!(parse(LIST.as_bytes()).unwrap().len(), 2);
    json::check(
        "release list",
        vec![LIST.as_bytes().to_vec()],
        ITERATIONS,
        |input| {
            let _ = parse(input);
        },
    );
}

#[test]
fn fuzz_the_checksum_list() {
    let name = "OpenRecord-0.2.0-windows-x64-setup.exe";
    assert!(sha256_of(SUMS, name).is_ok());
    harness::check(
        "checksum list",
        vec![SUMS.as_bytes().to_vec()],
        ITERATIONS,
        move |input| {
            let text = String::from_utf8_lossy(input);
            let _ = sha256_of(&text, name);
            let _ = sha256_of(&text, "OpenRecord-0.2.0-linux-x64.AppImage");
        },
    );
}

/// What the site says of the plugins: what is kept is read back the same.
#[test]
fn fuzz_the_shop_window() {
    json::check(
        "shop window",
        vec![crate::showcase_tests::ANSWER.as_bytes().to_vec()],
        ITERATIONS,
        |input| {
            if let Some(shown) = crate::showcase::parse(input) {
                let kept = crate::showcase::encode(&shown);
                assert_eq!(crate::showcase::decode(&kept), Some(shown));
            }
        },
    );
}

/// The header check of a chat picture, before anything decodes it: what
/// passes has the sides it says, within the cap.
#[test]
fn fuzz_the_header_of_a_chat_picture() {
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    png.extend([0, 0, 0, 28, 0, 0, 0, 28, 8, 6, 0, 0, 0, 0, 0, 0, 0]);
    // Start of image, a comment of four bytes, then a frame of 32 by 32.
    let jpeg = [
        0xFF, 0xD8, 0xFF, 0xFE, 0, 6, 1, 2, 3, 4, 0xFF, 0xC0, 0, 11, 8, 0, 32, 0, 32, 1, 1, 0x11, 0,
    ]
    .to_vec();
    for seed in [&png, &jpeg] {
        assert!(ChatPicture::check(seed.clone()).is_ok());
    }
    harness::check(
        "chat picture headers",
        vec![png, jpeg],
        ITERATIONS,
        |input| {
            if let Ok(picture) = ChatPicture::check(input.to_vec()) {
                let sides = 1..=MAX_PICTURE_SIDE;
                assert!(sides.contains(&picture.width()) && sides.contains(&picture.height()));
                assert_eq!(picture.bytes(), input);
            }
        },
    );
}

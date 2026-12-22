//! Malformed and randomized messages between the app and a browser
//! source's process (`docs/security/fuzzing.md`, ADR-0313): what the app
//! reads from a process that holds a browser, and what that process reads
//! from the app. No process, page or browser is started.

#[path = "../../../tests/fuzz/alloc.rs"]
mod alloc;
#[path = "../../../tests/fuzz/harness.rs"]
mod harness;

use openrecord_application::ports::browser_page::BrowserPage;
use openrecord_platform::browser_source::protocol::{FromHost, HostProblem, Opening, ToHost};

#[global_allocator]
static ALLOCATOR: alloc::Counting = alloc::Counting;

const ITERATIONS: usize = 20_000;

/// Bytes of the pictures asked for: 8 by 4 pixels.
const PICTURE: usize = 8 * 4 * 4;

/// Most bytes of a message that is no picture.
const MAX_BODY: usize = 64 * 1024;

/// The messages `input` holds, until the pipe ends or one is refused.
fn from_host(mut input: &[u8]) -> Vec<FromHost> {
    std::iter::from_fn(|| FromHost::read(&mut input, PICTURE).ok().flatten()).collect()
}

fn to_host(mut input: &[u8]) -> Vec<ToHost> {
    std::iter::from_fn(|| ToHost::read(&mut input).ok().flatten()).collect()
}

#[test]
fn fuzz_what_a_pages_process_says() {
    let mut seed = Vec::new();
    for message in [
        FromHost::Ready,
        FromHost::Alive,
        FromHost::Loaded,
        FromHost::Problem(HostProblem::NotLoaded),
        FromHost::Picture(vec![7; PICTURE].into()),
        FromHost::Problem(HostProblem::Failed),
    ] {
        message.write(&mut seed).expect("a message");
    }
    assert_eq!(from_host(&seed).len(), 6);
    harness::check(
        "browser source process messages",
        vec![seed],
        ITERATIONS,
        |input| {
            // A lying length is refused before anything is held for it.
            let cap = 2 * MAX_BODY + 64 * input.len();
            alloc::bounded("browser source process messages", cap, || {
                for message in from_host(input) {
                    if let FromHost::Picture(rows) = message {
                        assert_eq!(rows.len(), PICTURE, "only the size asked for");
                    }
                }
            });
        },
    );
}

#[test]
fn fuzz_what_a_pages_process_is_told() {
    let opening = |page| {
        ToHost::Open(Opening {
            page,
            width: 640,
            height: 360,
            fps: 30,
            css: "body { color: red; }\n".into(),
            profile: "profile".into(),
        })
    };
    let mut seed = Vec::new();
    for message in [
        opening(BrowserPage::Address(
            "https://overlay.example/\u{e9}".into(),
        )),
        ToHost::Reload,
        opening(BrowserPage::File("overlay.html".into())),
    ] {
        message.write(&mut seed).expect("a message");
    }
    assert_eq!(to_host(&seed).len(), 3);
    harness::check("browser source orders", vec![seed], ITERATIONS, |input| {
        let cap = 2 * MAX_BODY + 64 * input.len();
        alloc::bounded("browser source orders", cap, || {
            for message in to_host(input) {
                // What was read is written and read back the same.
                let mut again = Vec::new();
                message.write(&mut again).expect("a message read once");
                assert_eq!(to_host(&again), [message]);
            }
        });
    });
}

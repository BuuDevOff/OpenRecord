//! The JavaScript examples of the plugin SDK guide run: each is loaded and
//! called with one of each event.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use serde_json::Value;

use super::offered::{events, Heard};
use crate::clock::Clock;
use crate::event::{Engine, Event};
use crate::files::Files;
use crate::host::Host;
use crate::js::Js;

const GUIDE: &str = include_str!("../../../../docs/guide/plugin-sdk.md");

fn examples() -> Vec<&'static str> {
    let blocks = GUIDE.split("```js\n").skip(1);
    let blocks = blocks.map(|block| block.split("```").next().unwrap());
    blocks
        .filter(|block| block.contains("definePlugin"))
        .collect()
}

/// The first value of each setting `script` offers, checked as they are
/// before they are offered.
fn first_values(script: &Js) -> BTreeMap<String, String> {
    let Some(written) = script.list("settings").unwrap() else {
        return BTreeMap::new();
    };
    let settings = crate::settings::read(written).unwrap();
    let settings = settings.iter().map(|one| {
        let one = serde_json::to_value(one).unwrap();
        let first = match &one["default"] {
            Value::Null => String::new(),
            Value::String(text) => text.clone(),
            other => other.to_string(),
        };
        (one["key"].as_str().unwrap().to_owned(), first)
    });
    settings.collect()
}

#[test]
fn every_example_of_the_guide_runs() {
    let examples = examples();
    assert!(examples.len() >= 5, "{} examples", examples.len());
    for (number, source) in examples.into_iter().enumerate() {
        let folder = std::env::temp_dir();
        let folder = folder.join(format!("or-guide-{number}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("main"), source).unwrap();
        let host = Rc::new(Heard {
            files: Rc::new(Files::of_one(&folder, "main", source.len())),
            clock: Clock::default(),
            logs: RefCell::default(),
            asked: RefCell::default(),
        });
        let script = Js::load(Rc::clone(&host) as Rc<dyn Host>, "main", 64 << 20);
        let script = script.unwrap_or_else(|why| panic!("example {number}: {why}"));
        let values = first_values(&script);
        // Drawn before anything happened, and again after.
        for event in events().into_iter().chain(events()) {
            let event = match event {
                Event::Draw {
                    picture, time_us, ..
                } => Event::Draw {
                    picture,
                    time_us,
                    settings: values.clone(),
                },
                other => other,
            };
            if script.takes(&event) {
                let called = script.call(event, &mut |_| {});
                called.unwrap_or_else(|why| panic!("example {number}: {why}"));
            }
        }
        std::fs::remove_dir_all(&folder).unwrap();
    }
}

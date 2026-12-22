//! Structure-aware mutations of JSON documents for the stored-file
//! tests (`docs/security/fuzzing.md`). Byte mutations of a JSON file
//! mostly give text `serde_json` refuses; these keep the document valid
//! JSON and change what the decoder after it sees: a value of another
//! type, a negative, fractional or huge number, a long string, a key
//! removed, an array element repeated many times.
//!
//! Include with `#[path]` next to `harness.rs`, as `json`, in a crate
//! that depends on `serde_json`.

// Shared by the test modules of several crates; each uses part of it.
#![allow(dead_code)]

use serde_json::{Map, Number, Value};

use super::harness::Rng;

/// Numbers a decoder must refuse or bound.
const NUMBERS: [f64; 10] = [
    0.0,
    -1.0,
    0.5,
    -0.5,
    1e308,
    -1e308,
    4_294_967_296.0,
    1.8e19,
    -9.3e18,
    65_536.0,
];

fn random_value(rng: &mut Rng) -> Value {
    match rng.below(10) {
        0 => Value::Null,
        1 => Value::Bool(rng.chance(50)),
        2 => Value::Number(Number::from(rng.interesting())),
        3 => Value::Number(Number::from(-1 - i64::from(rng.byte()) * 4099)),
        4 => Number::from_f64(NUMBERS[rng.below(NUMBERS.len())]).map_or(Value::Null, Value::Number),
        5 => Value::String(String::new()),
        6 => {
            let len = [1, 64, 4096, 70_000][rng.below(4)];
            let unit = ["a", "\u{0}", "\u{202e}", "é", "/", ".."][rng.below(6)];
            Value::String(unit.repeat(len))
        }
        7 => Value::Array(Vec::new()),
        8 => Value::Object(Map::new()),
        _ => Value::String("version".to_owned()),
    }
}

/// How many nodes `value` has, itself included.
fn count(value: &Value) -> usize {
    1 + match value {
        Value::Array(items) => items.iter().map(count).sum(),
        Value::Object(map) => map.values().map(count).sum(),
        _ => 0,
    }
}

/// The node numbered `index` in depth-first order.
fn node(value: &mut Value, mut index: usize) -> &mut Value {
    if index == 0 {
        return value;
    }
    index -= 1;
    let children: Vec<&mut Value> = match value {
        Value::Array(items) => items.iter_mut().collect(),
        Value::Object(map) => map.values_mut().collect(),
        _ => unreachable!("leaves have no children"),
    };
    for child in children {
        let size = count(child);
        if index < size {
            return node(child, index);
        }
        index -= size;
    }
    unreachable!("the index is below the node count")
}

fn mutate_once(rng: &mut Rng, document: &mut Value) {
    let target = rng.below(count(document));
    let value = node(document, target);
    match value {
        Value::Object(map) if !map.is_empty() && rng.chance(50) => {
            let keys: Vec<String> = map.keys().cloned().collect();
            let key = &keys[rng.below(keys.len())];
            if rng.chance(50) {
                map.remove(key);
            } else {
                let moved = map.remove(key).unwrap_or(Value::Null);
                map.insert(format!("{key}_"), moved);
            }
        }
        Value::Array(items) if !items.is_empty() && rng.chance(50) => {
            let at = rng.below(items.len());
            match rng.below(3) {
                0 => {
                    items.remove(at);
                }
                1 => {
                    let copy = items[at].clone();
                    let times = [1, 16, 1000][rng.below(3)];
                    for _ in 0..times {
                        items.push(copy.clone());
                    }
                }
                _ => {
                    let other = rng.below(items.len());
                    items.swap(at, other);
                }
            }
        }
        Value::Number(number) if rng.chance(50) => {
            // Near the old value: off by one, negated, scaled.
            let old = number.as_f64().unwrap_or(0.0);
            let new = [old + 1.0, old - 1.0, -old, old * 1000.0, old / 3.0][rng.below(5)];
            *value = Number::from_f64(new).map_or(Value::Null, Value::Number);
        }
        _ => *value = random_value(rng),
    }
}

/// `document` with one to four structural mutations, as JSON bytes.
/// Now and then the bytes are also mutated, for text that is no longer
/// JSON.
pub fn mutate(rng: &mut Rng, document: &Value) -> Vec<u8> {
    let mut document = document.clone();
    for _ in 0..=rng.below(4) {
        mutate_once(rng, &mut document);
    }
    let bytes = serde_json::to_vec(&document).expect("a JSON value serializes");
    if rng.chance(10) {
        super::harness::mutate(rng, &bytes)
    } else {
        bytes
    }
}

/// Each seed of [`check`] is cut at this many lengths: text formats
/// refuse a cut file at its first missing byte, and the stores write a
/// file for each case.
const CUTS: usize = 24;

/// Like [`super::harness::check`] for a JSON file format: `seeds` are
/// valid files, parsed as they are and cut at [`CUTS`] lengths; the
/// random cases are structural mutations of them.
pub fn check<F>(name: &str, seeds: Vec<Vec<u8>>, default_iterations: usize, parse: F) -> usize
where
    F: Fn(&[u8]) + Send + 'static,
{
    super::harness::check_with(
        name,
        seeds,
        CUTS,
        default_iterations,
        |rng, seed| {
            let document = serde_json::from_slice(seed).expect("a seed is valid JSON");
            mutate(rng, &document)
        },
        parse,
    )
}

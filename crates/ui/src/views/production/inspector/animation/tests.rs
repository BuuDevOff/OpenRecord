//! Tests of the numbers of an animation; the editor itself is tested with
//! the inspector.

use super::*;

fn line() -> Timeline {
    let mut line = Timeline::new();
    line.insert(Keyframe::at_rest(0));
    line.insert(Keyframe::at_rest(500));
    line
}

#[test]
fn each_number_is_read_as_it_was_put() {
    for (number, value) in [
        (Number::Length, 2500.0),
        (Number::Time, 300.0),
        (Number::Right, -400.5),
        (Number::Down, 12.25),
        (Number::Turn, 720.0),
        (Number::Size, 150.0),
        (Number::Opacity, 25.0),
    ] {
        let mut line = line();
        let key = number.put(&mut line, 1, value);
        assert_eq!(key, 1);
        let read = number.of(&line, line.keys.get(1)).unwrap();
        assert!((read - value).abs() < 1e-4, "{number:?}: {read}");
        // The other key does not change.
        assert_eq!(line.keys[0], Keyframe::at_rest(0));
    }
}

#[test]
fn a_key_moved_before_another_changes_place() {
    let mut line = line();
    line.keys[0].at_ms = 100;
    assert_eq!(Number::Time.put(&mut line, 1, 50.0), 0);
    assert_eq!(line.keys[0].at_ms, 50);
    assert_eq!(line.keys[1].at_ms, 100);
}

#[test]
fn numbers_are_typed_with_a_comma_or_a_point_and_a_unit() {
    assert_eq!(parse(" 12,5 "), Some(12.5));
    assert_eq!(parse("-90°"), Some(-90.0));
    assert_eq!(parse("150 %"), Some(150.0));
    for wrong in ["", "a", "inf", "nan", "1 2"] {
        assert_eq!(parse(wrong), None, "{wrong}");
    }
    assert_eq!(shown(-0.0), "0");
    assert_eq!(shown(33.333_333), "33.33");
    assert_eq!(shown(100.0), "100");
}

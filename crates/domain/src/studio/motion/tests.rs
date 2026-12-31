//! Tests of the easings, the turns and the presets.

use super::*;
use crate::studio::{Transition, TransitionKind};

fn near(one: f64, other: f64) -> bool {
    (one - other).abs() < 1e-6
}

#[test]
fn every_easing_starts_at_the_start_and_ends_at_the_end() {
    for easing in [
        Easing::Linear,
        Easing::In,
        Easing::Out,
        Easing::InOut,
        Easing::Curve(Bezier::DEFAULT),
        Easing::Curve(Bezier::PAST_THE_END),
    ] {
        for (time, at) in [(-1.0, 0.0), (0.0, 0.0), (1.0, 1.0), (2.0, 1.0)] {
            assert!(near(easing.at(time), at), "{easing:?} at {time}");
        }
        assert!(near(easing.at(f64::NAN), 0.0));
        // No step on the way.
        let mut last = 0.0;
        for step in 1..=1000 {
            let now = easing.at(f64::from(step) / 1000.0);
            assert!((now - last).abs() < 0.02, "{easing:?} at {step}");
            last = now;
        }
    }
}

#[test]
fn the_easings_are_slow_where_they_say() {
    assert!(Easing::In.at(0.25) < 0.1);
    assert!(Easing::Out.at(0.25) > 0.5);
    assert!(near(Easing::InOut.at(0.5), 0.5));
    assert!(near(Easing::InOut.at(0.25) + Easing::InOut.at(0.75), 1.0));
}

#[test]
fn a_curve_follows_its_points() {
    // On the diagonal: a straight line.
    let straight = Bezier::new([250, 250, 750, 750]).unwrap();
    for time in [0.1, 0.33, 0.5, 0.9] {
        assert!(near(straight.at(time), time));
    }
    // Symmetrical: half way at half the time.
    assert!(near(Bezier::new([420, 0, 580, 1000]).unwrap().at(0.5), 0.5));
    let most = (0..100)
        .map(|step| Bezier::PAST_THE_END.at(f64::from(step) / 100.0))
        .fold(0.0, f64::max);
    assert!(most > 1.0, "{most}");
}

#[test]
fn a_point_out_of_its_range_is_refused() {
    for points in [
        [-1, 0, 0, 0],
        [0, 0, 1001, 0],
        [0, -1001, 0, 0],
        [0, 0, 0, 2001],
    ] {
        assert_eq!(Bezier::new(points), Err(StudioError::MotionCurve));
    }
    let widest = [0, -1000, 1000, 2000];
    assert_eq!(Bezier::new(widest).unwrap().points(), widest);
}

#[test]
fn a_source_turns_the_way_asked() {
    for (from, to, [short, clockwise, counter]) in [
        (0.0, 90.0, [90.0, 90.0, -270.0]),
        (90.0, 0.0, [-90.0, 270.0, -90.0]),
        (350.0, 10.0, [20.0, 20.0, -340.0]),
        (-170.0, 170.0, [-20.0, 340.0, -20.0]),
        (0.0, 180.0, [180.0, 180.0, -180.0]),
        (45.0, 45.0, [0.0; 3]),
        (0.0, 360.0, [0.0; 3]),
    ] {
        assert!(near(Turn::Shortest.degrees(from, to), short));
        assert!(near(Turn::Clockwise.degrees(from, to), clockwise));
        assert!(near(Turn::Counterclockwise.degrees(from, to), counter));
    }
}

#[test]
fn every_preset_makes_a_transition() {
    for preset in MotionPreset::ALL {
        let (ms, motion) = preset.settings();
        let made = Transition::motion(ms, motion).unwrap();
        assert_eq!(made.kind(), TransitionKind::Motion);
        assert_eq!(made.motion_settings(), Some(motion));
    }
}

#[test]
fn the_delay_comes_before_the_movement() {
    let motion = Motion {
        delay_ms: 200,
        ..Motion::default()
    };
    let made = Transition::motion(600, motion).unwrap();
    assert_eq!((made.duration_ms(), made.total_ms()), (600, 800));
    assert_eq!(made.at_once().total_ms(), 600);
    assert_eq!(Transition::DEFAULT.at_once(), Transition::DEFAULT);
    let late = Motion {
        delay_ms: Motion::MAX_DELAY_MS + 1,
        ..motion
    };
    assert_eq!(Transition::motion(600, late), Err(StudioError::MotionDelay));
    assert_eq!(
        Transition::motion(10, motion),
        Err(StudioError::TransitionDuration(TransitionKind::Motion))
    );
}

//! Changing the rule being edited, by the place of its parts: no view and
//! no text here.

use openrecord_domain::automation::{Action, Branch, Check, Condition, Group, Join, Rule};

/// Where a condition is: the place in each group, from the outer one in.
pub(super) type Path = Vec<usize>;

/// The group at `path`; the outer one at an empty path.
pub(super) fn group_mut<'a>(root: &'a mut Group, path: &[usize]) -> Option<&'a mut Group> {
    path.iter()
        .try_fold(root, |group, place| match group.of.get_mut(*place)? {
            Condition::Group(group) => Some(group),
            Condition::Check(_) => None,
        })
}

/// The check at `path`.
pub(super) fn check_mut<'a>(root: &'a mut Group, path: &[usize]) -> Option<&'a mut Check> {
    let (place, group) = path.split_last()?;
    match group_mut(root, group)?.of.get_mut(*place)? {
        Condition::Check(check) => Some(check),
        Condition::Group(_) => None,
    }
}

/// Add `part` at the end of the group at `path`; returns where it is.
pub(super) fn add(root: &mut Group, path: &[usize], part: Condition) -> Option<Path> {
    let group = group_mut(root, path)?;
    group.of.push(part);
    let mut at = path.to_vec();
    at.push(group.of.len() - 1);
    Some(at)
}

/// Take out the condition at `path`.
pub(super) fn remove(root: &mut Group, path: &[usize]) {
    let Some((place, group)) = path.split_last() else {
        return;
    };
    if let Some(group) = group_mut(root, group).filter(|group| *place < group.of.len()) {
        group.of.remove(*place);
    }
}

/// A group in a group: the other join than that of the one it goes in, as
/// the same one would change nothing.
pub(super) fn inner_group(outer: Join) -> Condition {
    Condition::Group(Group {
        join: if outer == Join::Any {
            Join::All
        } else {
            Join::Any
        },
        of: Vec::new(),
    })
}

/// The steps of `branch`.
pub(super) fn steps_mut(rule: &mut Rule, branch: Branch) -> &mut Vec<Action> {
    match branch {
        Branch::Then => &mut rule.then,
        Branch::Else => &mut rule.otherwise,
    }
}

/// Move the step at `place` one up or down. Returns whether it moved.
pub(super) fn move_step(steps: &mut [Action], place: usize, down: bool) -> bool {
    let other = if down {
        Some(place + 1)
    } else {
        place.checked_sub(1)
    };
    match other.filter(|other| (*other).max(place) < steps.len()) {
        Some(other) => {
            steps.swap(place, other);
            true
        }
        None => false,
    }
}

/// Milliseconds as seconds a person reads, `1.5`.
pub(super) fn seconds_text(ms: u32) -> String {
    let text = format!("{}.{:03}", ms / 1000, ms % 1000);
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// Seconds as someone types them, `1.5` or `1,5`, in milliseconds. Nothing
/// is none.
pub(super) fn parse_seconds(text: &str) -> Option<u32> {
    let text = text.trim().replace(',', ".");
    if text.is_empty() {
        return Some(0);
    }
    let seconds: f64 = text.parse().ok()?;
    let ms = (seconds * 1000.0).round();
    // The largest is checked with the rule; this only keeps it a number.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // checked just before
    (ms >= 0.0 && ms <= f64::from(u32::MAX)).then_some(ms as u32)
}

#[cfg(test)]
mod tests {
    use openrecord_domain::automation::{StreamState, Test};
    use openrecord_domain::ids::RuleId;

    use super::*;

    fn check() -> Condition {
        Condition::Check(Check::new(Test::Stream(StreamState::Live)))
    }

    #[test]
    fn parts_are_added_found_and_taken_out_by_their_place() {
        let mut root = Group::default();
        assert_eq!(add(&mut root, &[], check()), Some(vec![0]));
        let inner = add(&mut root, &[], inner_group(Join::All)).unwrap();
        assert_eq!(group_mut(&mut root, &inner).unwrap().join, Join::Any);
        let deep = add(&mut root, &inner, check()).unwrap();
        assert_eq!(deep, [1, 0]);
        check_mut(&mut root, &deep).unwrap().negated = true;
        assert!(root.checks()[1].negated);
        assert_eq!(check_mut(&mut root, &inner), None);
        assert_eq!(add(&mut root, &[0], check()), None, "a check holds nothing");
        remove(&mut root, &[7]);
        remove(&mut root, &[0]);
        remove(&mut root, &[]);
        assert_eq!(root.checks().len(), 1);
    }

    #[test]
    fn steps_move_within_their_branch() {
        let mut rule = Rule::new(RuleId::from_raw(1), "Rule");
        rule.then = vec![Action::Wait { ms: 1 }, Action::Wait { ms: 2 }];
        let steps = steps_mut(&mut rule, Branch::Then);
        assert!(!move_step(steps, 0, false));
        assert!(!move_step(steps, 1, true));
        assert!(move_step(steps, 0, true));
        assert_eq!(rule.then[0], Action::Wait { ms: 2 });
    }

    #[test]
    fn seconds_are_read_as_they_are_typed() {
        for (text, ms) in [("1.5", 1500), ("1,5", 1500), (" 2 ", 2000), ("", 0)] {
            assert_eq!(parse_seconds(text), Some(ms), "{text}");
        }
        for wrong in ["-1", "a", "NaN", "inf", "1e99"] {
            assert_eq!(parse_seconds(wrong), None, "{wrong}");
        }
        for (ms, text) in [
            (1500, "1.5"),
            (2000, "2"),
            (0, "0"),
            (100_000, "100"),
            (1, "0.001"),
        ] {
            assert_eq!(seconds_text(ms), text);
        }
    }
}

//! The plan: exposure by platform, Competitive Protection, the
//! synchronized mode, the changes between two plans and their posting to
//! the controllers' mailboxes.

use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::delay::StreamDelay;

use super::plan::{
    DelayMode, DelayPlan, DestinationDelay, Exposure, MinimumNote, ResolvedPlan, TargetChange,
};
use super::post::{post_changes, PostChangesError};
use crate::services::delay_controller::{DelayMailbox, Lowering};

fn delay(seconds: u32) -> StreamDelay {
    StreamDelay::from_seconds(seconds).expect("delay")
}

fn id(raw: u64) -> DestinationId {
    DestinationId::from_raw(raw)
}

fn on(raw: u64, platform: &str, seconds: u32) -> DestinationDelay {
    DestinationDelay::new(id(raw), &PlatformId::new(platform), delay(seconds))
}

#[test]
fn catalog_platforms_are_public_and_the_custom_server_exempt() {
    // Self-hosted catalog entries too: who watches them is not known.
    for platform in [
        "twitch", "youtube", "kick", "tiktok", "facebook", "owncast", "plugin",
    ] {
        assert_eq!(
            Exposure::of_platform(&PlatformId::new(platform)),
            Exposure::Public,
            "{platform}"
        );
    }
    assert_eq!(
        Exposure::of_platform(&PlatformId::custom()),
        Exposure::Exempt
    );
    // An id the catalog does not know is treated as public: fail-closed.
    assert_eq!(
        Exposure::of_platform(&PlatformId::new("not-in-the-catalog")),
        Exposure::Public
    );
}

#[test]
fn without_protection_each_destination_plays_its_own_delay() {
    let plan = DelayPlan {
        mode: DelayMode::PerDestination,
        minimum: None,
        destinations: vec![
            on(1, "twitch", 120),
            on(2, "youtube", 90),
            on(3, "custom", 0),
        ],
    };
    let resolved = plan.resolve();
    let targets: Vec<u32> = resolved
        .delays
        .iter()
        .map(|resolved| resolved.target.seconds())
        .collect();
    assert_eq!(targets, [120, 90, 0]);
    assert!(resolved
        .delays
        .iter()
        .all(|resolved| resolved.note.is_none()));
    assert_eq!(resolved.warnings().count(), 0);
    assert!(!resolved.synchronized());
    // A minimum of 0 is no protection.
    let off = DelayPlan {
        minimum: Some(StreamDelay::OFF),
        ..plan.clone()
    };
    assert_eq!(off.resolve(), resolved);
}

#[test]
fn competitive_protection_raises_public_destinations_and_leaves_exempt_ones() {
    let minimum = delay(60);
    let mut kick = on(4, "kick", 10);
    kick.below_minimum_allowed = true;
    // A self-hosted server the user says only friends watch.
    let mut friends = on(5, "owncast", 5);
    friends.exposure = Exposure::Exempt;
    let plan = DelayPlan {
        mode: DelayMode::PerDestination,
        minimum: Some(minimum),
        destinations: vec![
            on(1, "twitch", 30),
            on(2, "youtube", 90),
            on(3, "custom", 0),
            kick,
            friends,
        ],
    };
    let resolved = plan.resolve();
    let twitch = resolved.of(id(1)).expect("twitch");
    assert_eq!((twitch.asked, twitch.target), (delay(30), minimum));
    assert_eq!(twitch.note, Some(MinimumNote::Raised { minimum }));
    assert!(!twitch.warns());
    // At or above the minimum: untouched.
    let youtube = resolved.of(id(2)).expect("youtube");
    assert_eq!((youtube.target, youtube.note), (delay(90), None));
    // A custom server, and a server made exempt, may stay below, even at
    // 0.
    let custom = resolved.of(id(3)).expect("custom");
    assert_eq!((custom.target, custom.note), (StreamDelay::OFF, None));
    let owncast = resolved.of(id(5)).expect("owncast");
    assert_eq!((owncast.target, owncast.note), (delay(5), None));
    // A public destination the user allowed below: kept, and warned.
    let below = resolved.of(id(4)).expect("kick");
    assert_eq!(below.target, delay(10));
    assert_eq!(below.note, Some(MinimumNote::BelowMinimum { minimum }));
    let warnings: Vec<DestinationId> = resolved
        .warnings()
        .map(|resolved| resolved.destination)
        .collect();
    assert_eq!(warnings, [id(4)]);
}

#[test]
fn an_exempt_destination_overridden_as_public_is_protected() {
    let mut private = on(1, "custom", 0);
    private.exposure = Exposure::Public;
    let plan = DelayPlan {
        mode: DelayMode::PerDestination,
        minimum: Some(delay(30)),
        destinations: vec![private],
    };
    assert_eq!(plan.resolve().delays[0].target, delay(30));
    // And a public one overridden as exempt may stay at 0.
    let mut test_channel = on(2, "twitch", 0);
    test_channel.exposure = Exposure::Exempt;
    let plan = DelayPlan {
        destinations: vec![test_channel],
        ..plan
    };
    assert_eq!(plan.resolve().delays[0].target, StreamDelay::OFF);
}

#[test]
fn the_synchronized_mode_plays_one_delay_everywhere() {
    let plan = DelayPlan {
        mode: DelayMode::Global(delay(45)),
        minimum: None,
        destinations: vec![on(1, "twitch", 120), on(2, "custom", 0), on(3, "kick", 0)],
    };
    let resolved = plan.resolve();
    assert!(resolved.synchronized());
    assert!(resolved
        .delays
        .iter()
        .all(|resolved| resolved.target == delay(45) && resolved.note.is_none()));
}

#[test]
fn the_minimum_raises_the_whole_synchronized_plan() {
    let minimum = delay(60);
    let mut allowed = on(3, "kick", 0);
    allowed.below_minimum_allowed = true;
    let plan = DelayPlan {
        mode: DelayMode::Global(delay(20)),
        minimum: Some(minimum),
        destinations: vec![on(1, "twitch", 0), on(2, "custom", 0), allowed],
    };
    let resolved = plan.resolve();
    // One public destination must be raised: everyone follows, in step.
    assert!(resolved.synchronized());
    assert!(resolved
        .delays
        .iter()
        .all(|resolved| resolved.target == minimum && resolved.asked == delay(20)));
    assert_eq!(
        resolved.of(id(1)).and_then(|resolved| resolved.note),
        Some(MinimumNote::Raised { minimum })
    );
    assert_eq!(
        resolved.of(id(3)).and_then(|resolved| resolved.note),
        Some(MinimumNote::Raised { minimum })
    );
    assert_eq!(resolved.of(id(2)).and_then(|resolved| resolved.note), None);
    assert_eq!(resolved.warnings().count(), 0);

    // Every public destination allowed below: the asked delay, warned.
    let mut twitch = on(1, "twitch", 0);
    twitch.below_minimum_allowed = true;
    let plan = DelayPlan {
        destinations: vec![twitch, on(2, "custom", 0), allowed],
        ..plan
    };
    let resolved = plan.resolve();
    assert!(resolved.synchronized());
    assert!(resolved
        .delays
        .iter()
        .all(|resolved| resolved.target == delay(20)));
    let warnings: Vec<DestinationId> = resolved
        .warnings()
        .map(|resolved| resolved.destination)
        .collect();
    assert_eq!(warnings, [id(1), id(3)]);

    // Only exempt destinations: nothing to raise.
    let plan = DelayPlan {
        destinations: vec![on(2, "custom", 0), on(4, "custom", 0)],
        ..plan
    };
    let resolved = plan.resolve();
    assert!(resolved
        .delays
        .iter()
        .all(|resolved| resolved.target == delay(20) && resolved.note.is_none()));
}

#[test]
fn changes_between_plans_flag_large_drops() {
    let before = DelayPlan {
        mode: DelayMode::Global(delay(300)),
        minimum: None,
        destinations: vec![on(1, "twitch", 0), on(2, "youtube", 0)],
    }
    .resolve();
    let mut plan = DelayPlan {
        mode: DelayMode::PerDestination,
        minimum: None,
        destinations: vec![
            on(1, "twitch", 300),
            on(2, "youtube", 30),
            on(3, "kick", 60),
        ],
    };
    let after = plan.resolve();
    // Twitch keeps 300 s; YouTube drops to 30 s; Kick is new: it starts
    // at its target, which is no change.
    assert_eq!(
        after.changes_from(&before),
        [TargetChange {
            destination: id(2),
            from: delay(300),
            to: delay(30),
            large_drop: true,
        }]
    );
    plan.destinations[1].delay = delay(290);
    let small = plan.resolve().changes_from(&before);
    assert_eq!(small.len(), 1);
    assert!(!small[0].large_drop);
    // Raising is never a large drop.
    let raised = DelayPlan {
        mode: DelayMode::Global(delay(600)),
        minimum: None,
        destinations: vec![on(1, "twitch", 0), on(2, "youtube", 0)],
    }
    .resolve()
    .changes_from(&before);
    assert_eq!(raised.len(), 2);
    assert!(raised.iter().all(|change| !change.large_drop));
}

fn global(seconds: u32) -> ResolvedPlan {
    DelayPlan {
        mode: DelayMode::Global(delay(seconds)),
        minimum: None,
        destinations: vec![on(1, "twitch", 0), on(2, "youtube", 0), on(3, "custom", 0)],
    }
    .resolve()
}

#[test]
fn a_synchronized_change_reaches_every_controller_or_none() {
    let mailboxes = [
        (id(1), DelayMailbox::new(true)),
        (id(2), DelayMailbox::new(true)),
        (id(3), DelayMailbox::new(false)),
    ];
    let find = |destination: DestinationId| {
        mailboxes
            .iter()
            .find(|(id, _)| *id == destination)
            .map(|(_, mailbox)| mailbox)
    };
    let pending = || {
        mailboxes
            .iter()
            .filter(|(_, mailbox)| mailbox.pending())
            .count()
    };

    // 0 -> 120 s: a raise, posted to all three at once.
    let raise = global(120).changes_from(&global(0));
    assert_eq!(post_changes(&raise, find, Lowering::Skip, false), Ok(3));
    assert_eq!(pending(), 3);

    // 300 -> 30 s: a large drop where two mailboxes ask for confirmation.
    let fresh = [
        (id(1), DelayMailbox::new(true)),
        (id(2), DelayMailbox::new(true)),
        (id(3), DelayMailbox::new(false)),
    ];
    let find = |destination: DestinationId| {
        fresh
            .iter()
            .find(|(id, _)| *id == destination)
            .map(|(_, mailbox)| mailbox)
    };
    let drop = global(30).changes_from(&global(300));
    let Err(PostChangesError::NeedsConfirmation(unconfirmed)) =
        post_changes(&drop, find, Lowering::Skip, false)
    else {
        panic!("a large drop is not posted unconfirmed");
    };
    let asked: Vec<DestinationId> = unconfirmed
        .iter()
        .map(|change| change.destination)
        .collect();
    assert_eq!(asked, [id(1), id(2)]);
    assert!(
        fresh.iter().all(|(_, mailbox)| !mailbox.pending()),
        "nothing was posted, not even where no confirmation is asked"
    );
    // Confirmed, it reaches every destination.
    assert_eq!(post_changes(&drop, find, Lowering::Gradual, true), Ok(3));
    assert!(fresh.iter().all(|(_, mailbox)| mailbox.pending()));

    // A destination without a controller: nothing is posted.
    let lonely = [(id(1), DelayMailbox::new(false))];
    let find = |destination: DestinationId| {
        lonely
            .iter()
            .find(|(id, _)| *id == destination)
            .map(|(_, mailbox)| mailbox)
    };
    assert_eq!(
        post_changes(&raise, find, Lowering::Skip, false),
        Err(PostChangesError::UnknownDestination(id(2)))
    );
    assert!(!lonely[0].1.pending());
}

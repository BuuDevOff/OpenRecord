use std::sync::mpsc::{sync_channel, Receiver};

use super::super::{Outbound, Roles};
use super::*;
use crate::protocol::media::samples_to_bytes;
use crate::protocol::PluginMessage;

fn open(roles: Roles) -> (PluginMedia, Receiver<Outbound>, u64) {
    let media = PluginMedia::default();
    let (sender, receiver) = sync_channel(64);
    let run = media.open(sender, roles);
    (media, receiver, run)
}

const SOUNDS: Roles = Roles {
    filters: false,
    places: false,
    draws: false,
    sets: false,
    counts: false,
    processes: false,
    receives: false,
    sounds: true,
    sets_again: false,
    plays: false,
    acts: false,
    reads_scenes: false,
};

/// 20 ms of mono at 8 kHz: 160 samples.
fn block(seq: u64, bytes: u32) -> PluginMessage {
    PluginMessage::SoundBlock {
        seq,
        sample_rate: 8_000,
        channels: 1,
        bytes,
    }
}

#[test]
fn sound_is_asked_for_ahead_and_taken_when_due() {
    let (media, sent, _) = open(SOUNDS);
    let first = media.want_sound(20).unwrap();
    let second = media.want_sound(20).unwrap();
    assert_eq!(
        sent.try_recv().unwrap().message,
        HostMessage::MakeSound { seq: first, ms: 20 }
    );
    assert!(media.waiting_since().is_some());
    assert_eq!(media.take_sound(first), Ok(None));

    // Not whole, too much, or not the oldest: refused before it is read.
    for wrong in [
        block(first, 4),
        block(first, 1_280),
        block(second, 640),
        block(99, 640),
    ] {
        assert!(media.payload_of(&wrong).is_err(), "{wrong:?}");
    }
    assert_eq!(media.payload_of(&block(first, 640)), Ok(640));
    let mut samples = vec![0.5; 160];
    samples[0] = f32::NAN;
    samples[1] = -1_000.0;
    media.deliver(&block(first, 640), samples_to_bytes(&samples));
    let sound = media.take_sound(first).unwrap().unwrap();
    assert_eq!((sound.sample_rate, sound.channels), (8_000, 1));
    assert_eq!(sound.samples[..3], [0.0, -LOUDEST, 0.5]);
    assert_eq!(media.take_sound(first), Err(MediaError::NotRunning));

    // A silent block has no samples.
    assert_eq!(media.payload_of(&block(second, 0)), Ok(0));
    media.deliver(&block(second, 0), Vec::new());
    let silent = media.take_sound(second).unwrap().unwrap();
    assert_eq!(silent.samples, [0.0; 0]);
    assert_eq!(media.waiting_since(), None);
}

#[test]
fn a_late_plugin_is_asked_for_no_more_and_its_blocks_do_not_pile_up() {
    let (media, _sent, run) = open(SOUNDS);
    let asked: Vec<u64> = (0..MAX_SOUNDS)
        .map(|_| media.want_sound(20).unwrap())
        .collect();
    assert_eq!(media.want_sound(20), Err(MediaError::Behind));
    // All of them, then more, given and never taken.
    for &seq in &asked {
        media.deliver(&block(seq, 0), Vec::new());
    }
    let next = media.want_sound(20).unwrap();
    media.deliver(&block(next, 0), Vec::new());
    assert_eq!(media.take_sound(asked[0]), Err(MediaError::NotRunning));
    assert!(media.take_sound(next).unwrap().is_some());

    // What was missed is remembered when its process ends; the blocks are
    // not.
    media.missed_sound();
    media.close(run);
    assert_eq!(media.missed_sounds(), 1);
    assert_eq!(media.take_sound(asked[1]), Err(MediaError::NotRunning));
    assert_eq!(media.want_sound(20), Err(MediaError::NotRunning));
}

#[test]
fn a_plugin_without_the_capability_is_asked_for_no_sound() {
    let (media, sent, _) = open(Roles::default());
    assert_eq!(media.want_sound(20), Err(MediaError::NotTaken));
    assert!(sent.try_recv().is_err());
    assert!(media.payload_of(&block(1, 0)).is_err());
}

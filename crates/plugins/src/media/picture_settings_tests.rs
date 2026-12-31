//! A source keeps its picture while its settings change (ADR-0468).

use std::sync::mpsc::{sync_channel, Receiver};

use openrecord_domain::ids::SourceId;

use super::super::{Outbound, Roles, Wire};
use super::*;

fn values(size: u32) -> BTreeMap<String, String> {
    [("size".to_owned(), size.to_string())].into()
}

fn place(view: u64, source: u64, copy: u32) -> PluginPlace {
    PluginPlace {
        view,
        collection: 1,
        source: SourceId::from_raw(source),
        copy,
    }
}

fn wire() -> (Wire, Receiver<Outbound>) {
    let (outbound, sent) = sync_channel(1_024);
    let wire = Wire {
        run: 1,
        outbound,
        roles: Roles {
            draws: true,
            sets: true,
            sets_again: true,
            ..Roles::default()
        },
        queued: std::sync::Arc::default(),
        streaming: false,
    };
    (wire, sent)
}

/// The sizes told, with the picture of each.
fn told(sent: &Receiver<Outbound>) -> Vec<(u32, u32)> {
    let sent = sent.try_iter().map(|out| out.message);
    sent.map(|message| match message {
        HostMessage::PictureSettings { picture, settings } => {
            (picture, settings["size"].parse().unwrap())
        }
        other => panic!("{other:?}"),
    })
    .collect()
}

const FRAME: Duration = Duration::from_millis(4);

#[test]
fn a_slider_moves_one_picture_and_is_told_thirty_times_a_second() {
    let (wire, sent) = wire();
    let mut pictures = Pictures::default();
    let start = Instant::now();
    let mut now = start;
    let first = pictures.of(place(1, 7, 0), &values(0), now);
    for size in 0..=250 {
        now += FRAME;
        // Another view of the source reads the change before.
        for (view, size) in [(1, size), (2, u32::saturating_sub(size, 1))] {
            assert_eq!(pictures.of(place(view, 7, 0), &values(size), now), first);
            pictures.tell(first, &wire, now).unwrap();
            assert!(pictures.wanted(first, now));
        }
        pictures.tidy(Some(&wire), now);
        assert_eq!(pictures.all.len(), 1);
    }
    // What was put off is told once its time comes.
    now += TELL_EVERY;
    pictures.of(place(1, 7, 0), &values(250), now);
    pictures.tell(first, &wire, now).unwrap();
    let told = told(&sent);
    assert!(
        (20..=32).contains(&told.len()),
        "{} in a second",
        told.len()
    );
    assert!(told.windows(2).all(|two| two[0].1 < two[1].1), "never back");
    assert_eq!(told.last(), Some(&(first, 250)), "the last one is told");
}

#[test]
fn two_sources_share_until_one_changes() {
    let mut pictures = Pictures::default();
    let now = Instant::now();
    let shared = pictures.of(place(1, 7, 0), &values(1), now);
    assert_eq!(pictures.of(place(1, 8, 0), &values(1), now), shared);
    let own = pictures.of(place(1, 8, 0), &values(2), now);
    assert_ne!(own, shared);
    assert_eq!(pictures.all[&shared].settings, values(1), "left as it was");
    assert_eq!(pictures.of(place(1, 7, 0), &values(1), now), shared);
    // From then on it has its own.
    assert_eq!(pictures.of(place(1, 8, 0), &values(1), now), own);
    assert_eq!(pictures.of(place(1, 8, 0), &values(3), now), own);
}

#[test]
fn the_program_of_studio_mode_keeps_what_is_on_air() {
    let mut pictures = Pictures::default();
    let now = Instant::now();
    let on_air = pictures.of(place(2, 7, 1), &values(1), now);
    assert_eq!(pictures.of(place(1, 7, 0), &values(1), now), on_air);
    let edited = pictures.of(place(1, 7, 0), &values(2), now);
    assert_ne!(edited, on_air);
    assert_eq!(pictures.of(place(2, 7, 1), &values(1), now), on_air);
    assert_eq!(pictures.all[&on_air].settings, values(1));
    // The transition takes the edits on air, in the picture already there.
    assert_eq!(pictures.of(place(2, 7, 1), &values(2), now), on_air);
    assert_eq!(pictures.all[&on_air].settings, values(2));
}

#[test]
fn a_view_that_is_alone_leads() {
    let mut pictures = Pictures::default();
    let now = Instant::now();
    let picture = pictures.of(place(1, 7, 0), &values(1), now);
    pictures.of(place(2, 7, 0), &values(2), now);
    assert_eq!(pictures.all[&picture].settings, values(1), "it follows");
    let later = now + LEADS + FRAME;
    assert_eq!(pictures.of(place(2, 7, 0), &values(2), later), picture);
    assert_eq!(pictures.all[&picture].settings, values(2));
}

#[test]
fn a_source_that_went_lets_its_picture_go() {
    let (wire, sent) = wire();
    let mut pictures = Pictures::default();
    let now = Instant::now();
    let picture = pictures.of(place(1, 7, 0), &values(1), now);
    pictures.tell(picture, &wire, now).unwrap();
    assert_eq!(told(&sent), [(picture, 1)]);
    pictures.tidy(Some(&wire), now + KEPT + FRAME);
    assert!(pictures.all.is_empty() && pictures.sources.is_empty());
    let end = sent.try_recv().unwrap().message;
    assert_eq!(end, HostMessage::EndPicture { picture });
}

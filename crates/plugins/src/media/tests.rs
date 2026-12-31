use std::sync::mpsc::{sync_channel, Receiver};
use std::thread;

use openrecord_application::ports::encoding::PacketFraming;

use super::filters::MAX_PLACES;
use super::*;
use crate::protocol::settings::OnAir;

const ALL: Roles = Roles {
    draws: true,
    sets: true,
    counts: true,
    processes: true,
    filters: true,
    places: true,
    receives: true,
    sounds: true,
    sets_again: false,
    plays: true,
    acts: true,
    reads_scenes: true,
};

const LONG: Duration = Duration::from_secs(30);

fn open(roles: Roles) -> (Arc<PluginMedia>, Receiver<Outbound>, u64) {
    let media = Arc::new(PluginMedia::default());
    let (sender, receiver) = sync_channel(256);
    let run = media.open(sender, roles);
    (media, receiver, run)
}

fn frame(seq: u64) -> PluginMessage {
    PluginMessage::VideoFrame {
        seq,
        width: 1,
        height: 1,
        bytes: 4,
    }
}

fn packet(bytes: usize) -> EncodedPacket {
    EncodedPacket {
        video_codec: None,
        framing: PacketFraming::AnnexB,
        data: vec![7; bytes].into(),
        pts: Timestamp::from_nanos(2_000_000),
        dts: Timestamp::from_nanos(1_000_000),
        is_keyframe: true,
    }
}

fn video() -> StreamVideo {
    StreamVideo {
        codec: "h264".into(),
        width: 2,
        height: 2,
        fps_num: 60,
        fps_den: 1,
        framing: "annex-b".into(),
        config: String::new(),
    }
}

#[test]
fn a_picture_is_asked_for_once_until_it_is_drawn() {
    let (media, sent, _) = open(ALL);
    media.want_picture(Duration::from_millis(3)).unwrap();
    media.want_picture(Duration::from_millis(4)).unwrap();
    assert_eq!(
        sent.try_recv().unwrap().message,
        HostMessage::DrawFrame {
            seq: 1,
            time_us: 3_000,
            picture: None
        }
    );
    assert!(sent.try_recv().is_err());
    assert!(media.waiting_since().is_some());

    // Not the picture asked for, or not of its size.
    assert!(media.payload_of(&frame(2)).is_err());
    let wrong = PluginMessage::VideoFrame {
        seq: 1,
        width: 2,
        height: 1,
        bytes: 4,
    };
    assert!(media.payload_of(&wrong).is_err());
    assert_eq!(media.payload_of(&frame(1)), Ok(4));
    media.deliver(&frame(1), vec![1, 2, 3, 4]);
    assert!(media.payload_of(&frame(1)).is_err(), "answered once");
    assert_eq!(media.waiting_since(), None);
    let (2, Shown::Picture(VideoFrame::Cpu { data, .. })) = media.shown() else {
        panic!("no picture");
    };
    assert_eq!(data[..], [1, 2, 3, 4]);

    // Nothing new keeps what is shown.
    media.want_picture(Duration::ZERO).unwrap();
    let none = PluginMessage::NoFrame { seq: 2 };
    assert_eq!(media.payload_of(&none), Ok(0));
    media.deliver(&none, Vec::new());
    assert_eq!(media.revision(), 2);
    assert_eq!(media.waiting_since(), None);
}

#[test]
fn a_text_is_shown_until_another_and_no_picture_is_asked_for_meanwhile() {
    let (media, sent, _) = open(ALL);
    media.show_text("Goal 3");
    let (2, Shown::Text(text)) = media.shown() else {
        panic!("no text");
    };
    assert_eq!(&*text, "Goal 3");
    media.want_picture(Duration::ZERO).unwrap();
    assert!(sent.try_recv().is_err());
    media.show_text("");
    assert!(matches!(media.shown(), (3, Shown::Nothing)));
}

#[test]
fn sound_comes_back_processed_or_stays_as_it_was() {
    let (media, sent, _) = open(ALL);
    let plugin = {
        let media = Arc::clone(&media);
        thread::spawn(move || {
            let block = sent.recv().unwrap();
            let HostMessage::ProcessAudio { seq, bytes, .. } = block.message else {
                panic!("{:?}", block.message);
            };
            let answer = PluginMessage::AudioBlock { seq, bytes };
            assert_eq!(media.payload_of(&answer), Ok(bytes));
            let halved: Vec<f32> = samples_from_bytes(block.payload())
                .iter()
                .map(|sample| sample / 2.0)
                .collect();
            media.deliver(&answer, samples_to_bytes(&halved));
            sent
        })
    };
    let mut samples = [1.0, -0.5, 0.25, 0.0];
    assert_eq!(
        media.process_audio(0, 48_000, 2, &mut samples, LONG),
        Ok(())
    );
    assert_eq!(samples, [0.5, -0.25, 0.125, 0.0]);

    // No answer in time: bypassed. A late one is not taken for the next.
    let sent = plugin.join().unwrap();
    let before = samples;
    assert_eq!(
        media.process_audio(0, 48_000, 2, &mut samples, Duration::ZERO),
        Err(MediaError::Behind)
    );
    assert_eq!(samples, before);
    let late = PluginMessage::AudioBlock { seq: 2, bytes: 16 };
    assert_eq!(media.payload_of(&late), Ok(16));
    media.deliver(&late, samples_to_bytes(&[9.0; 4]));
    assert_eq!(
        media.process_audio(0, 48_000, 2, &mut samples, Duration::ZERO),
        Err(MediaError::Behind)
    );
    assert_eq!(samples, before);
    drop(sent);

    assert_eq!(
        media.process_audio(0, 48_000, 2, &mut [0.0; 3], LONG),
        Err(MediaError::Invalid),
        "half a stereo sample"
    );
}

#[test]
fn each_set_of_settings_has_a_picture_of_its_own() {
    let (media, sent, run) = open(ALL);
    let values = |platform: &str| [("platform".to_owned(), platform.to_owned())].into();
    let (one, other) = (
        media.picture(&values("twitch")),
        media.picture(&values("kick")),
    );
    assert_ne!(one, other);
    assert_eq!(media.picture(&values("twitch")), one, "the same settings");
    assert_eq!(media.picture(&BTreeMap::new()), 0);
    media.want_picture_in(one, Duration::ZERO).unwrap();
    media.want_picture_in(other, Duration::ZERO).unwrap();
    let told: Vec<HostMessage> = sent.try_iter().map(|out| out.message).collect();
    let settings = |picture, platform| HostMessage::PictureSettings {
        picture,
        settings: values(platform),
    };
    assert_eq!(
        told[..2],
        [settings(one, "twitch"), settings(other, "kick")]
    );
    let HostMessage::DrawFrame {
        seq,
        picture: Some(drawn),
        ..
    } = told[3]
    else {
        panic!("{told:?}");
    };
    assert_eq!(drawn, other);
    let answer = PluginMessage::VideoFrame {
        seq,
        width: 1,
        height: 1,
        bytes: 4,
    };
    assert_eq!(media.payload_of(&answer), Ok(4));
    let before = media.shown_in(one).0;
    media.deliver(&answer, vec![1, 2, 3, 4]);
    assert!(matches!(media.shown_in(other).1, Shown::Picture(_)));
    assert!(matches!(media.shown_in(one).1, Shown::Nothing));
    assert_eq!(media.shown_in(one).0, before, "the other did not change");

    // Another process is told again what is shown.
    media.close(run);
    let (sender, again) = sync_channel(256);
    media.open(sender, ALL);
    let told: Vec<HostMessage> = again.try_iter().map(|out| out.message).collect();
    assert_eq!(told, [settings(one, "twitch"), settings(other, "kick")]);
}

#[test]
fn a_plugin_built_before_settings_shows_one_picture_and_hears_of_no_viewer() {
    let (media, sent, _) = open(Roles {
        sets: false,
        counts: false,
        ..ALL
    });
    let values = [("platform".to_owned(), "twitch".to_owned())].into();
    let picture = media.picture(&values);
    media.want_picture_in(picture, Duration::ZERO).unwrap();
    media.tell_viewers(&[Audience {
        platform: "twitch".into(),
        state: OnAir::Live,
        viewers: Some(3),
    }]);
    let told: Vec<HostMessage> = sent.try_iter().map(|out| out.message).collect();
    assert!(
        matches!(told[..], [HostMessage::DrawFrame { picture: None, .. }]),
        "{told:?}"
    );
}

#[test]
fn two_places_that_wait_at_once_each_get_their_own_sound() {
    let (media, sent, _) = open(ALL);
    let waiting = [3_u16, 4].map(|place| {
        let media = Arc::clone(&media);
        thread::spawn(move || {
            let mut samples = [f32::from(place)];
            let done = media.process_audio(place.into(), 48_000, 1, &mut samples, LONG);
            (done, samples)
        })
    });
    // Both asked before the first answer, given in order.
    let asked: Vec<_> = (0..2).map(|_| sent.recv().unwrap()).collect();
    for block in &asked {
        let HostMessage::ProcessAudio {
            seq,
            bytes,
            instance: Some(place),
            ..
        } = block.message
        else {
            panic!("{:?}", block.message);
        };
        let level = f32::from(u16::try_from(place).unwrap());
        assert_eq!(samples_from_bytes(block.payload()), [level]);
        let answer = PluginMessage::AudioBlock { seq, bytes };
        assert_eq!(media.payload_of(&answer), Ok(bytes));
        media.deliver(&answer, samples_to_bytes(&[level * 10.0]));
    }
    let done = waiting.map(|thread| thread.join().unwrap());
    assert_eq!(done, [(Ok(()), [30.0]), (Ok(()), [40.0])]);
    media.end_audio(3);
    let end = sent.recv().unwrap().message;
    assert_eq!(end, HostMessage::EndAudio { instance: 3 });
}

#[test]
fn a_plugin_built_before_places_is_not_told_of_them() {
    let (media, sent, _) = open(Roles {
        places: false,
        ..ALL
    });
    let refused = media.process_audio(7, 48_000, 1, &mut [0.0], Duration::ZERO);
    assert_eq!(refused, Err(MediaError::Behind));
    media.end_audio(7);
    let told: Vec<_> = sent.try_iter().map(|outbound| outbound.message).collect();
    assert!(
        matches!(told[..], [HostMessage::ProcessAudio { instance: None, .. }]),
        "{told:?}"
    );
}

#[test]
fn a_plugin_that_never_answers_is_sent_a_few_blocks_only() {
    let (media, sent, _) = open(ALL);
    let mut block = [0.0; 2];
    for _ in 0..MAX_BLOCKS + 3 {
        assert_eq!(
            media.process_audio(0, 48_000, 2, &mut block, Duration::ZERO),
            Err(MediaError::Behind)
        );
    }
    assert_eq!(sent.try_iter().count(), MAX_BLOCKS);
}

#[test]
fn who_waits_for_sound_is_told_that_the_plugin_stopped() {
    let (media, sent, run) = open(ALL);
    let stopped = {
        let media = Arc::clone(&media);
        thread::spawn(move || {
            sent.recv().unwrap();
            media.close(run);
        })
    };
    assert_eq!(
        media.process_audio(0, 48_000, 1, &mut [1.0], LONG),
        Err(MediaError::NotRunning)
    );
    stopped.join().unwrap();
}

#[test]
fn a_stream_is_started_before_its_packets_and_bounded() {
    let (media, sent, _) = open(ALL);
    assert_eq!(
        media.send_packet(packet(1), None),
        Err(MediaError::NotRunning)
    );
    media.start_stream(video(), Vec::new()).unwrap();
    media.send_packet(packet(3), Some(1)).unwrap();
    assert!(matches!(
        sent.recv().unwrap().message,
        HostMessage::StreamStart { .. }
    ));
    let first = sent.recv().unwrap();
    assert_eq!(first.payload(), [7, 7, 7]);
    assert_eq!(
        first.message,
        HostMessage::Packet {
            audio_track: Some(1),
            pts_us: 2_000,
            dts_us: 1_000,
            keyframe: true,
            bytes: 3
        }
    );
    drop(first);

    // Two packets of 8 MiB may wait, a third may not until one is sent.
    let large = MAX_PACKET_BYTES as usize;
    media.send_packet(packet(large), None).unwrap();
    media.send_packet(packet(large), None).unwrap();
    assert_eq!(media.send_packet(packet(1), None), Err(MediaError::Behind));
    drop(sent.recv().unwrap());
    media.send_packet(packet(1), None).unwrap();
    assert_eq!(
        media.send_packet(packet(large + 1), None),
        Err(MediaError::Invalid)
    );
    media.end_stream();
    media.end_stream();
    let rest: Vec<HostMessage> = sent.try_iter().map(|outbound| outbound.message).collect();
    assert_eq!(rest.len(), 3, "the second end says nothing");
    assert_eq!(rest[2], HostMessage::StreamEnd {});
}

#[test]
fn a_plugin_takes_only_the_media_it_was_granted() {
    let (media, sent, _) = open(Roles::default());
    let untaken = Err(MediaError::NotTaken);
    assert_eq!(media.want_picture(Duration::ZERO), untaken);
    assert_eq!(
        media.process_audio(0, 48_000, 1, &mut [0.0], Duration::ZERO),
        untaken
    );
    assert_eq!(media.start_stream(video(), Vec::new()), untaken);
    assert!(sent.try_recv().is_err());
}

#[test]
fn a_process_ending_late_does_not_close_the_next_one() {
    let (media, _sent, first) = open(ALL);
    media.want_picture(Duration::ZERO).unwrap();
    let (sender, _receiver) = sync_channel(4);
    let second = media.open(sender, ALL);
    // The answer to the first process's request is nobody's.
    assert!(media.payload_of(&frame(1)).is_err());
    media.deliver(&frame(1), vec![0; 4]);
    assert!(matches!(media.shown(), (_, Shown::Nothing)));
    let revision = media.revision();
    media.close(first);
    assert!(media.is_running());
    assert_eq!(media.revision(), revision);
    media.close(second);
    assert!(!media.is_running());
    assert_eq!(media.revision(), revision + 1, "it no longer runs");
}

#[test]
fn what_did_not_fit_in_the_queue_is_told_before_it_is_needed() {
    let media = PluginMedia::default();
    let (sender, sent) = sync_channel(1);
    media.open(sender, ALL);
    media.want_picture(Duration::ZERO).unwrap();
    // The queue is full.
    let settings: BTreeMap<_, _> = [("platform".to_owned(), "twitch".to_owned())].into();
    let picture = media.picture(&settings);
    let platforms = vec![Audience {
        platform: "twitch".into(),
        state: OnAir::Offline,
        viewers: None,
    }];
    media.tell_viewers(&platforms);
    assert_eq!(
        media.want_picture_in(picture, Duration::ZERO),
        Err(MediaError::Behind)
    );
    let next = || sent.try_recv().map(|outbound| outbound.message);
    assert!(matches!(next(), Ok(HostMessage::DrawFrame { .. })));

    media.tell_viewers(&platforms);
    assert_eq!(
        next(),
        Ok(HostMessage::Viewers {
            platforms: platforms.clone()
        })
    );
    media.tell_viewers(&platforms);
    assert!(next().is_err(), "told once");

    // Only the settings fit, then the question.
    let asked = media.want_picture_in(picture, Duration::ZERO);
    assert_eq!(asked, Err(MediaError::Behind));
    assert_eq!(
        next(),
        Ok(HostMessage::PictureSettings { picture, settings })
    );
    media.want_picture_in(picture, Duration::ZERO).unwrap();
    let Ok(HostMessage::DrawFrame { picture: drawn, .. }) = next() else {
        panic!("not asked for");
    };
    assert_eq!(drawn, Some(picture));
}

#[test]
fn a_picture_whose_end_could_not_be_told_is_ended_later() {
    let media = PluginMedia::default();
    let (sender, sent) = sync_channel(1);
    media.open(sender, ALL);
    let picture = media.picture(&[("n".to_owned(), "1".to_owned())].into());
    let later = Instant::now() + Duration::from_secs(11);
    media.tidy(later);
    sent.try_recv().unwrap();
    assert!(sent.try_recv().is_err());
    media.tidy(later);
    let ended = sent.try_recv().unwrap().message;
    assert_eq!(ended, HostMessage::EndPicture { picture });
    // Its number is not drawn again.
    media.want_picture_in(picture, Duration::ZERO).unwrap();
    assert!(sent.try_recv().is_err());
}

/// Hand over a picture of 2 x 1 of `place` on a thread of its own.
fn filter(
    media: &Arc<PluginMedia>,
    place: u32,
    patience: Duration,
) -> thread::JoinHandle<Result<Vec<u8>, MediaError>> {
    let media = Arc::clone(media);
    let time = Duration::from_micros(7);
    thread::spawn(move || media.filter_picture(place, (2, 1), vec![9; 8], time, patience))
}

#[test]
fn a_picture_comes_back_filtered_to_the_place_that_gave_it() {
    let (media, sent, _) = open(ALL);
    let first = filter(&media, 3, LONG);
    let handed = sent.recv().unwrap();
    let asked = HostMessage::FilterFrame {
        seq: 1,
        instance: 3,
        time_us: 7,
        width: 2,
        height: 1,
        bytes: 8,
    };
    assert_eq!(handed.message, asked);
    assert_eq!(handed.payload(), [9; 8]);
    assert!(media.waiting_since().is_some());

    // The same place waits for its answer, another one does not.
    let again = media.filter_picture(3, (2, 1), vec![9; 8], Duration::ZERO, LONG);
    assert_eq!(again, Err(MediaError::Behind));
    let second = filter(&media, 4, LONG);
    sent.recv().unwrap();

    // Of another size, or not asked for: nothing of it is read.
    for (seq, bytes) in [(1, 4), (3, 8)] {
        let wrong = PluginMessage::FilteredFrame { seq, bytes };
        assert!(media.payload_of(&wrong).is_err());
    }
    for (seq, value) in [(2, 20), (1, 10)] {
        let answer = PluginMessage::FilteredFrame { seq, bytes: 8 };
        assert_eq!(media.payload_of(&answer), Ok(8));
        media.deliver(&answer, vec![value; 8]);
        assert!(media.payload_of(&answer).is_err(), "answered once");
    }
    assert_eq!(first.join().unwrap(), Ok(vec![10; 8]));
    assert_eq!(second.join().unwrap(), Ok(vec![20; 8]));
    assert_eq!(media.waiting_since(), None);
}

#[test]
fn a_late_answer_is_dropped_and_the_place_filters_again() {
    let (media, sent, _) = open(ALL);
    let late = media.filter_picture(1, (2, 1), vec![9; 8], Duration::ZERO, Duration::ZERO);
    assert_eq!(late, Err(MediaError::Behind));
    let answer = PluginMessage::FilteredFrame { seq: 1, bytes: 8 };
    assert_eq!(media.payload_of(&answer), Ok(8));
    media.deliver(&answer, vec![1; 8]);
    sent.recv().unwrap();
    let next = filter(&media, 1, LONG);
    sent.recv().unwrap();
    let answer = PluginMessage::FilteredFrame { seq: 2, bytes: 8 };
    media.deliver(&answer, vec![2; 8]);
    assert_eq!(next.join().unwrap(), Ok(vec![2; 8]));
}

#[test]
fn a_filter_that_stops_or_may_not_filter_gives_nothing() {
    let (media, sent, run) = open(ALL);
    assert_eq!(media.filtering(), Some(run));
    let waiting = filter(&media, 1, LONG);
    sent.recv().unwrap();
    media.close(run);
    assert_eq!(waiting.join().unwrap(), Err(MediaError::NotRunning));
    assert_eq!(media.filtering(), None);

    let (media, _sent, _) = open(Roles {
        filters: false,
        ..ALL
    });
    assert_eq!(media.filtering(), None);
    let hand = |(width, height): (u32, u32), bytes: usize| {
        media.filter_picture(1, (width, height), vec![0; bytes], Duration::ZERO, LONG)
    };
    assert_eq!(hand((1, 1), 4), Err(MediaError::NotTaken));
    assert_eq!(hand((1, 1), 5), Err(MediaError::Invalid));
    // Larger than a filter is given.
    assert_eq!(hand((1921, 1), 1921 * 4), Err(MediaError::Invalid));
    assert_eq!(
        hand((1081, 1081), 1081 * 1081 * 4),
        Err(MediaError::Invalid)
    );
}

#[test]
fn a_plugin_has_only_so_many_pictures_on_their_way() {
    let (media, _sent, _) = open(ALL);
    let hand =
        |place| media.filter_picture(place, (2, 1), vec![9; 8], Duration::ZERO, Duration::ZERO);
    let most = u32::try_from(MAX_PLACES).unwrap();
    for place in 0..=most {
        assert_eq!(hand(place), Err(MediaError::Behind));
    }
    // The last one was not even sent.
    let sent = u64::from(most);
    let answer = |seq| PluginMessage::FilteredFrame { seq, bytes: 8 };
    assert!(media.payload_of(&answer(sent)).is_ok());
    assert!(media.payload_of(&answer(sent + 1)).is_err());
}

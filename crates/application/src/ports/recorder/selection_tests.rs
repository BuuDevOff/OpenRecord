use openrecord_domain::audio_routing::validate::validate;
use openrecord_domain::audio_routing::{default_document, BusId};
use openrecord_domain::canvas::CanvasSetup;

use super::*;
use crate::ports::encoding::BackendId;
use crate::ports::muxing::Container;

fn track(raw: u64) -> AudioTrackId {
    AudioTrackId::from_raw(raw)
}

/// The identifiers of the default routing's recorded tracks, in order.
fn recorded_ids(document: &RoutingDocument) -> Vec<AudioTrackId> {
    document
        .routes
        .recording
        .iter()
        .map(|route| route.track)
        .collect()
}

#[test]
fn each_canvas_choice_has_a_stored_name_and_its_modes() {
    for choice in RecordedCanvases::ALL {
        assert_eq!(RecordedCanvases::from_name(choice.as_str()), Some(choice));
    }
    assert_eq!(RecordedCanvases::from_name("square"), None);
    assert_eq!(RecordedCanvases::from_name("PC"), None);
    assert_eq!(RecordedCanvases::default(), RecordedCanvases::Pc);
    assert_eq!(
        RecordedCanvases::Both.modes(),
        [CanvasMode::Pc, CanvasMode::Mobile]
    );
}

#[test]
fn a_track_choice_is_sorted_once_and_bounded() {
    let chosen = RecordedTracks::only([track(5), track(2), track(5)]);
    assert_eq!(chosen, RecordedTracks::Only(vec![track(2), track(5)]));
    assert!(chosen.is_valid());
    assert!(chosen.keeps(track(2)) && chosen.keeps(track(5)));
    assert!(!chosen.keeps(track(3)));
    assert!(RecordedTracks::All.keeps(track(3)));
    assert!(RecordedTracks::only([]).is_valid());

    assert!(!RecordedTracks::Only(vec![track(5), track(2)]).is_valid());
    assert!(!RecordedTracks::Only(vec![track(2), track(2)]).is_valid());
    let too_many = (0..=MAX_TRACKS as u64).map(track);
    assert!(!RecordedTracks::only(too_many).is_valid());
    let enough = (0..MAX_TRACKS as u64).map(track);
    assert!(RecordingSelection {
        canvases: RecordedCanvases::Both,
        tracks: RecordedTracks::only(enough),
    }
    .is_valid());
}

#[test]
fn the_standard_set_records_each_canvas_by_its_name() {
    let set = CanvasSet::standard();
    let names = |choice| {
        recorded_canvases(&set, choice)
            .unwrap()
            .into_iter()
            .map(|canvas| (canvas.name, canvas.mode))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        names(RecordedCanvases::Pc),
        [("PC".to_owned(), CanvasMode::Pc)]
    );
    assert_eq!(
        names(RecordedCanvases::Mobile),
        [("Mobile".to_owned(), CanvasMode::Mobile)]
    );
    assert_eq!(
        names(RecordedCanvases::Both),
        [
            ("PC".to_owned(), CanvasMode::Pc),
            ("Mobile".to_owned(), CanvasMode::Mobile)
        ]
    );
    assert_eq!(
        default_canvases(&set),
        recorded_canvases(&set, RecordedCanvases::Pc).unwrap()
    );
}

#[test]
fn a_canvas_that_is_off_is_never_replaced_by_another() {
    let mut pc_only = CanvasSet::standard();
    pc_only.apply_setup(CanvasSetup::PcOnly).unwrap();
    for choice in [RecordedCanvases::Mobile, RecordedCanvases::Both] {
        let problem = recorded_canvases(&pc_only, choice).unwrap_err();
        assert_eq!(problem, SelectionProblem::CanvasOff(CanvasMode::Mobile));
        let sentence = problem.to_string();
        println!("{choice:?}: {sentence}");
        assert!(sentence.contains("No Mobile canvas is on"), "{sentence}");
        assert!(sentence.contains("Settings > Video"), "{sentence}");
    }

    let mut mobile_only = CanvasSet::standard();
    mobile_only.apply_setup(CanvasSetup::MobileOnly).unwrap();
    assert_eq!(
        recorded_canvases(&mobile_only, RecordedCanvases::Pc).unwrap_err(),
        SelectionProblem::CanvasOff(CanvasMode::Pc)
    );
    // Nothing chosen: the launcher's own picture, unnamed, as before.
    assert_eq!(default_canvases(&mobile_only), []);
}

#[test]
fn a_renamed_canvas_names_the_file_with_its_new_name() {
    let mut set = CanvasSet::standard();
    let mobile = set.canvases()[1].id();
    set.rename(mobile, "Vertical").unwrap();
    let recorded = recorded_canvases(&set, RecordedCanvases::Both).unwrap();
    assert_eq!(recorded[1].id, mobile);
    assert_eq!(recorded[1].name, "Vertical");
}

#[test]
fn kept_positions_follow_the_file_order_and_leave_buses_out_of_a_choice() {
    let taps = [
        TapId::Track(track(1)),
        TapId::Track(track(2)),
        TapId::Bus(BusId::from_raw(9)),
        TapId::Track(track(4)),
    ];
    assert_eq!(RecordedTracks::All.kept_positions(&taps), [0, 1, 2, 3]);
    assert_eq!(
        RecordedTracks::only([track(4), track(1)]).kept_positions(&taps),
        [0, 3]
    );
    assert_eq!(
        RecordedTracks::only([]).kept_positions(&taps),
        Vec::<usize>::new()
    );
}

#[test]
fn a_filtered_plan_keeps_the_chosen_tracks_and_a_default() {
    let document = default_document();
    let routing = validate(&document).unwrap();
    let ids = recorded_ids(&document);
    assert!(ids.len() >= 3, "the default routing records several tracks");
    let full = AudioRecordingPlan::from_routing(&routing, BackendId::new("fake")).unwrap();
    assert!(full.tracks[0].default);

    let mut all = full.clone();
    RecordedTracks::All.filter_plan(&mut all);
    assert_eq!(all.tracks.len(), full.tracks.len());

    // The default track (the first) is left out: the first kept takes it.
    let mut chosen = full.clone();
    RecordedTracks::only([ids[2], ids[1]]).filter_plan(&mut chosen);
    let taps: Vec<TapId> = chosen.tracks.iter().map(|track| track.tap).collect();
    assert_eq!(taps, [TapId::Track(ids[1]), TapId::Track(ids[2])]);
    assert_eq!(
        chosen
            .tracks
            .iter()
            .map(|track| track.default)
            .collect::<Vec<_>>(),
        [true, false]
    );

    // A kept default stays the only default.
    let mut with_default = full.clone();
    RecordedTracks::only([ids[0], ids[2]]).filter_plan(&mut with_default);
    assert_eq!(
        with_default
            .tracks
            .iter()
            .map(|track| track.default)
            .collect::<Vec<_>>(),
        [true, false]
    );

    // A track the routing no longer records is simply absent.
    let mut stale = full;
    RecordedTracks::only([track(9_999)]).filter_plan(&mut stale);
    assert!(stale.tracks.is_empty());
}

#[test]
fn the_container_is_checked_against_the_chosen_tracks_only() {
    let document = default_document();
    let ids = recorded_ids(&document);
    assert_eq!(
        kept_codecs(&document, &RecordedTracks::All).len(),
        ids.len()
    );
    assert_eq!(
        kept_codecs(&document, &RecordedTracks::only([ids[1]])),
        [AudioCodec::Aac]
    );
    for container in [
        RecordingContainer::FragmentedMp4,
        RecordingContainer::Matroska,
    ] {
        assert!(check_tracks(container, &document, &RecordedTracks::All).is_ok());
    }
    // WebM takes Opus and Vorbis only: the AAC tracks are refused, and
    // no track at all records a WebM file without sound.
    let problem =
        check_tracks(RecordingContainer::WebM, &document, &RecordedTracks::All).unwrap_err();
    let SelectionProblem::Container(refused) = problem else {
        panic!("{problem:?}");
    };
    assert_eq!(refused.container, Container::WebM);
    assert_eq!(refused.codec, Codec::Audio(AudioCodec::Aac));
    let sentence = problem.to_string();
    println!("{sentence}");
    assert!(
        sentence.starts_with("WebM does not take AAC sound"),
        "{sentence}"
    );
    assert!(sentence.contains("MP4 or MKV"), "{sentence}");
    assert!(check_tracks(
        RecordingContainer::WebM,
        &document,
        &RecordedTracks::only([])
    )
    .is_ok());
}

#[test]
fn opus_tracks_record_in_every_format_but_mov() {
    use openrecord_domain::audio_routing::AudioCodecChoice;
    let mut document = default_document();
    let ids = recorded_ids(&document);
    for (index, id) in ids.iter().enumerate() {
        let layout = document.track(*id).unwrap().layout;
        let route = &mut document.routes.recording[index];
        route.encoding = route.encoding.with_codec(AudioCodecChoice::Opus, layout);
    }
    for container in RecordingContainer::ALL {
        let checked = check_tracks(container, &document, &RecordedTracks::All);
        if container != RecordingContainer::Mov {
            assert_eq!(checked, Ok(()), "{container}");
            continue;
        }
        assert_eq!(
            checked.unwrap_err().to_string(),
            "MOV does not take Opus sound: choose MP4, MKV or WebM, another codec in \
             Settings > Audio, or no track."
        );
    }
}

#[test]
fn every_format_a_refusal_offers_takes_the_codec() {
    for codec in [
        AudioCodec::Aac,
        AudioCodec::Opus,
        AudioCodec::Flac,
        AudioCodec::Pcm,
    ] {
        let offered = formats_for(Codec::Audio(codec));
        for container in RecordingContainer::ALL {
            // MOV takes AAC too; MP4 and MKV are what is offered first.
            if offered.contains(container.short_name()) {
                let fit = crate::ports::muxing::audio_fit(container.container(), codec);
                assert!(fit.is_written(), "{codec:?} in {container}");
            }
        }
    }
}

#[test]
fn lossless_tracks_record_in_matroska_only_and_are_refused_by_name_elsewhere() {
    use openrecord_domain::audio_routing::{AudioCodecChoice, TrackEncoding};
    let mut document = default_document();
    let ids = recorded_ids(&document);
    for (index, codec) in [AudioCodecChoice::Flac24, AudioCodecChoice::PcmF32]
        .into_iter()
        .enumerate()
    {
        let layout = document.track(ids[index]).unwrap().layout;
        document.routes.recording[index].encoding = TrackEncoding {
            codec,
            bitrate_kbps: codec.default_bitrate_kbps(layout).unwrap(),
        };
    }
    assert_eq!(
        kept_codecs(&document, &RecordedTracks::only([ids[0], ids[1]])),
        [AudioCodec::Flac, AudioCodec::Pcm]
    );
    assert!(check_tracks(
        RecordingContainer::Matroska,
        &document,
        &RecordedTracks::All
    )
    .is_ok());
    for (container, codec, start) in [
        (
            RecordingContainer::FragmentedMp4,
            AudioCodec::Flac,
            "MP4 does not take FLAC sound",
        ),
        (
            RecordingContainer::WebM,
            AudioCodec::Flac,
            "WebM does not take FLAC sound",
        ),
    ] {
        let problem = check_tracks(container, &document, &RecordedTracks::All).unwrap_err();
        let SelectionProblem::Container(refused) = &problem else {
            panic!("{problem:?}");
        };
        assert_eq!(refused.codec, Codec::Audio(codec));
        let sentence = problem.to_string();
        println!("{sentence}");
        assert!(sentence.starts_with(start), "{sentence}");
        assert!(sentence.contains("MKV"), "{sentence}");
    }
    // Only the PCM track kept: MP4 names PCM.
    let problem = check_tracks(
        RecordingContainer::FragmentedMp4,
        &document,
        &RecordedTracks::only([ids[1]]),
    )
    .unwrap_err();
    assert!(
        problem
            .to_string()
            .starts_with("MP4 does not take PCM sound"),
        "{problem}"
    );
}

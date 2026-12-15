//! Walker tests: hand-built files for the layouts the writer does not
//! produce today (several tracks, legacy and explicit base offsets,
//! defaults, `largesize`, `mfra`), then real files from the writer, cut
//! and damaged everywhere.

use std::io::Cursor;
use std::time::Duration;

use super::*;
use crate::bmff::tests::{bx, full};
use crate::testing::record;

fn words(values: &[u32]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_be_bytes())
        .collect()
}

fn walk_bytes_with(data: &[u8], limits: &WalkLimits) -> WalkOutcome {
    walk(&mut Cursor::new(data), data.len() as u64, limits, Keep::All).unwrap()
}

fn walk_bytes(data: &[u8]) -> WalkOutcome {
    walk_bytes_with(data, &WalkLimits::default())
}

fn walked(data: &[u8]) -> Walk {
    match walk_bytes(data) {
        WalkOutcome::Walked(walk) => walk,
        WalkOutcome::Header(failure) => panic!("header failure {failure:?}"),
    }
}

// ---------------------------------------------------------------------------
// Hand-built files
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
struct Spec {
    id: u32,
    handler: [u8; 4],
    codec: [u8; 4],
    timescale: u32,
    trex_duration: u32,
    trex_size: u32,
}

const VIDEO: Spec = Spec {
    id: 1,
    handler: *b"vide",
    codec: *b"av01",
    timescale: 30,
    trex_duration: 0,
    trex_size: 0,
};

const OPUS: Spec = Spec {
    id: 2,
    handler: *b"soun",
    codec: *b"Opus",
    timescale: 48_000,
    trex_duration: 960,
    trex_size: 4,
};

const AAC: Spec = Spec {
    id: 3,
    handler: *b"soun",
    codec: *b"mp4a",
    timescale: 48_000,
    trex_duration: 1_024,
    trex_size: 0,
};

fn ftyp() -> Vec<u8> {
    bx(*b"ftyp", b"iso6\0\0\0\0iso6mp41")
}

fn stbl(spec: &Spec, stsz_count: u32, stco_count: u32) -> Vec<u8> {
    let stsd = full(
        *b"stsd",
        0,
        0,
        &[words(&[1]), bx(spec.codec, &[0; 8])].concat(),
    );
    bx(
        *b"stbl",
        &[
            stsd,
            full(*b"stts", 0, 0, &words(&[0])),
            full(*b"stsc", 0, 0, &words(&[0])),
            full(*b"stsz", 0, 0, &words(&[0, stsz_count])),
            full(*b"stco", 0, 0, &words(&[stco_count])),
        ]
        .concat(),
    )
}

fn trak_with(spec: &Spec, stbl: &[u8]) -> Vec<u8> {
    let tkhd = full(
        *b"tkhd",
        0,
        3,
        &[words(&[0, 0, spec.id, 0, 0]), vec![0; 60]].concat(),
    );
    let mdhd = full(
        *b"mdhd",
        0,
        0,
        &words(&[0, 0, spec.timescale, 0, 0x55C4_0000]),
    );
    let hdlr = full(
        *b"hdlr",
        0,
        0,
        &[
            vec![0; 4],
            spec.handler.to_vec(),
            vec![0; 12],
            b"x\0".to_vec(),
        ]
        .concat(),
    );
    let minf = bx(*b"minf", stbl);
    bx(
        *b"trak",
        &[tkhd, bx(*b"mdia", &[mdhd, hdlr, minf].concat())].concat(),
    )
}

fn trak(spec: &Spec) -> Vec<u8> {
    trak_with(spec, &stbl(spec, 0, 0))
}

fn trex(spec: &Spec) -> Vec<u8> {
    full(
        *b"trex",
        0,
        0,
        &words(&[spec.id, 1, spec.trex_duration, spec.trex_size, 0]),
    )
}

fn moov(traks: &[Vec<u8>], trexes: Option<&[Vec<u8>]>) -> Vec<u8> {
    let mut body = full(*b"mvhd", 0, 0, &[0; 96]);
    for trak in traks {
        body.extend(trak);
    }
    if let Some(trexes) = trexes {
        body.extend(bx(*b"mvex", &trexes.concat()));
    }
    bx(*b"moov", &body)
}

fn init(specs: &[Spec]) -> Vec<u8> {
    let traks: Vec<_> = specs.iter().map(trak).collect();
    let trexes: Vec<_> = specs.iter().map(trex).collect();
    [ftyp(), moov(&traks, Some(&trexes))].concat()
}

#[derive(Debug, Clone, Default)]
struct Trun {
    version: u8,
    extra_flags: u32,
    data_offset: Option<i32>,
    /// Sample count when neither durations nor sizes are listed.
    count: u32,
    durations: Option<Vec<u32>>,
    sizes: Option<Vec<u32>>,
}

impl Trun {
    fn samples(samples: &[(u32, u32)], data_offset: Option<i32>) -> Self {
        Self {
            data_offset,
            durations: Some(samples.iter().map(|sample| sample.0).collect()),
            sizes: Some(samples.iter().map(|sample| sample.1).collect()),
            ..Self::default()
        }
    }

    fn bytes(&self) -> Vec<u8> {
        let mut flags = self.extra_flags;
        let count = match (&self.durations, &self.sizes) {
            (Some(list), _) | (None, Some(list)) => u32::try_from(list.len()).unwrap(),
            (None, None) => self.count,
        };
        let mut body = words(&[count]);
        if let Some(offset) = self.data_offset {
            flags |= 0x001;
            body.extend(offset.to_be_bytes());
        }
        if self.durations.is_some() {
            flags |= 0x100;
        }
        if self.sizes.is_some() {
            flags |= 0x200;
        }
        for index in 0..count as usize {
            if let Some(durations) = &self.durations {
                body.extend(durations[index].to_be_bytes());
            }
            if let Some(sizes) = &self.sizes {
                body.extend(sizes[index].to_be_bytes());
            }
        }
        full(*b"trun", self.version, flags, &body)
    }
}

#[derive(Debug, Clone, Default)]
struct Traf {
    track: u32,
    flags: u32,
    base_data_offset: Option<u64>,
    default_duration: Option<u32>,
    default_size: Option<u32>,
    tfdt: Option<u64>,
    runs: Vec<Trun>,
    extra: Vec<u8>,
}

impl Traf {
    fn new(track: u32, tfdt: u64, runs: Vec<Trun>) -> Self {
        Self {
            track,
            flags: 0x02_0000,
            tfdt: Some(tfdt),
            runs,
            ..Self::default()
        }
    }

    fn bytes(&self) -> Vec<u8> {
        let mut flags = self.flags;
        let mut tfhd = words(&[self.track]);
        if let Some(base) = self.base_data_offset {
            flags |= 0x01;
            tfhd.extend(base.to_be_bytes());
        }
        if let Some(duration) = self.default_duration {
            flags |= 0x08;
            tfhd.extend(duration.to_be_bytes());
        }
        if let Some(size) = self.default_size {
            flags |= 0x10;
            tfhd.extend(size.to_be_bytes());
        }
        let mut body = full(*b"tfhd", 0, flags, &tfhd);
        if let Some(time) = self.tfdt {
            body.extend(full(*b"tfdt", 1, 0, &time.to_be_bytes()));
        }
        for run in &self.runs {
            body.extend(run.bytes());
        }
        body.extend(&self.extra);
        bx(*b"traf", &body)
    }
}

fn moof(sequence: u32, trafs: &[Traf]) -> Vec<u8> {
    let mut body = full(*b"mfhd", 0, 0, &words(&[sequence]));
    for traf in trafs {
        body.extend(traf.bytes());
    }
    bx(*b"moof", &body)
}

fn mdat(payload: usize) -> Vec<u8> {
    bx(*b"mdat", &vec![0x5A; payload])
}

/// One single-track fragment laid out like the writer's: default base is
/// the `moof`, one run whose data offset points at the `mdat` payload.
fn fragment(sequence: u32, tfdt: u64, samples: &[(u32, u32)]) -> Vec<u8> {
    let build = |offset| {
        moof(
            sequence,
            &[Traf::new(
                1,
                tfdt,
                vec![Trun::samples(samples, Some(offset))],
            )],
        )
    };
    let offset = i32::try_from(build(0).len() + 8).unwrap();
    let payload: u32 = samples.iter().map(|sample| sample.1).sum();
    [build(offset), mdat(payload as usize)].concat()
}

const SAMPLES: [(u32, u32); 3] = [(1, 10), (1, 5), (1, 7)];

/// Init plus two writer-like fragments of 3 samples (3 ticks) each.
fn two_fragments() -> Vec<u8> {
    [
        init(&[VIDEO]),
        fragment(1, 0, &SAMPLES),
        fragment(2, 3, &SAMPLES),
    ]
    .concat()
}

fn assert_damaged(data: &[u8], fragment: u64, defect: Defect, kept: u64) {
    let walk = walked(data);
    assert_eq!(walk.stop, Stop::Damaged { fragment, defect });
    assert_eq!(walk.last().fragments, kept);
}

#[test]
fn one_track_like_the_writer() {
    let data = two_fragments();
    let walk = walked(&data);
    assert_eq!(walk.stop, Stop::EndOfFile);
    assert!(!walk.has_index);
    assert_eq!(walk.boundaries().len(), 3);
    assert_eq!(walk.boundaries()[0].end, init(&[VIDEO]).len() as u64);
    let content = walk.content(walk.last());
    assert_eq!(content.bytes, data.len() as u64);
    assert_eq!((content.fragments, content.samples), (2, 6));
    assert_eq!(content.duration, Duration::from_millis(200));
    assert_eq!(content.tracks.len(), 1);
    assert_eq!(content.tracks[0].codec, "av01");
    assert_eq!(content.tracks[0].kind, TrackKind::Video);
    assert_eq!(walk.notes, vec![]);
}

#[test]
fn one_video_and_two_audio_tracks_in_one_fragment() {
    let video = [(1, 100), (1, 50)];
    let opus = [(960, 20), (960, 21), (960, 22)];
    let aac = [(1_024, 30)];
    let build = |offsets: [i32; 3]| {
        moof(
            1,
            &[
                Traf::new(1, 0, vec![Trun::samples(&video, Some(offsets[0]))]),
                Traf::new(2, 0, vec![Trun::samples(&opus, Some(offsets[1]))]),
                Traf::new(3, 0, vec![Trun::samples(&aac, Some(offsets[2]))]),
            ],
        )
    };
    let start = i32::try_from(build([0; 3]).len() + 8).unwrap();
    let data = [
        init(&[VIDEO, OPUS, AAC]),
        build([start, start + 150, start + 150 + 63]),
        mdat(150 + 63 + 30),
    ]
    .concat();
    let walk = walked(&data);
    assert_eq!(walk.stop, Stop::EndOfFile);
    let content = walk.content(walk.last());
    assert_eq!(content.samples, 6);
    let tracks: Vec<_> = content
        .tracks
        .iter()
        .map(|track| {
            (
                track.track_id,
                track.kind,
                track.codec.as_str(),
                track.samples,
            )
        })
        .collect();
    assert_eq!(
        tracks,
        vec![
            (1, TrackKind::Video, "av01", 2),
            (2, TrackKind::Audio, "Opus", 3),
            (3, TrackKind::Audio, "mp4a", 1),
        ]
    );
    // 2 ticks at 30 Hz, 2880 ticks at 48 kHz, 1024 ticks at 48 kHz.
    assert_eq!(content.tracks[0].duration, Duration::from_nanos(66_666_666));
    assert_eq!(content.tracks[1].duration, Duration::from_millis(60));
    assert_eq!(content.tracks[2].duration, Duration::from_nanos(21_333_333));
    assert_eq!(content.duration, Duration::from_nanos(66_666_666));

    // The same runs in another order are still a valid layout; an audio
    // run one byte off is not.
    let shuffled = [
        init(&[VIDEO, OPUS, AAC]),
        build([start + 63 + 30, start, start + 63]),
        mdat(150 + 63 + 30),
    ]
    .concat();
    assert_eq!(walked(&shuffled).last().fragments, 1);
    let off = [
        init(&[VIDEO, OPUS, AAC]),
        build([start, start + 151, start + 150 + 63]),
        mdat(150 + 63 + 30),
    ]
    .concat();
    assert_damaged(&off, 1, Defect::DataLayout, 0);
}

/// An `edts` box with one edit: version 0 with a 32-bit media time, or
/// version 1 with a 64-bit one.
fn edts(version: u8, media_time: i64) -> Vec<u8> {
    let entry = if version == 0 {
        [
            words(&[0]),
            i32::try_from(media_time).unwrap().to_be_bytes().to_vec(),
            words(&[0x0001_0000]),
        ]
        .concat()
    } else {
        [
            0_u64.to_be_bytes().to_vec(),
            media_time.to_be_bytes().to_vec(),
            words(&[0x0001_0000]),
        ]
        .concat()
    };
    let elst = full(*b"elst", version, 0, &[words(&[1]), entry].concat());
    bx(*b"edts", &elst)
}

/// `trak` with `extra` boxes after `tkhd`, where writers put `edts`.
fn trak_with_edit(spec: &Spec, extra: &[u8]) -> Vec<u8> {
    let trak = trak(spec);
    let tkhd_len = usize::try_from(u32::from_be_bytes(trak[8..12].try_into().unwrap())).unwrap();
    let body = [&trak[8..8 + tkhd_len], extra, &trak[8 + tkhd_len..]].concat();
    bx(*b"trak", &body)
}

#[test]
fn audio_durations_start_where_the_edit_list_starts_presentation() {
    // The AAC track primes 1 024 samples, hidden by its edit list, and
    // holds 4 packets: 3 072 samples are presented, as the writer counts.
    let video = [(1, 100), (1, 50), (1, 60)];
    let aac = [(1_024, 30), (1_024, 31), (1_024, 32), (1_024, 33)];
    let file_with = |video_edit: &[u8], edit: &[u8]| {
        let traks = [
            trak_with_edit(&VIDEO, video_edit),
            trak_with_edit(&AAC, edit),
        ];
        let trexes = [trex(&VIDEO), trex(&AAC)];
        let init = [ftyp(), moov(&traks, Some(&trexes))].concat();
        let build = |offsets: [i32; 2]| {
            moof(
                1,
                &[
                    Traf::new(1, 0, vec![Trun::samples(&video, Some(offsets[0]))]),
                    Traf::new(3, 0, vec![Trun::samples(&aac, Some(offsets[1]))]),
                ],
            )
        };
        let start = i32::try_from(build([0; 2]).len() + 8).unwrap();
        [init, build([start, start + 210]), mdat(210 + 126)].concat()
    };
    let file = |edit: &[u8]| file_with(&[], edit);
    let durations = |edit: &[u8]| {
        let walk = walked(&file(edit));
        assert_eq!(walk.stop, Stop::EndOfFile);
        let content = walk.content(walk.last());
        (content.tracks[1].duration, content.duration)
    };
    let tenth = Duration::from_millis(100);
    let presented = Duration::from_millis(64);
    let whole = Duration::from_nanos(85_333_333);
    for version in [0, 1] {
        assert_eq!(durations(&edts(version, 1_024)), (presented, tenth));
        // An empty edit (a delay) or a negative time hides nothing.
        assert_eq!(durations(&edts(version, -1)), (whole, tenth));
    }
    assert_eq!(durations(&[]), (whole, tenth));
    // A damaged edit list is ignored, not a damaged header.
    assert_eq!(durations(&bx(*b"edts", &[0; 3])), (whole, tenth));
    // A video edit list does not change the video's duration.
    let walk = walked(&file_with(&edts(0, 1), &edts(0, 1_024)));
    let starts: Vec<u64> = walk
        .init
        .tracks
        .iter()
        .map(|track| track.presentation_start)
        .collect();
    assert_eq!(starts, [0, 1_024]);
    assert_eq!(walk.content(walk.last()).tracks[0].duration, tenth);
}

#[test]
fn legacy_base_offsets_chain_track_fragments() {
    // Neither base-data-offset-present nor default-base-is-moof: the first
    // traf is based on the moof, the second on the end of the first's
    // data.
    let video = [(1, 40), (1, 20)];
    let opus = [(960, 8), (960, 9)];
    let build = |first: i32, second: Option<i32>| {
        let mut a = Traf::new(1, 0, vec![Trun::samples(&video, Some(first))]);
        let mut b = Traf::new(2, 0, vec![Trun::samples(&opus, second)]);
        a.flags = 0;
        b.flags = 0;
        moof(1, &[a, b])
    };
    // Second run without a data offset: it starts where the first ended.
    let start = i32::try_from(build(0, None).len() + 8).unwrap();
    let chained = [init(&[VIDEO, OPUS]), build(start, None), mdat(60 + 17)].concat();
    let walk = walked(&chained);
    assert_eq!(walk.stop, Stop::EndOfFile);
    assert_eq!(walk.content(walk.last()).samples, 4);
    // A data offset of 0 relative to that base is the same place.
    let start = i32::try_from(build(0, Some(0)).len() + 8).unwrap();
    let zero = [init(&[VIDEO, OPUS]), build(start, Some(0)), mdat(77)].concat();
    assert_eq!(walked(&zero).stop, Stop::EndOfFile);
    // An offset counted from the moof, as default-base-is-moof would have
    // it, points past the data under the legacy rule.
    let from_moof = [
        init(&[VIDEO, OPUS]),
        build(start, Some(start + 60)),
        mdat(77),
    ]
    .concat();
    assert_damaged(&from_moof, 1, Defect::DataLayout, 0);
}

#[test]
fn an_explicit_base_data_offset_is_absolute() {
    let build = |base: u64| {
        let mut traf = Traf::new(
            1,
            0,
            vec![
                Trun::samples(&[(1, 10), (1, 11)], None),
                Trun::samples(&[(1, 12)], None),
            ],
        );
        traf.flags = 0;
        traf.base_data_offset = Some(base);
        moof(1, &[traf])
    };
    let head = init(&[VIDEO]);
    let payload_start = (head.len() + build(0).len() + 8) as u64;
    let data = [head.clone(), build(payload_start), mdat(33)].concat();
    let walk = walked(&data);
    assert_eq!(walk.stop, Stop::EndOfFile);
    assert_eq!(walk.content(walk.last()).samples, 3);
    // One byte early overlaps the moof.
    let early = [head, build(payload_start - 1), mdat(33)].concat();
    assert_damaged(&early, 1, Defect::DataLayout, 0);
}

#[test]
fn default_sizes_and_durations_come_from_tfhd_then_trex() {
    // OPUS's trex: 960 ticks, 4 bytes per sample.
    let build_first = |offset| {
        let mut traf = Traf::new(
            2,
            0,
            vec![Trun {
                data_offset: Some(offset),
                count: 3,
                ..Trun::default()
            }],
        );
        traf.flags = 0x02_0000;
        moof(1, &[traf])
    };
    let build_second = |offset| {
        let mut traf = Traf::new(
            2,
            2_880,
            vec![Trun {
                data_offset: Some(offset),
                count: 2,
                ..Trun::default()
            }],
        );
        traf.default_duration = Some(1_024);
        traf.default_size = Some(6);
        moof(2, &[traf])
    };
    let first = build_first(i32::try_from(build_first(0).len() + 8).unwrap());
    let second = build_second(i32::try_from(build_second(0).len() + 8).unwrap());
    let data = [init(&[OPUS]), first, mdat(12), second, mdat(12)].concat();
    let walk = walked(&data);
    assert_eq!(walk.stop, Stop::EndOfFile);
    let totals = walk.last().tracks[0];
    assert_eq!(totals.samples, 5);
    assert_eq!(totals.end_ticks, 2_880 + 2_048);
    assert_eq!(walk.notes, vec![]);
}

#[test]
fn a_largesize_mdat_is_followed() {
    let build = |offset| {
        moof(
            1,
            &[Traf::new(1, 0, vec![Trun::samples(&SAMPLES, Some(offset))])],
        )
    };
    let offset = i32::try_from(build(0).len() + 16).unwrap();
    let mut large_mdat = words(&[1]);
    large_mdat.extend(b"mdat");
    large_mdat.extend((16_u64 + 22).to_be_bytes());
    large_mdat.extend([0x5A; 22]);
    let data = [init(&[VIDEO]), build(offset), large_mdat].concat();
    let walk = walked(&data);
    assert_eq!(walk.stop, Stop::EndOfFile);
    assert_eq!(walk.last().end, data.len() as u64);
}

fn mfra(size_in_mfro: Option<u32>) -> Vec<u8> {
    let tfra = full(*b"tfra", 0, 0, &words(&[1, 0, 0]));
    let total = u32::try_from(8 + tfra.len() + 16).unwrap();
    let mfro = full(*b"mfro", 0, 0, &words(&[size_in_mfro.unwrap_or(total)]));
    bx(*b"mfra", &[tfra, mfro].concat())
}

#[test]
fn a_fragment_index_must_end_the_file_and_point_back_at_itself() {
    let valid = [two_fragments(), mfra(None)].concat();
    let walk = walked(&valid);
    assert_eq!(walk.stop, Stop::EndOfFile);
    assert!(walk.has_index);
    assert_eq!(walk.last().fragments, 2);
    assert!(walk.last().end < walk.len);

    let wrong = [two_fragments(), mfra(Some(12))].concat();
    assert_damaged(&wrong, 3, Defect::Index, 2);
    let followed = [two_fragments(), mfra(None), bx(*b"free", &[])].concat();
    assert_damaged(&followed, 3, Defect::Index, 2);
    let cut = [two_fragments(), mfra(None)].concat();
    let walk = walked(&cut[..cut.len() - 3]);
    assert_eq!(walk.stop, Stop::Cut { cut_fragment: None });
    assert_eq!(walk.last().fragments, 2);
    let over_cap = WalkLimits {
        index: 8,
        ..WalkLimits::default()
    };
    let WalkOutcome::Walked(walk) = walk_bytes_with(&valid, &over_cap) else {
        panic!("header")
    };
    assert_eq!(
        walk.stop,
        Stop::Damaged {
            fragment: 3,
            defect: Defect::Index
        }
    );
}

/// The init segment and a first writer-like fragment.
fn head() -> Vec<u8> {
    [init(&[VIDEO]), fragment(1, 0, &SAMPLES)].concat()
}

/// `head()`, then fragment 2 made of `traf` (its run data offsets counted
/// from the start of the `mdat` payload), then an `mdat` of `payload`
/// bytes.
fn second(traf: &Traf, payload: usize) -> Vec<u8> {
    let build = |offset| {
        let mut traf = traf.clone();
        for run in &mut traf.runs {
            run.data_offset = run.data_offset.map(|extra| offset + extra);
        }
        moof(2, &[traf])
    };
    let offset = i32::try_from(build(0).len() + 8).unwrap();
    [head(), build(offset), mdat(payload)].concat()
}

fn writer_like(runs: Vec<Trun>) -> Traf {
    Traf::new(1, 3, runs)
}

#[test]
fn second_fragments_whose_data_does_not_fill_the_mdat_are_rejected() {
    let outside = second(&writer_like(vec![Trun::samples(&SAMPLES, Some(1))]), 22);
    assert_damaged(&outside, 2, Defect::DataLayout, 1);
    let overlap = second(
        &writer_like(vec![
            Trun::samples(&[(1, 10), (1, 5)], Some(0)),
            Trun::samples(&[(1, 7)], Some(14)),
        ]),
        22,
    );
    assert_damaged(&overlap, 2, Defect::DataLayout, 1);
    let gap = second(&writer_like(vec![Trun::samples(&SAMPLES, Some(0))]), 23);
    assert_damaged(&gap, 2, Defect::DataLayout, 1);
    let negative = second(
        &writer_like(vec![Trun::samples(&SAMPLES, Some(-1_000_000))]),
        22,
    );
    assert_damaged(&negative, 2, Defect::DataLayout, 1);
    let sound = second(&writer_like(vec![Trun::samples(&SAMPLES, Some(0))]), 22);
    assert_eq!(walked(&sound).last().fragments, 2);
}

#[test]
fn second_fragments_with_malformed_headers_are_rejected() {
    let mut unknown = [head(), fragment(2, 3, &SAMPLES)].concat();
    // tfhd track_ID of the second fragment: moof 8 + mfhd 16 + traf 8 +
    // tfhd header 12.
    let at = head().len() + 8 + 16 + 8 + 12;
    unknown[at + 3] = 9;
    assert_damaged(&unknown, 2, Defect::UnknownTrack, 1);

    let mut overflow_run = Trun::samples(&SAMPLES, Some(0));
    overflow_run.durations = None;
    overflow_run.sizes = Some(vec![7]);
    let mut overflow = second(&writer_like(vec![overflow_run]), 7);
    // sample_count of the trun: moof 8 + mfhd 16 + traf 8 + tfhd 16 +
    // tfdt 20 + trun header 12.
    let count_at = head().len() + 8 + 16 + 8 + 16 + 20 + 12;
    overflow[count_at..count_at + 4].copy_from_slice(&u32::MAX.to_be_bytes());
    assert_damaged(&overflow, 2, Defect::MalformedHeader, 1);

    let unknown_flag = Trun {
        extra_flags: 0x1000,
        ..Trun::samples(&SAMPLES, Some(0))
    };
    let unknown_flag = second(&writer_like(vec![unknown_flag]), 22);
    assert_damaged(&unknown_flag, 2, Defect::MalformedHeader, 1);

    let mut empty_duration = writer_like(vec![Trun::samples(&SAMPLES, Some(0))]);
    empty_duration.flags |= 0x01_0000;
    assert_damaged(&second(&empty_duration, 22), 2, Defect::MalformedHeader, 1);

    let mut stranger = writer_like(vec![Trun::samples(&SAMPLES, Some(0))]);
    stranger.extra = bx(*b"abcd", &[]);
    assert_damaged(&second(&stranger, 22), 2, Defect::UnexpectedBox, 1);

    let mut skipped = writer_like(vec![Trun::samples(&SAMPLES, Some(0))]);
    skipped.extra = full(*b"sbgp", 0, 0, &words(&[0]));
    assert_eq!(walked(&second(&skipped, 22)).last().fragments, 2);

    let mut two_tfdt = writer_like(vec![Trun::samples(&SAMPLES, Some(0))]);
    two_tfdt.extra = full(*b"tfdt", 0, 0, &words(&[3]));
    assert_damaged(&second(&two_tfdt, 22), 2, Defect::MalformedHeader, 1);

    let no_traf = [
        head(),
        bx(*b"moof", &full(*b"mfhd", 0, 0, &words(&[2]))),
        mdat(0),
    ]
    .concat();
    assert_damaged(&no_traf, 2, Defect::MalformedHeader, 1);
}

#[test]
fn fragments_out_of_sequence_or_out_of_place_are_rejected() {
    let skipped = [head(), fragment(3, 3, &SAMPLES)].concat();
    assert_damaged(&skipped, 2, Defect::OutOfSequence, 1);
    let starts_at_two = [init(&[VIDEO]), fragment(2, 0, &SAMPLES)].concat();
    assert_damaged(&starts_at_two, 1, Defect::OutOfSequence, 0);

    let size_zero = [head(), vec![0, 0, 0, 0, b'm', b'o', b'o', b'f', 1, 2, 3, 4]].concat();
    assert_damaged(&size_zero, 2, Defect::BoxSize, 1);
    let unexpected = [head(), bx(*b"free", &[0; 4])].concat();
    assert_damaged(&unexpected, 2, Defect::UnexpectedBox, 1);
    let lone_mdat = [head(), mdat(4)].concat();
    assert_damaged(&lone_mdat, 2, Defect::UnexpectedBox, 1);
    let mut no_mdat = second(&writer_like(vec![Trun::samples(&SAMPLES, Some(0))]), 22);
    let mdat_type = no_mdat.len() - 22 - 4;
    no_mdat[mdat_type..mdat_type + 4].copy_from_slice(b"free");
    assert_damaged(&no_mdat, 2, Defect::UnexpectedBox, 1);

    let over_cap = WalkLimits {
        fragment_header: 64,
        ..WalkLimits::default()
    };
    let WalkOutcome::Walked(walk) = walk_bytes_with(&two_fragments(), &over_cap) else {
        panic!("header")
    };
    assert_eq!(
        walk.stop,
        Stop::Damaged {
            fragment: 1,
            defect: Defect::TooLarge
        }
    );
}

#[test]
fn bad_init_segments_are_classified() {
    let header = |data: &[u8]| match walk_bytes(data) {
        WalkOutcome::Header(failure) => Some(failure),
        WalkOutcome::Walked(_) => None,
    };
    let good = init(&[VIDEO]);
    assert_eq!(header(&good), None);
    assert_eq!(header(&[]), Some(HeaderFailure::Incomplete));
    assert_eq!(header(&good[..20]), Some(HeaderFailure::Incomplete));
    assert_eq!(
        header(&good[..good.len() - 1]),
        Some(HeaderFailure::Incomplete)
    );
    assert_eq!(header(&[0; 64]), Some(HeaderFailure::Incomplete));
    let zeroed_moov = [ftyp(), vec![0; 64]].concat();
    assert_eq!(header(&zeroed_moov), Some(HeaderFailure::Incomplete));
    assert_eq!(
        header(&[bx(*b"free", &[]), good.clone()].concat()),
        Some(HeaderFailure::NotIsoBmff)
    );
    assert_eq!(
        header(&[0, 0, 0, 0, b'f', b't', b'y', b'p']),
        Some(HeaderFailure::NotIsoBmff)
    );
    assert_eq!(
        header(&[bx(*b"ftyp", b"iso6"), good[ftyp().len()..].to_vec()].concat()),
        Some(HeaderFailure::Damaged)
    );
    assert_eq!(
        header(&[ftyp(), bx(*b"free", &[]), good[ftyp().len()..].to_vec()].concat()),
        Some(HeaderFailure::Damaged)
    );
    // A classic MP4: mdat before moov, finished or cut before its moov
    // is whole.
    let classic = [ftyp(), mdat(10), good[ftyp().len()..].to_vec()].concat();
    assert_eq!(header(&classic), Some(HeaderFailure::NotFragmented));
    assert_eq!(
        header(&classic[..classic.len() - 1]),
        Some(HeaderFailure::MovieMissing)
    );
    assert_eq!(
        header(&classic[..ftyp().len() + 12]),
        Some(HeaderFailure::MovieMissing)
    );
    assert_eq!(
        header(&[ftyp(), moov(&[trak(&VIDEO)], None)].concat()),
        Some(HeaderFailure::NotFragmented)
    );
    for (stsz, stco) in [(1, 0), (0, 1)] {
        let traks = [trak_with(&VIDEO, &stbl(&VIDEO, stsz, stco))];
        assert_eq!(
            header(&[ftyp(), moov(&traks, Some(&[trex(&VIDEO)]))].concat()),
            Some(HeaderFailure::NotFragmented),
            "{stsz} {stco}"
        );
    }
    let twins = [trak(&VIDEO), trak(&VIDEO)];
    assert_eq!(
        header(&[ftyp(), moov(&twins, Some(&[trex(&VIDEO), trex(&VIDEO)]))].concat()),
        Some(HeaderFailure::Damaged)
    );
    let missing_trex = [trak(&VIDEO), trak(&OPUS)];
    assert_eq!(
        header(
            &[
                ftyp(),
                moov(&missing_trex, Some(&[trex(&VIDEO), trex(&AAC)]))
            ]
            .concat()
        ),
        Some(HeaderFailure::Damaged)
    );
    let no_timescale = Spec {
        timescale: 0,
        ..VIDEO
    };
    assert_eq!(header(&init(&[no_timescale])), Some(HeaderFailure::Damaged));
    let over_cap = WalkLimits {
        init_box: 64,
        ..WalkLimits::default()
    };
    assert_eq!(
        walk_bytes_with(&good, &over_cap),
        WalkOutcome::Header(HeaderFailure::Damaged)
    );
}

#[test]
fn timeline_jumps_are_noted_not_rejected() {
    let data = [
        init(&[VIDEO]),
        fragment(1, 0, &SAMPLES),
        fragment(2, 10, &SAMPLES),
        fragment(3, 11, &SAMPLES),
    ]
    .concat();
    let walk = walked(&data);
    assert_eq!(walk.stop, Stop::EndOfFile);
    assert_eq!(walk.last().fragments, 3);
    assert_eq!(
        walk.notes,
        vec![
            TimelineNote {
                track: 0,
                fragment: 2,
                expected: 3,
                found: 10,
            },
            TimelineNote {
                track: 0,
                fragment: 3,
                expected: 13,
                found: 11,
            },
        ]
    );
    assert_eq!(walk.last().tracks[0].end_ticks, 14);
}

#[test]
fn a_cut_fragment_keeps_its_duration_when_its_header_is_whole() {
    let data = two_fragments();
    let second = init(&[VIDEO]).len() + fragment(1, 0, &SAMPLES).len();
    let moof_len = fragment(2, 3, &SAMPLES).len() - 8 - 22;
    let cut = |at: usize| walked(&data[..at]).stop;
    assert_eq!(cut(second + 5), Stop::Cut { cut_fragment: None });
    assert_eq!(cut(second + moof_len - 1), Stop::Cut { cut_fragment: None });
    for at in [
        second + moof_len,
        second + moof_len + 4,
        second + moof_len + 8,
        data.len() - 1,
    ] {
        assert_eq!(
            cut(at),
            Stop::Cut {
                cut_fragment: Some(vec![3])
            },
            "cut at {at}"
        );
    }
    // Zeros where the next fragment, or the next mdat, should start.
    let blank = [&data[..second], &[0; 40][..]].concat();
    assert_eq!(walked(&blank).stop, Stop::Unwritten);
    let blank_mdat = [&data[..second + moof_len], &[0; 40][..]].concat();
    assert_eq!(walked(&blank_mdat).stop, Stop::Unwritten);
    assert_eq!(walked(&blank_mdat).last().fragments, 1);
}

// ---------------------------------------------------------------------------
// Bounded work and memory
// ---------------------------------------------------------------------------

fn walk_keeping(data: &[u8], keep: Keep<'_>) -> Walk {
    match walk(
        &mut Cursor::new(data),
        data.len() as u64,
        &WalkLimits::default(),
        keep,
    )
    .unwrap()
    {
        WalkOutcome::Walked(walk) => walk,
        WalkOutcome::Header(failure) => panic!("header failure {failure:?}"),
    }
}

/// `count` tracks with the identifiers 1 to `count`.
fn many_tracks(count: usize) -> Vec<Spec> {
    (1..=u32::try_from(count).unwrap())
        .map(|id| Spec { id, ..VIDEO })
        .collect()
}

/// The smallest fragment the walker accepts: one empty `traf` of track 1
/// and an empty `mdat`, 56 bytes.
fn empty_fragment(sequence: u32) -> Vec<u8> {
    let traf = Traf {
        track: 1,
        flags: 0x02_0000,
        ..Traf::default()
    };
    [moof(sequence, &[traf]), mdat(0)].concat()
}

#[test]
fn more_tracks_than_the_cap_is_header_damage() {
    let at_cap = init(&many_tracks(MAX_TRACKS));
    assert_eq!(walked(&at_cap).init.tracks.len(), MAX_TRACKS);
    let over = init(&many_tracks(MAX_TRACKS + 1));
    assert_eq!(
        walk_bytes(&over),
        WalkOutcome::Header(HeaderFailure::Damaged)
    );
    // One track, but more `trex` boxes than the cap.
    let traks = [trak(&VIDEO)];
    let trexes: Vec<_> = many_tracks(MAX_TRACKS + 1).iter().map(trex).collect();
    let data = [ftyp(), moov(&traks, Some(&trexes))].concat();
    assert_eq!(
        walk_bytes(&data),
        WalkOutcome::Header(HeaderFailure::Damaged)
    );
}

#[test]
fn many_tiny_fragments_keep_only_the_boundaries_asked_for() {
    // Before the track cap and `Keep`, the walk of a 3.3 MB file of 10 000
    // tracks and 2 000 such fragments held 320 MB of per-track totals, one
    // copy per fragment (measured once, on the commit before them).
    let specs = many_tracks(MAX_TRACKS);
    let mut data = init(&specs);
    let init_end = data.len() as u64;
    let mut ends = Vec::new();
    for sequence in 1..=2_000 {
        data.extend(empty_fragment(sequence));
        ends.push(data.len() as u64);
    }
    let all = walk_keeping(&data, Keep::All);
    assert_eq!(all.stop, Stop::EndOfFile);
    assert_eq!(all.boundaries().len(), 2_001);

    let none = walk_keeping(&data, Keep::At(&[]));
    assert_eq!(
        (none.stop.clone(), none.last()),
        (Stop::EndOfFile, all.last())
    );
    assert_eq!(none.boundaries().len(), 2);
    assert_eq!(none.boundaries()[0].end, init_end);
    assert!(none
        .boundaries()
        .iter()
        .all(|boundary| boundary.tracks.len() == MAX_TRACKS));

    // A boundary asked for is kept as a full walk sees it; an offset that
    // is not a boundary is not.
    let wanted = [ends[6], ends[6] + 1, ends[1_999]];
    let some = walk_keeping(&data, Keep::At(&wanted));
    assert_eq!(some.boundaries().len(), 3);
    assert_eq!(some.boundary_at(ends[6]), all.boundary_at(ends[6]));
    assert_eq!(some.boundary_at(ends[6]).unwrap().fragments, 7);
    assert_eq!(some.boundary_at(ends[6] + 1), None);
    assert_eq!(some.boundary_at(ends[5]), None);
    assert_eq!(some.last(), all.last());

    // A walk that stops early keeps where it stopped.
    let cut = &data[..usize::try_from(ends[9]).unwrap() + 3];
    let stopped = walk_keeping(cut, Keep::At(&[ends[3]]));
    assert_eq!(stopped.stop, Stop::Cut { cut_fragment: None });
    let kept: Vec<u64> = stopped.boundaries().iter().map(|b| b.end).collect();
    assert_eq!(kept, [init_end, ends[3], ends[9]]);
}

// ---------------------------------------------------------------------------
// Real files from the writer
// ---------------------------------------------------------------------------

#[test]
fn boundaries_match_the_writer_checkpoints() {
    let recorded = record(12, 4, Duration::from_millis(100));
    let walk = walked(&recorded.data);
    assert_eq!(walk.stop, Stop::EndOfFile);
    let found: Vec<_> = walk
        .boundaries()
        .iter()
        .map(|boundary| {
            let content = walk.content(boundary);
            (
                content.bytes,
                content.fragments,
                content.samples,
                content.duration,
            )
        })
        .collect();
    let expected: Vec<_> = recorded
        .checkpoints
        .iter()
        .map(|c| (c.bytes_written, c.fragments, c.samples, c.duration))
        .collect();
    assert_eq!(found, expected);
    // Fragments of at most 3 frames, cut on keyframes every 4 frames.
    assert_eq!(walk.last().fragments, 6);
}

#[test]
fn a_recording_cut_at_every_byte_keeps_its_complete_fragments() {
    let recorded = record(12, 4, Duration::from_millis(100));
    let data = &recorded.data;
    let checkpoints = &recorded.checkpoints;
    let init_end = checkpoints[0].bytes_written;
    let moof_end = |start: u64| {
        let at = usize::try_from(start).unwrap();
        start + u64::from(u32::from_be_bytes(data[at..at + 4].try_into().unwrap()))
    };
    let mut kinds = [0_usize; 4];
    for cut in 0..=data.len() {
        let outcome = walk_bytes(&data[..cut]);
        let cut = cut as u64;
        if cut < init_end {
            assert_eq!(
                outcome,
                WalkOutcome::Header(HeaderFailure::Incomplete),
                "cut {cut}"
            );
            kinds[0] += 1;
            continue;
        }
        let WalkOutcome::Walked(walk) = outcome else {
            panic!("cut {cut}: header failure")
        };
        let index = checkpoints
            .iter()
            .rposition(|c| c.bytes_written <= cut)
            .unwrap();
        let expected = checkpoints[index];
        let content = walk.content(walk.last());
        assert_eq!(
            (
                content.bytes,
                content.fragments,
                content.samples,
                content.duration
            ),
            (
                expected.bytes_written,
                expected.fragments,
                expected.samples,
                expected.duration
            ),
            "cut {cut}"
        );
        if cut == expected.bytes_written {
            assert_eq!(walk.stop, Stop::EndOfFile, "cut {cut}");
            kinds[1] += 1;
        } else if cut >= moof_end(expected.bytes_written) {
            // Every sample lasts one tick at 30 Hz.
            let next = checkpoints[index + 1];
            let ticks = next.samples - expected.samples;
            assert_eq!(
                walk.stop,
                Stop::Cut {
                    cut_fragment: Some(vec![ticks])
                },
                "cut {cut}"
            );
            kinds[2] += 1;
        } else {
            assert_eq!(walk.stop, Stop::Cut { cut_fragment: None }, "cut {cut}");
            kinds[3] += 1;
        }
    }
    assert_eq!(kinds[1], checkpoints.len());
    assert!(kinds.iter().all(|&count| count > 0), "{kinds:?}");
}

/// Byte offsets, from the start of a writer `moof` with one `traf` and no
/// composition offsets, of the fields no structure check can verify.
fn passes_by_design(offset: usize, mask: u8, samples: usize) -> bool {
    // tfdt base_media_decode_time (version 1).
    if (60..68).contains(&offset) {
        return true;
    }
    // trun version 0 -> 1 changes only how composition offsets are read.
    if offset == 76 {
        return mask == 0x01;
    }
    // Per sample: duration, size, flags from offset 88.
    if offset >= 88 && offset < 88 + 12 * samples {
        let field = (offset - 88) % 12;
        return !(4..8).contains(&field);
    }
    false
}

/// Flip every byte of fragment `fragment`'s `moof` and `mdat` header with
/// two masks; returns how many flips passed and the fragment's samples.
fn flip_every_header_byte_of_fragment(fragment: usize) -> (usize, usize) {
    let recorded = record(12, 4, Duration::from_millis(100));
    let full_fragments = walked(&recorded.data).last().fragments;
    let start = usize::try_from(recorded.checkpoints[fragment - 1].bytes_written).unwrap();
    let data = &recorded.data;
    let moof_len = usize::try_from(u32::from_be_bytes(
        data[start..start + 4].try_into().unwrap(),
    ))
    .unwrap();
    // The writer layout the offsets above assume.
    assert_eq!(&data[start + 4..start + 8], b"moof");
    assert_eq!(&data[start + 36..start + 40], b"tfhd");
    assert_eq!(&data[start + 52..start + 56], b"tfdt");
    assert_eq!(&data[start + 72..start + 76], b"trun");
    assert_eq!(&data[start + moof_len + 4..start + moof_len + 8], b"mdat");
    let samples = usize::try_from(u32::from_be_bytes(
        data[start + 80..start + 84].try_into().unwrap(),
    ))
    .unwrap();
    assert_eq!(moof_len, 88 + 12 * samples);
    let mut passed = 0;
    for offset in 0..moof_len + 8 {
        for mask in [0x01, 0xFF] {
            let mut damaged = data.clone();
            damaged[start + offset] ^= mask;
            let walk = walked(&damaged);
            let kept = walk.last().fragments;
            assert!(kept <= full_fragments);
            if passes_by_design(offset, mask, samples) {
                assert_eq!(kept, full_fragments, "offset {offset} mask {mask:#x}");
                passed += 1;
            } else {
                assert_eq!(
                    kept,
                    u64::try_from(fragment).unwrap() - 1,
                    "offset {offset} mask {mask:#x}: {:?}",
                    walk.stop
                );
            }
        }
    }
    (passed, samples)
}

#[test]
fn a_flipped_byte_in_a_fragment_header_rejects_that_fragment() {
    // Fragment 2 holds 1 sample, fragment 3 holds 3. What passes: 8 tfdt
    // bytes and 8 bytes per sample (duration, flags) under both masks,
    // and the trun version byte under one.
    for (fragment, samples) in [(2, 1), (3, 3)] {
        assert_eq!(
            flip_every_header_byte_of_fragment(fragment),
            (17 + 16 * samples, samples)
        );
    }
}

#[test]
fn a_flipped_byte_in_sample_data_is_not_detected() {
    // The documented limit: fMP4 carries no checksum of sample data.
    let recorded = record(12, 4, Duration::from_millis(100));
    let full_fragments = walked(&recorded.data).last().fragments;
    let mut damaged = recorded.data.clone();
    let last = damaged.len() - 3;
    damaged[last] ^= 0xFF;
    assert_eq!(walked(&damaged).last().fragments, full_fragments);
    assert_eq!(walked(&damaged).stop, Stop::EndOfFile);
}

#[test]
fn no_flipped_byte_anywhere_makes_the_walker_panic_or_find_more() {
    let recorded = record(12, 4, Duration::from_millis(100));
    let full_fragments = walked(&recorded.data).last().fragments;
    for at in 0..recorded.data.len() {
        for mask in [0x01, 0x80, 0xFF] {
            let mut damaged = recorded.data.clone();
            damaged[at] ^= mask;
            if let WalkOutcome::Walked(walk) = walk_bytes(&damaged) {
                assert!(walk.last().fragments <= full_fragments, "byte {at}");
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Salvage past damage (ADR-0073)
// ---------------------------------------------------------------------------

fn salvaged(data: &[u8]) -> Walk {
    let options = WalkOptions {
        salvage: true,
        ..WalkOptions::keep(Keep::At(&[]))
    };
    match walk_with(
        &mut Cursor::new(data),
        data.len() as u64,
        &WalkLimits::default(),
        options,
    )
    .unwrap()
    {
        WalkOutcome::Walked(walk) => walk,
        WalkOutcome::Header(failure) => panic!("header failure {failure:?}"),
    }
}

/// A fragment with an explicit, absolute base data offset, placed at
/// `at` in its file.
fn explicit_fragment(sequence: u32, tfdt: u64, at: usize) -> Vec<u8> {
    let build = |base: u64| {
        let mut traf = Traf::new(1, tfdt, vec![Trun::samples(&SAMPLES, None)]);
        traf.flags = 0;
        traf.base_data_offset = Some(base);
        moof(sequence, &[traf])
    };
    let payload_start = (at + build(0).len() + 8) as u64;
    [build(payload_start), mdat(22)].concat()
}

/// The bytes of the copy the plan for everything `walk` kept describes.
fn spliced(data: &[u8], walk: &Walk) -> Vec<u8> {
    let plan = crate::splice::Plan::for_target(walk, &walk.recovered()).unwrap();
    let mut copy = Vec::new();
    let mut sink = |bytes: &[u8]| -> Result<bool, ()> {
        copy.extend_from_slice(bytes);
        Ok(true)
    };
    crate::splice::emit(
        &mut Cursor::new(data),
        &plan,
        &WalkLimits::default(),
        &mut sink,
    )
    .unwrap();
    copy
}

#[test]
fn fragments_after_a_damaged_one_are_kept_and_renumbered_in_the_copy() {
    // Fragments 1 to 4 with explicit base offsets; fragment 2 has a
    // flipped sample size, so its data does not fill its mdat.
    let head = init(&[VIDEO]);
    let mut data = head.clone();
    for (sequence, tfdt) in [(1, 0), (2, 3), (3, 6), (4, 9)] {
        let fragment = explicit_fragment(sequence, tfdt, data.len());
        data.extend(fragment);
    }
    let one_end = head.len() + explicit_fragment(1, 0, 0).len();
    let two_len = explicit_fragment(2, 3, 0).len();
    // The trun's last sample size: 4 bytes before the end of the moof.
    let moof_len = two_len - 8 - 22;
    data[one_end + moof_len - 1] ^= 0x01;
    assert_eq!(walked(&data).stop, damaged(2, Defect::DataLayout));

    let walk = salvaged(&data);
    assert_eq!(walk.stop, damaged(2, Defect::DataLayout));
    assert_eq!(walk.last().fragments, 1);
    let salvage = walk.salvage.clone().unwrap();
    assert_eq!(salvage.stop, Stop::EndOfFile);
    assert_eq!(salvage.gaps.len(), 1);
    let gap = &salvage.gaps[0];
    assert_eq!(
        (gap.start, gap.end, gap.first_fragment, gap.fragments),
        (one_end as u64, (one_end + two_len) as u64, 2, 1)
    );
    assert_eq!(gap.duration, Duration::from_millis(100));
    let recovered = walk.recovered();
    assert_eq!(recovered.fragments, 3);
    assert_eq!(recovered.samples, 9);
    assert_eq!(recovered.duration, Duration::from_millis(400));
    assert_eq!(recovered.left_out, Duration::from_millis(100));
    assert_eq!(recovered.bytes, (data.len() - two_len) as u64);
    assert!(walk.notes.is_empty(), "{:?}", walk.notes);

    // The copy: fragments 3 and 4 become 2 and 3, their base offsets move
    // back by fragment 2's length, and it walks whole.
    let copy = spliced(&data, &walk);
    let expected = [
        data[..one_end].to_vec(),
        explicit_fragment(2, 6, one_end),
        explicit_fragment(3, 9, one_end + two_len),
    ]
    .concat();
    assert_eq!(copy, expected);
    let copied = walked(&copy);
    assert_eq!(copied.stop, Stop::EndOfFile);
    assert_eq!(copied.content(copied.last()).samples, 9);
    assert_eq!(
        copied.content(copied.last()).duration,
        Duration::from_millis(400)
    );
}

#[test]
fn a_stray_moof_in_sample_data_is_not_taken_for_a_fragment() {
    // Fragment 2's payload holds what looks like a moof with an mfhd of
    // sequence 3, and its own header is damaged.
    const BIG: [(u32, u32); 3] = [(1, 30), (1, 5), (1, 7)];
    let mut data = [
        init(&[VIDEO]),
        fragment(1, 0, &BIG),
        fragment(2, 3, &BIG),
        fragment(3, 6, &BIG),
    ]
    .concat();
    let two = init(&[VIDEO]).len() + fragment(1, 0, &BIG).len();
    let two_len = fragment(2, 3, &BIG).len();
    let payload = two + two_len - 42;
    let stray = [bx(*b"moof", &full(*b"mfhd", 0, 0, &words(&[3])))].concat();
    data[payload..payload + stray.len()].copy_from_slice(&stray);
    data[two + 4..two + 8].copy_from_slice(b"mxxf");
    let walk = salvaged(&data);
    assert_eq!(walk.stop, damaged(2, Defect::UnexpectedBox));
    let salvage = walk.salvage.clone().unwrap();
    assert_eq!(salvage.runs.len(), 1);
    assert_eq!(salvage.runs[0].start, (two + two_len) as u64);
    assert_eq!(salvage.runs[0].first_fragment, 3);
    assert_eq!(walk.recovered().fragments, 2);
}

#[test]
fn damage_in_the_first_fragment_and_several_gaps_are_salvaged() {
    let fragments: Vec<Vec<u8>> = (0..6)
        .map(|index| fragment(index + 1, u64::from(index) * 3, &SAMPLES))
        .collect();
    let head = init(&[VIDEO]);
    let start_of = |n: usize| head.len() + fragments[..n - 1].iter().map(Vec::len).sum::<usize>();
    let mut data = [head.clone(), fragments.concat()].concat();
    // Fragment 1 blanked, fragment 4 with a broken box type.
    data[start_of(1)..start_of(1) + 8].fill(0);
    data[start_of(4) + 4] ^= 0x20;
    let walk = salvaged(&data);
    assert_eq!(walk.stop, Stop::Unwritten);
    assert_eq!(walk.last().fragments, 0);
    let salvage = walk.salvage.clone().unwrap();
    let gaps: Vec<_> = salvage
        .gaps
        .iter()
        .map(|gap| (gap.first_fragment, gap.fragments, gap.found.clone()))
        .collect();
    assert_eq!(
        gaps,
        [
            (1, 1, Stop::Unwritten),
            (4, 1, damaged(4, Defect::UnexpectedBox))
        ]
    );
    let recovered = walk.recovered();
    assert_eq!(recovered.fragments, 4);
    assert_eq!(recovered.left_out, Duration::from_millis(200));
    let copy = spliced(&data, &walk);
    let copied = walked(&copy);
    assert_eq!(copied.stop, Stop::EndOfFile);
    assert_eq!(copied.last().fragments, 4);
    assert_eq!(copy.len() as u64, recovered.bytes);
}

#[test]
fn a_fragment_with_a_sequence_number_too_far_ahead_is_not_taken() {
    // After damage to fragment 2, a whole fragment numbered 900 cannot be
    // the next one: the bytes skipped could not hold 898 fragments.
    let mut data = [
        init(&[VIDEO]),
        fragment(1, 0, &SAMPLES),
        fragment(2, 3, &SAMPLES),
        fragment(900, 6, &SAMPLES),
    ]
    .concat();
    let two = init(&[VIDEO]).len() + fragment(1, 0, &SAMPLES).len();
    data[two + 4] ^= 0x20;
    let walk = salvaged(&data);
    assert_eq!(walk.salvage, None);
    assert_eq!(walk.recovered().fragments, 1);
}

/// A writer-like fragment of a video track and, with `audio`, an Opus
/// track: 3 video samples of 1 tick at 30 Hz from `index` times 100 ms,
/// and 5 Opus samples of 960 ticks at 48 kHz from `audio` times 100 ms;
/// 100 ms each. Numbered `sequence`.
fn av_fragment(sequence: u32, index: u64, audio: Option<u64>) -> Vec<u8> {
    const OPUS_SAMPLES: [(u32, u32); 5] = [(960, 4); 5];
    let build = |offsets: [i32; 2]| {
        let mut trafs = vec![Traf::new(
            1,
            index * 3,
            vec![Trun::samples(&SAMPLES, Some(offsets[0]))],
        )];
        if let Some(audio) = audio {
            trafs.push(Traf::new(
                2,
                audio * 4_800,
                vec![Trun::samples(&OPUS_SAMPLES, Some(offsets[1]))],
            ));
        }
        moof(sequence, &trafs)
    };
    let start = i32::try_from(build([0; 2]).len() + 8).unwrap();
    let audio_bytes = if audio.is_some() { 20 } else { 0 };
    [build([start, start + 22]), mdat(22 + audio_bytes)].concat()
}

#[test]
fn fragments_of_several_tracks_after_a_damaged_one_are_kept() {
    let head = init(&[VIDEO, OPUS]);
    let fragments: Vec<Vec<u8>> = (0..4)
        .map(|index| av_fragment(index + 1, u64::from(index), Some(u64::from(index))))
        .collect();
    let mut data = [head.clone(), fragments.concat()].concat();
    // Fragment 2's box type broken.
    let two = head.len() + fragments[0].len();
    data[two + 4] ^= 0x20;
    let walk = salvaged(&data);
    assert_eq!(walk.stop, damaged(2, Defect::UnexpectedBox));
    let salvage = walk.salvage.clone().unwrap();
    assert_eq!(salvage.stop, Stop::EndOfFile);
    let gap = &salvage.gaps[0];
    assert_eq!((gap.first_fragment, gap.fragments), (2, 1));
    assert_eq!(gap.duration, Duration::from_millis(100));
    // Both tracks jump at the gap, and only there: no timeline note.
    assert!(walk.notes.is_empty(), "{:?}", walk.notes);
    let recovered = walk.recovered();
    assert_eq!(recovered.fragments, 3);
    assert_eq!(recovered.samples, 3 * 8);
    let per_track: Vec<_> = recovered
        .tracks
        .iter()
        .map(|track| (track.samples, track.duration))
        .collect();
    assert_eq!(
        per_track,
        [
            (9, Duration::from_millis(400)),
            (15, Duration::from_millis(400))
        ]
    );
    assert_eq!(recovered.left_out, Duration::from_millis(100));
    assert_eq!(recovered.held(), Duration::from_millis(300));

    // The copy walks whole, renumbered, with both tracks.
    let copy = spliced(&data, &walk);
    assert_eq!(copy.len() as u64, recovered.bytes);
    let copied = walked(&copy);
    assert_eq!(copied.stop, Stop::EndOfFile);
    let in_copy = copied.content(copied.last());
    assert_eq!((in_copy.fragments, in_copy.samples), (3, 24));
    assert_eq!(in_copy.tracks, recovered.tracks);
}

#[test]
fn a_track_missing_from_the_fragment_after_a_gap_resumes_without_a_note() {
    // The audio of fragment 3's time came late and went into fragment 4,
    // as the writer does when a track has nothing ready: fragment 3 holds
    // video only. Whole, the file's audio is continuous.
    let head = init(&[VIDEO, OPUS]);
    let fragments = [
        av_fragment(1, 0, Some(0)),
        av_fragment(2, 1, Some(1)),
        av_fragment(3, 2, None),
        av_fragment(4, 3, Some(2)),
    ];
    let whole = walked(&[head.clone(), fragments.concat()].concat());
    assert_eq!(whole.stop, Stop::EndOfFile);
    assert!(whole.notes.is_empty(), "{:?}", whole.notes);

    // Fragment 2 damaged: the audio resumes in fragment 4, where the jump
    // over fragment 2 is the gap's, not a timeline change of its own.
    let mut data = [head.clone(), fragments.concat()].concat();
    let two = head.len() + fragments[0].len();
    data[two + 4] ^= 0x20;
    let walk = salvaged(&data);
    let salvage = walk.salvage.clone().unwrap();
    assert_eq!(salvage.stop, Stop::EndOfFile);
    assert_eq!(walk.recovered().fragments, 3);
    assert!(walk.notes.is_empty(), "{:?}", walk.notes);
}

#[test]
fn bytes_between_two_whole_fragments_are_a_gap_of_no_fragment() {
    // A box that is not a fragment between fragments 1 and 2: nothing is
    // missing from the numbering, only the box is left out.
    let head = init(&[VIDEO]);
    let stray = bx(*b"junk", &[0x11; 20]);
    let data = [
        head.clone(),
        fragment(1, 0, &SAMPLES),
        stray.clone(),
        fragment(2, 3, &SAMPLES),
    ]
    .concat();
    let walk = salvaged(&data);
    assert_eq!(walk.stop, damaged(2, Defect::UnexpectedBox));
    let gap = &walk.salvage.as_ref().unwrap().gaps[0];
    assert_eq!(
        (gap.first_fragment, gap.fragments, gap.end - gap.start),
        (2, 0, stray.len() as u64)
    );
    assert_eq!(gap.duration, Duration::ZERO);
    assert_eq!(walk.recovered().fragments, 2);
    assert_eq!(walk.recovered().left_out, Duration::ZERO);
}

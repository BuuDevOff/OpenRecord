use super::super::media::{Codec, Packet, Track};
use super::super::tests::support::{ffmpeg, fixture, Folder};
use super::super::{containers, source};
use super::*;

/// The first track of a file, which is the video, and its packets.
fn read(path: &std::path::Path) -> (Track, Vec<Packet>) {
    let file = std::fs::File::open(path).unwrap();
    let source = source::Seekable::new(file).unwrap();
    let mut container = containers::open(Box::new(source)).unwrap();
    let track = container.tracks()[0].clone();
    let packets = std::iter::from_fn(|| container.next(0).unwrap()).collect();
    (track, packets)
}

/// The order count of every picture of `path`, from the headers of the
/// slices alone, with what each predicts from checked to be there.
fn h264_counts(path: &std::path::Path) -> (h264::Sps, Vec<(i64, i32)>) {
    let (track, packets) = read(path);
    assert_eq!(track.codec, Codec::H264);
    let sets = of_avcc(&track.setup).unwrap();
    let sps = h264::Sps::read(sets[0]).unwrap();
    let pps = h264::Pps::read(sets[1], &sps).unwrap();
    assert_eq!(h264::Pps::ids(sets[1]), Some((0, sps.id)));
    let mut refs = h264_refs::Refs::default();
    let mut counts = Vec::new();
    let mut base = 0;
    for (number, packet) in packets.iter().enumerate() {
        let mut picture = None;
        for unit in units(&packet.data, track.layout).unwrap() {
            if !matches!(unit[0] & 0x1F, 1 | 5) {
                continue;
            }
            assert_eq!(h264_slice::set_of(unit), Some(0));
            let slice = h264_slice::Slice::read(unit, &sps, &pps).unwrap();
            let current =
                picture.get_or_insert_with(|| (refs.start(&slice, &sps, number), slice.clone()));
            for (list, active) in refs
                .lists(&slice, &sps, &current.0)
                .iter()
                .zip(slice.active)
            {
                assert_eq!(list.len(), usize::from(active));
                assert!(list.iter().all(Option::is_some), "{number}: {list:?}");
            }
        }
        let (current, slice) = picture.unwrap();
        if slice.idr {
            base += 100_000;
        }
        counts.push((packet.at, base + current.counts[0]));
        refs.finish(current, &slice, &sps);
        assert!(refs.kept.len() <= usize::from(sps.max_refs));
    }
    (sps, counts)
}

fn hevc_counts(path: &std::path::Path) -> (hevc::Sps, Vec<(i64, i32)>) {
    let (track, packets) = read(path);
    assert_eq!(track.codec, Codec::Hevc);
    let sets = of_hvcc(&track.setup).unwrap();
    let find = |kind: u8| {
        *sets
            .iter()
            .find(|set| hevc_slice::unit_type(set) == kind)
            .unwrap()
    };
    let sps = hevc::Sps::read(find(33)).unwrap();
    let pps = hevc::Pps::read(find(34), &sps).unwrap();
    assert_eq!(hevc::Pps::ids(find(34)), Some((0, sps.id)));
    let mut refs = hevc_refs::Refs::default();
    let (mut counts, mut base) = (Vec::new(), 0);
    for (number, packet) in packets.iter().enumerate() {
        let mut picture = None;
        let mut last = None;
        for unit in units(&packet.data, track.layout).unwrap() {
            if hevc_slice::unit_type(unit) > 31 {
                continue;
            }
            assert_eq!(hevc_slice::set_of(unit), Some(0));
            let slice = hevc_slice::Slice::read(unit, &sps, &pps, last.as_ref()).unwrap();
            if slice.first {
                picture = refs.start(&slice, (unit[1] & 7) - 1, &sps);
                if matches!(slice.unit, 19 | 20) {
                    base += 100_000;
                }
            }
            let (_, set) = picture.as_ref().expect("a picture that can be decoded");
            for (list, active) in set.lists(&slice).iter().zip(slice.active) {
                assert_eq!(list.len(), usize::from(active), "{number}");
                assert!(list.iter().all(Option::is_some), "{number}: {list:?}");
            }
            last = Some(slice);
        }
        let (count, _) = picture.unwrap();
        counts.push((packet.at, base + count));
        refs.finish(number, count);
    }
    (sps, counts)
}

/// The order the stream says is that of the container's times.
fn in_order(mut counts: Vec<(i64, i32)>) {
    counts.sort_unstable();
    assert!(
        counts.is_sorted_by(|a, b| a.0 < b.0 && a.1 < b.1),
        "{counts:?}"
    );
}

#[test]
fn the_headers_of_this_projects_recordings_are_read() {
    let (sps, counts) = h264_counts(&fixture("nvenc/h264_256x144_10f.mp4"));
    assert_eq!(sps.shown, (0, 0, 256, 144));
    assert_eq!(counts.len(), 10);
    in_order(counts);
    let (sps, counts) = hevc_counts(&fixture("nvenc/hevc_256x144_10f.mp4"));
    assert_eq!(sps.shown, (0, 0, 256, 144));
    assert_eq!(counts.len(), 10);
    in_order(counts);
}

#[test]
fn the_headers_of_other_encoders_are_read() {
    let folder = Folder::new("nal");
    let picture = "testsrc2=s=322x184:r=30:d=2";
    let source = ["-f", "lavfi", "-i", picture, "-pix_fmt", "yuv420p"];
    for (name, params) in [
        (
            "main",
            "keyint=20:bframes=3:b-pyramid=normal:ref=4:weightp=2:weightb=1",
        ),
        (
            "deep",
            "keyint=30:bframes=8:b-adapt=2:ref=16:slices=4:direct=temporal",
        ),
        ("matrix", "keyint=30:cqm=jvt:8x8dct=1:open-gop=1"),
        ("plain", "cabac=0:bframes=0:8x8dct=0:weightp=0"),
        ("mbaff", "interlaced=1:bframes=2"),
    ] {
        let path = folder.0.join("a.mp4");
        let args = [&source[..], &["-c:v", "libx264", "-x264-params", params]].concat();
        if ffmpeg(&args, &path) {
            let (sps, counts) = h264_counts(&path);
            println!("H.264 {name}: {} ahead at most", sps.ahead());
            assert_eq!(sps.shown, (0, 0, 322, 184), "{name}");
            assert_eq!(counts.len(), 60, "{name}");
            in_order(counts);
        }
    }
    for (name, params) in [
        ("main", "keyint=20:bframes=4:weightb=1:log-level=none"),
        (
            "open",
            "keyint=20:open-gop=1:b-pyramid=1:slices=3:log-level=none",
        ),
        (
            "lists",
            "scaling-list=default:amp=1:rect=1:tskip=1:log-level=none",
        ),
        (
            "small",
            "ctu=16:wpp=0:sao=0:deblock=-2,1:long-term=1:log-level=none",
        ),
    ] {
        let path = folder.0.join("b.mp4");
        let args = [&source[..], &["-c:v", "libx265", "-x265-params", params]].concat();
        if ffmpeg(&args, &path) {
            let (sps, counts) = hevc_counts(&path);
            println!("HEVC {name}: {} ahead at most", sps.ahead);
            assert_eq!((sps.shown.2, sps.shown.3), (322, 184), "{name}");
            assert_eq!(counts.len(), 60, "{name}");
            in_order(counts);
        }
    }
}

#[test]
fn numbers_of_every_kind_are_read() {
    // 1, 010, 011, 00100, then 0b101 and the end.
    let mut bits = Bits {
        data: vec![0b1010_0110, 0b0100_1011],
        at: 0,
    };
    assert_eq!(bits.ue(), Some(0));
    assert_eq!(bits.se(), Some(1));
    assert_eq!(bits.se(), Some(-1));
    assert_eq!(bits.ue(), Some(3));
    assert!(bits.more());
    assert_eq!(bits.bits(3), Some(5));
    assert!(!bits.more());
    assert_eq!(bits.flag(), Some(true));
    assert_eq!(bits.flag(), None);
}

/// Headers damaged anywhere are refused or read, never a panic.
#[test]
fn damaged_headers_are_survived() {
    let mut seed = 0x9E37_79B9_u32;
    let mut random = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed
    };
    for name in ["nvenc/h264_256x144_10f.mp4", "nvenc/hevc_256x144_10f.mp4"] {
        let (track, packets) = read(&fixture(name));
        for _ in 0..3_000 {
            let mut hurt = |unit: &[u8]| {
                let mut unit = unit[..unit.len().min(200)].to_vec();
                for _ in 0..random() % 3 {
                    let place = random() as usize % unit.len().min(40);
                    unit[place] = random().to_le_bytes()[0];
                }
                unit
            };
            let data = units(&packets[1].data, track.layout).unwrap();
            let slice = hurt(data.last().unwrap());
            if track.codec == Codec::H264 {
                let sets = of_avcc(&track.setup).unwrap();
                let Some(sps) = h264::Sps::read(&hurt(sets[0])) else {
                    continue;
                };
                let _ = sps.ahead();
                if let Some(pps) = h264::Pps::read(&hurt(sets[1]), &sps) {
                    if let Ok(slice) = h264_slice::Slice::read(&slice, &sps, &pps) {
                        let mut refs = h264_refs::Refs::default();
                        for number in 0..3 {
                            let current = refs.start(&slice, &sps, number);
                            let _ = refs.lists(&slice, &sps, &current);
                            refs.finish(current, &slice, &sps);
                        }
                    }
                }
            } else {
                let sets = of_hvcc(&track.setup).unwrap();
                let Some(sps) = hevc::Sps::read(&hurt(sets[1])) else {
                    continue;
                };
                if let Some(pps) = hevc::Pps::read(&hurt(sets[2]), &sps) {
                    if let Some(slice) = hevc_slice::Slice::read(&slice, &sps, &pps, None) {
                        let mut refs = hevc_refs::Refs::default();
                        for number in 0..3 {
                            if let Some((count, set)) = refs.start(&slice, 0, &sps) {
                                let _ = set.lists(&slice);
                                refs.finish(number, count);
                            }
                        }
                    }
                }
            }
        }
    }
}

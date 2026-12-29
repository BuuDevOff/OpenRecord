//! A video file opened for a scene shows the same pictures at the same
//! times whether the graphics card or the processor decodes it (ADR-0432).
//!
//! On a computer without a graphics card, or whose card refuses a file,
//! both readings are the processor's and the test says so.

use std::path::{Path, PathBuf};

use openrecord_application::ports::muxing::Container;

use super::*;
use crate::system_files::tests::support::{ffmpeg, write, Folder};

#[path = "../../../audio/tests/support/process.rs"]
mod process;

/// Small files of this workspace, and whether they are SDR.
const FILES: [(&str, bool); 5] = [
    ("../../tests/fixtures/nvenc/h264_256x144_10f.mp4", true),
    ("../../tests/fixtures/nvenc/hevc_256x144_10f.mp4", true),
    ("tests/fixtures/hdr/hdr10_hevc.mp4", false),
    ("tests/fixtures/hdr/hdr10_av1.mp4", false),
    ("tests/fixtures/hdr/hdr10_vp9.webm", false),
];

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(name)
}

/// The two readings of `path`: the processor's, and the card's when it
/// takes the file.
fn both(path: &Path) -> Option<(MfVideoStream, Option<MfVideoStream>)> {
    let on_the_processor = MfVideoStream::open(path, None).ok()?;
    Some((on_the_processor, MfVideoStream::whole_on_the_card(path)))
}

/// Read a picture of each, which must be the same; `false` at the end, and
/// the refusal when both have the same one.
fn same_next(name: &str, a: &mut MfVideoStream, b: &mut MfVideoStream) -> Result<bool, String> {
    let (a, b) = match (a.next_picture(), b.next_picture()) {
        (Ok(a), Ok(b)) => (a, b),
        (a, b) => {
            let (a, b) = (a.err(), b.err());
            assert_eq!(a, b, "{name}: refused alike");
            return Err(a.unwrap_or_default());
        }
    };
    let (Some(a), Some(b)) = (&a, &b) else {
        assert!(a.is_none() && b.is_none(), "{name}: one ends before");
        return Ok(false);
    };
    assert_eq!(
        (a.at_ns, a.duration_ns, a.frame.size()),
        (b.at_ns, b.duration_ns, b.frame.size()),
        "{name}"
    );
    let (VideoFrame::Cpu { data: a_data, .. }, VideoFrame::Cpu { data: b_data, .. }) =
        (&a.frame, &b.frame)
    else {
        panic!("CPU frames");
    };
    let differ = a_data.iter().zip(&**b_data).filter(|(a, b)| a != b).count();
    assert_eq!(differ, 0, "{name}: bytes that differ at {} ns", a.at_ns);
    Ok(true)
}

/// Read both to the end, go to a few places, and round again. A refusal
/// ends it, as it ends the reading of a scene.
fn same(name: &str, a: &mut MfVideoStream, b: &mut MfVideoStream) -> Result<usize, String> {
    assert_eq!(a.info(), b.info(), "{name}");
    let mut pictures = 0;
    while same_next(name, a, b)? {
        pictures += 1;
    }
    let length = a.info().duration_ns.unwrap_or(0);
    for at in [0, length / 3, length / 2 + 1, length.saturating_mul(2), 0] {
        assert_eq!(a.seek(at), b.seek(at), "{name}: to {at} ns");
        for _ in 0..3 {
            same_next(name, a, b)?;
        }
        let later = at + length / 4;
        a.skip_to(later);
        b.skip_to(later);
        same_next(name, a, b)?;
    }
    Ok(pictures)
}

/// An AV1 file seekable and one that is not, whose pictures too small for
/// some cards make them give up, and an H.264 file whose rows are padded.
fn made(folder: &Folder) -> Vec<(PathBuf, bool)> {
    let mut files = vec![
        folder.file("av1.mp4", &write(Container::Mp4, None)),
        folder.file("av1.mkv", &write(Container::Mkv, None)),
    ];
    let cropped = folder.0.join("cropped.mp4");
    let pattern = "testsrc2=s=854x482:r=30:d=1";
    let x264 = ["-c:v", "libx264", "-pix_fmt", "yuv420p", "-bf", "2"];
    if ffmpeg(
        &[&["-f", "lavfi", "-i", pattern], &x264[..]].concat(),
        &cropped,
    ) {
        files.push(cropped);
    }
    files.into_iter().map(|file| (file, true)).collect()
}

#[test]
fn the_card_gives_the_pictures_of_the_processor() {
    let folder = Folder::new("scene");
    let fixtures = FILES.map(|(file, sdr)| (fixture(file), sdr));
    for (path, sdr) in fixtures.into_iter().chain(made(&folder)) {
        let file = path.file_name().unwrap().to_string_lossy();
        let Some((mut processor, card)) = both(&path) else {
            println!("SKIPPED: {file}: no decoder here");
            continue;
        };
        assert!(sdr || card.is_none(), "{file}: HDR is the processor's");
        let Some(mut card) = card else {
            println!("{file}: the processor decodes it");
            continue;
        };
        let pictures = same(&file, &mut processor, &mut card).unwrap();
        assert!(pictures > 0, "{file}");
        let by = if card.card.is_some() {
            "card"
        } else {
            "processor"
        };
        println!("{file}: {pictures} pictures, the {by} decodes to the end");
    }
}

/// A card that goes away leaves neither a hole nor a repeated picture.
#[test]
fn a_file_goes_on_without_its_card() {
    let path = fixture(FILES[0].0);
    let Some((mut processor, Some(mut card))) = both(&path) else {
        println!("SKIPPED: no graphics card decodes it here");
        return;
    };
    for _ in 0..4 {
        assert_eq!(same_next("before", &mut processor, &mut card), Ok(true));
    }
    card.leave_the_card(None).unwrap();
    assert!(card.card.is_none());
    while same_next("after", &mut processor, &mut card).unwrap() {}

    // Lost between a seek and its picture.
    let Some(mut card) = MfVideoStream::whole_on_the_card(&path) else {
        return;
    };
    for stream in [&mut processor, &mut card] {
        stream.seek(150_000_000).unwrap();
    }
    card.leave_the_card(card.seek_to).unwrap();
    while same_next("sought", &mut processor, &mut card).unwrap() {}

    // Lost while a picture already given is asked to be skipped to.
    let Some(mut card) = MfVideoStream::whole_on_the_card(&path) else {
        return;
    };
    processor.seek(0).unwrap();
    for _ in 0..4 {
        assert_eq!(same_next("before", &mut processor, &mut card), Ok(true));
    }
    card.skip_to(0);
    card.leave_the_card(card.seek_to).unwrap();
    while same_next("not back", &mut processor, &mut card).unwrap() {}
}

/// Every file of the folder `OPENRECORD_CLIPS`, compared.
#[test]
#[ignore = "reads the files of the folder OPENRECORD_CLIPS"]
fn every_file_of_a_folder_is_the_same() {
    let Some(folder) = std::env::var_os("OPENRECORD_CLIPS") else {
        println!("SKIPPED: OPENRECORD_CLIPS names no folder");
        return;
    };
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let Some((mut processor, card)) = both(&path) else {
            println!("{name}: refused");
            continue;
        };
        let Some(mut card) = card else {
            println!("{name}: the processor decodes it");
            continue;
        };
        let pictures = same(&name, &mut processor, &mut card);
        let to_the_end = card.card.is_some();
        println!("{name}: {pictures:?}, on the card to the end: {to_the_end}");
    }
}

/// The file `OPENRECORD_CLIP` in `OPENRECORD_VIEWS` views at its own speed,
/// decoded by the processor, then by the card.
#[test]
#[ignore = "measures the file named by OPENRECORD_CLIP"]
fn what_a_file_in_a_scene_costs() {
    let Some(file) = std::env::var_os("OPENRECORD_CLIP").map(PathBuf::from) else {
        println!("SKIPPED: OPENRECORD_CLIP names no file");
        return;
    };
    let views = std::env::var("OPENRECORD_VIEWS").map_or(1, |views| views.parse().unwrap());
    let mib = || process::private_bytes().unwrap_or(0) >> 20;
    for (name, on_the_card) in [("processor", false), ("card", true)] {
        let open = || {
            let reader = MediaFoundationVideoFiles::new();
            if on_the_card {
                reader.open_for_scene(&file).unwrap()
            } else {
                reader.open(&file).unwrap()
            }
        };
        // One after the other, as the files of a playlist.
        let first_pictures = [(); 3].map(|()| {
            let begun = std::time::Instant::now();
            let _ = open().next_picture().unwrap();
            begun.elapsed()
        });
        println!("{name}: opened and shown in {first_pictures:?}");
        let begun = std::time::Instant::now();
        let busy = process::cpu_time().unwrap_or_default();
        let play = || {
            let mut stream = open();
            let (mut pictures, mut late) = (0, 0);
            while let Some(picture) = stream.next_picture().unwrap() {
                let due = std::time::Duration::from_nanos(picture.at_ns);
                let now = begun.elapsed();
                late += u32::from(now > due + std::time::Duration::from_millis(100));
                pictures += 1;
                std::thread::sleep(due.saturating_sub(now));
            }
            (pictures, late, mib())
        };
        let seen: Vec<(u32, u32, u64)> = std::thread::scope(|scope| {
            let views: Vec<_> = (0..views).map(|_| scope.spawn(play)).collect();
            views.into_iter().map(|view| view.join().unwrap()).collect()
        });
        let busy = process::cpu_time().unwrap_or_default().saturating_sub(busy);
        let share = busy.as_secs_f64() / begun.elapsed().as_secs_f64() * 100.0;
        println!(
            "{name}: {share:.0} % of a core; pictures, late ones and MiB: {seen:?}, {} after",
            mib()
        );
        std::thread::sleep(std::time::Duration::from_secs(12));
        println!("{name}: {} MiB twelve seconds later", mib());
    }
}

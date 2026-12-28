//! Edits written to files: the pictures encoded take the place of those
//! they stand for, the rest is copied, and nothing unfinished stays.

use openrecord_application::cancellation::cancellation_pair;
use openrecord_application::ports::encoding::{PacketFraming, VideoCodec};
use openrecord_media_core::{ColorSpace, FrameRate};

use super::*;
use crate::av1::tests::{obu, TD};
use crate::remux::tests::{av1_file, read};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> (Self, PathBuf, Vec<u8>) {
        let dir =
            std::env::temp_dir().join(format!("openrecord-edit-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let source = dir.join("clip.mp4");
        let bytes = av1_file();
        fs::write(&source, &bytes).unwrap();
        (Self(dir), source, bytes)
    }

    fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(&self.0)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn track(width: u32, height: u32) -> VideoTrackConfig {
    VideoTrackConfig {
        codec: VideoCodec::Av1,
        width,
        height,
        frame_rate: FrameRate::FPS_30,
        timescale: 30,
        codec_config: Some(Bytes::from_static(&[0x81, 0x00, 0x0C, 0x00])),
        color_space: ColorSpace::BT709_SDR,
    }
}

/// The packet of picture `index` of a run, of 40 bytes at least, with the
/// sequence header `header` on the first.
fn packet(index: i64, header: [u8; 3]) -> EncodedPacket {
    let mut data = TD.to_vec();
    if index == 0 {
        data.extend(obu(1, &header));
    }
    data.extend(obu(6, &[0xEE; 40]));
    EncodedPacket {
        video_codec: Some(VideoCodec::Av1),
        framing: PacketFraming::Obu,
        data: Bytes::from(data),
        pts: FrameRate::FPS_30.pts(index),
        dts: FrameRate::FPS_30.pts(index),
        is_keyframe: index == 0,
    }
}

/// The sequence header the file's own packets carry.
const SAME: [u8; 3] = [0xAA, 0xBB, 0xCC];

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

/// Encode every run of `plan` with `track`.
fn encode(plan: &EditPlan, writer: &mut dyn EditWriter, track: &VideoTrackConfig) {
    for run in &plan.stretches {
        writer.stretch(track, &packet(0, SAME)).unwrap();
        for index in 0..run.len() {
            writer
                .push(&packet(i64::try_from(index).unwrap(), SAME))
                .unwrap();
        }
    }
}

/// Keyframes at 0, 1 and 2 s; from 1.2 to 2.5 s.
#[test]
fn an_exact_cut_copies_from_the_next_keyframe_on() {
    let (dir, source, bytes) = Folder::new("exact");
    let part = (ms(1_200), ms(2_500));
    let plan = FileRemuxer.plan_edit(&source, part, Edit::Exact).unwrap();
    assert_eq!((plan.start, plan.end), part);
    assert_eq!(plan.stretches.len(), 1);
    assert_eq!(plan.pictures(), 24, "up to the keyframe at 2 s");
    assert_eq!(plan.stretches[0][0], ms(1_200));

    let mut writer = FileRemuxer.begin(&plan).unwrap();
    encode(&plan, writer.as_mut(), &track(320, 180));
    assert_eq!(
        dir.names(),
        ["clip.cut.mp4", "clip.cut.mp4.pictures", "clip.mp4"]
    );
    let (_keep, cancel) = cancellation_pair();
    let done = writer.finish(&cancel).unwrap();
    assert_eq!(done.output, dir.0.join("clip.cut.mp4"));
    assert_eq!(dir.names(), ["clip.cut.mp4", "clip.mp4"]);
    assert_eq!(fs::read(&source).unwrap(), bytes, "only read");
    let new = fs::read(&done.output).unwrap();
    assert_eq!(done.bytes, new.len() as u64);

    let (old, new) = (whole(&bytes), read(&new));
    let video = &new.tracks[0].samples;
    assert_eq!(video.len(), 39);
    assert!(video[..24]
        .iter()
        .all(|sample| sample.0.ends_with(&[0xEE; 40])));
    let copied = video[24..].iter().map(|sample| &sample.0);
    assert!(copied.eq(old.tracks[0].samples[60..75].iter().map(|sample| &sample.0)));
    let keys: Vec<usize> = (0..39).filter(|at| video[*at].3).collect();
    assert_eq!(keys, [0, 24]);
    // The sound that is heard with it, and what its decoder needs before.
    let heard: usize = new.tracks[1].samples.len();
    assert!((61..=64).contains(&heard), "{heard} packets of sound");
}

/// The source as a classic file, whose samples [`read`] gives.
fn whole(file: &[u8]) -> crate::remux::tests::ReadFile {
    let mut input = std::io::Cursor::new(file);
    let plan = crate::remux::plan_defragment(&mut input).unwrap();
    let mut out = Vec::new();
    crate::remux::write_defragmented(&plan, &mut input, &mut out, &|| false).unwrap();
    read(&out)
}

#[test]
fn a_part_that_starts_at_a_keyframe_encodes_nothing() {
    let (dir, source, bytes) = Folder::new("key");
    let part = (ms(1_000), ms(2_100));
    let plan = FileRemuxer.plan_edit(&source, part, Edit::Exact).unwrap();
    assert_eq!(plan.stretches.len(), 0);
    let (_keep, cancel) = cancellation_pair();
    let done = FileRemuxer.begin(&plan).unwrap().finish(&cancel).unwrap();
    let new = read(&fs::read(&done.output).unwrap());
    let old = whole(&bytes);
    let copied = new.tracks[0].samples.iter().map(|sample| &sample.0);
    assert!(copied.eq(old.tracks[0].samples[30..63].iter().map(|sample| &sample.0)));
    assert_eq!(dir.names(), ["clip.cut.mp4", "clip.mp4"]);
}

#[test]
fn another_configuration_is_refused_before_anything_is_written() {
    let (dir, source, _) = Folder::new("differs");
    let plan = FileRemuxer
        .plan_edit(&source, (ms(1_200), ms(1_500)), Edit::Exact)
        .unwrap();
    let mut writer = FileRemuxer.begin(&plan).unwrap();
    let (same, first) = (track(320, 180), packet(0, SAME));
    let other = packet(0, [0xAA, 0xBB, 0xCD]);
    assert_eq!(writer.stretch(&same, &other), Err(RemuxError::Differs));
    assert_eq!(
        writer.stretch(&track(640, 360), &first),
        Err(RemuxError::Differs)
    );
    assert_eq!(writer.push(&first), Err(RemuxError::Failed), "no run yet");
    // Another encoder can still be tried.
    encode(&plan, writer.as_mut(), &same);
    let (canceller, cancel) = cancellation_pair();
    canceller.cancel();
    assert_eq!(writer.finish(&cancel), Err(RemuxError::Cancelled));
    assert_eq!(dir.names(), ["clip.mp4"]);

    // A picture missing, and a writer given up.
    let mut writer = FileRemuxer.begin(&plan).unwrap();
    writer.stretch(&same, &first).unwrap();
    writer.push(&first).unwrap();
    let (_keep, cancel) = cancellation_pair();
    assert_eq!(writer.finish(&cancel), Err(RemuxError::Failed));
    drop(FileRemuxer.begin(&plan).unwrap());
    assert_eq!(dir.names(), ["clip.mp4"]);
}

#[test]
fn a_whole_edit_has_a_video_of_its_own_beside_the_sound() {
    let (dir, source, bytes) = Folder::new("whole");
    let part = (ms(500), ms(2_500));
    let plan = FileRemuxer.plan_edit(&source, part, Edit::Whole).unwrap();
    assert_eq!((plan.pictures(), plan.stretches.len()), (60, 1));
    let mut writer = FileRemuxer.begin(&plan).unwrap();
    encode(&plan, writer.as_mut(), &track(102, 180));
    let (_keep, cancel) = cancellation_pair();
    let done = writer.finish(&cancel).unwrap();
    assert_eq!(done.output, dir.0.join("clip.vertical.mp4"));

    let edited = fs::read(&done.output).unwrap();
    let new = read(&edited);
    let video = &new.tracks[0];
    assert_eq!(video.samples.len(), 60);
    assert!(video.edits.is_empty(), "it starts with its first picture");
    let sound = &new.tracks[1].samples;
    let old = whole(&bytes);
    let first = old.tracks[1]
        .samples
        .iter()
        .position(|sample| sample.0 == sound[0].0)
        .expect("the sound is copied");
    assert!(first > 0);

    // What it says of itself is what it can be edited by.
    let again = FileRemuxer
        .plan_edit(&done.output, (ms(0), ms(1_000)), Edit::Exact)
        .unwrap();
    assert_eq!((again.video.width, again.video.height), (102, 180));
    assert_eq!(again.stretches.len(), 0);
}

#[test]
fn a_file_that_changed_is_not_edited() {
    let (dir, source, bytes) = Folder::new("changed");
    let plan = FileRemuxer
        .plan_edit(&source, (ms(0), ms(1_000)), Edit::Whole)
        .unwrap();
    // A box more at its end.
    let mut longer = bytes;
    longer.extend([0, 0, 0, 8]);
    longer.extend(b"free");
    fs::write(&source, longer).unwrap();
    assert!(matches!(
        FileRemuxer.begin(&plan).map(|_| ()),
        Err(RemuxError::Changed)
    ));
    assert_eq!(dir.names(), ["clip.mp4"]);
}

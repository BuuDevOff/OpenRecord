//! The clips of a delayed stream saved on a thread of their own: the
//! scheduler goes on at once, the exit waits, and the window is told how
//! each ended.

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use openrecord_application::ports::encoding::{EncodedPacket, PacketFraming, VideoCodec};
use openrecord_application::ports::muxing::{TrackConfig, VideoTrackConfig};
use openrecord_application::ports::recorder::{LocalTime, RecordingContainer, RecordingFolder};
use openrecord_application::ports::volume_space::VolumeSpace;
use openrecord_application::services::live::delay::clip::ClipEnd;
use openrecord_application::services::packet_store::{MemoryMedium, PacketStore, StoreSettings};
use openrecord_application::services::program_output::{
    ProgramLauncher, ProgramOutputs, ProgramPipeline, ProgramRate,
};
use openrecord_application::stand_ins::InMemoryVolumeSpace;
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_media_core::{ColorSpace, FrameRate};

use super::*;

/// Room for a loaded machine.
const LONG: Duration = Duration::from_secs(60);

/// A folder of its own, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "openrecord-delay-clips-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn clips(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(&self.0)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| {
                Path::new(name)
                    .extension()
                    .is_some_and(|kind| kind == "mkv")
            })
            .collect();
        names.sort();
        names
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Folder(Result<PathBuf, String>);

impl RecordingFolder for Folder {
    fn directory(&self) -> Result<PathBuf, String> {
        self.0.clone()
    }

    fn local_time(&self) -> LocalTime {
        LocalTime {
            year: 2026,
            month: 12,
            day: 22,
            hour: 17,
            minute: 0,
            second: 0,
        }
    }

    fn recording_container(&self) -> RecordingContainer {
        RecordingContainer::Matroska
    }
}

struct NoProgram;

impl ProgramLauncher for NoProgram {
    fn setup(&self) -> Result<String, String> {
        Err("none".into())
    }

    fn launch(&self, _rate: ProgramRate) -> Result<ProgramPipeline, String> {
        Err("none".into())
    }
}

fn clips(
    folder: Result<PathBuf, String>,
) -> (DelayClips, Arc<SavesInFlight>, mpsc::Receiver<bool>) {
    let muxer = Arc::new(openrecord_muxing::Muxer::default());
    let saver = ReplaySaver::new(
        Arc::new(ProgramOutputs::new(
            Arc::new(NoProgram),
            Arc::clone(&muxer) as _,
        )),
        Arc::new(Folder(folder)),
        Arc::new(InMemoryVolumeSpace::new(Ok(VolumeSpace {
            available: 1 << 40,
            total: 1 << 41,
        }))),
        muxer,
    );
    let in_flight = Arc::new(SavesInFlight::default());
    let (tell, told) = mpsc::channel();
    let tell = std::sync::Mutex::new(tell);
    let clips = DelayClips::new(
        Arc::new(saver),
        Arc::clone(&in_flight),
        Box::new(move |saved| {
            let _ = tell.lock().unwrap().send(saved);
        }),
    );
    (clips, in_flight, told)
}

/// An OBU of `kind` with a size field.
fn obu(kind: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = vec![(kind << 3) | 0x02, u8::try_from(payload.len()).unwrap()];
    out.extend_from_slice(payload);
    out
}

/// Two seconds of AV1 packets a delay left unseen, in a store the span
/// alone keeps.
fn unseen() -> ClipSpan {
    let (store, mut writer) = PacketStore::new(
        Box::new(MemoryMedium::new(1024 * 1024)),
        StoreSettings::default(),
    );
    let cursor = store.open_cursor(StreamDelay::MAX).unwrap();
    writer
        .begin_epoch(vec![TrackConfig::Video(VideoTrackConfig {
            codec: VideoCodec::Av1,
            width: 160,
            height: 90,
            frame_rate: FrameRate::FPS_30,
            timescale: 30,
            // The av1C record an encoder gives, which the muxers ask for.
            codec_config: Some(vec![0x81, 0x00, 0x0C, 0x00].into()),
            color_space: ColorSpace::BT709_SDR,
        })])
        .unwrap();
    for frame in 0..60 {
        let at = FrameRate::FPS_30.pts(frame);
        let mut data = obu(2, &[]);
        if frame % 30 == 0 {
            data.extend(obu(1, &[0xAA, 0xBB, 0xCC]));
        }
        data.extend(obu(6, &[0x5a; 40]));
        writer
            .append(
                0,
                &EncodedPacket {
                    video_codec: Some(VideoCodec::Av1),
                    framing: PacketFraming::Obu,
                    data: data.into(),
                    pts: at,
                    dts: at,
                    is_keyframe: frame % 30 == 0,
                },
                at,
            )
            .unwrap();
    }
    ClipSpan::new(cursor, 0, ClipEnd::Captured(i64::MAX), None)
}

#[test]
fn a_clip_is_written_off_the_caller_s_thread_and_the_window_is_told() {
    let scratch = Scratch::new("saved");
    let (clips, saves, told) = clips(Ok(scratch.0.clone()));
    clips.save(unseen());
    // The exit waits for it as for a replay.
    saves.wait();
    assert!(told.recv_timeout(LONG).expect("told"), "it was saved");
    assert_eq!(scratch.clips(), ["Delayed 2026-12-22 17-00-00.mkv"]);
    let path = scratch.0.join(&scratch.clips()[0]);
    assert!(std::fs::metadata(path).unwrap().len() > 60 * 40);
}

#[test]
fn a_folder_that_takes_no_file_is_told_as_a_failure() {
    let (clips, saves, told) = clips(Err("The folder is gone.".into()));
    clips.save(unseen());
    saves.wait();
    assert!(!told.recv_timeout(LONG).expect("told"));
}

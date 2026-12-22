//! The muxer the app writes recordings, their split parts and saved
//! replays with: every file it opens is stamped with the time it was
//! opened (ADR-0227), in the MP4 family's `mvhd`, `tkhd` and `mdhd` and
//! in Matroska's `DateUTC`. The clock is read at each open, since one
//! muxer is kept from one recording, or one part, to the next.

use std::time::SystemTime;

use openrecord_muxing::Muxer;

/// A muxer that stamps each file with the time it is opened.
#[must_use]
pub(crate) fn stamped_muxer() -> Muxer {
    Muxer::default().with_clock(SystemTime::now)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use openrecord_application::ports::encoding::{EncodedPacket, PacketFraming, VideoCodec};
    use openrecord_application::ports::muxing::{
        Container, MuxingPort, TrackConfig, VideoTrackConfig,
    };
    use openrecord_media_core::{ColorSpace, FrameRate};
    use openrecord_muxing::scan_matroska;

    use super::stamped_muxer;

    fn video() -> VideoTrackConfig {
        VideoTrackConfig {
            codec: VideoCodec::Av1,
            width: 320,
            height: 180,
            frame_rate: FrameRate::FPS_30,
            timescale: 30,
            codec_config: Some(vec![0x81, 0x00, 0x0C, 0x00].into()),
            color_space: ColorSpace::BT709_SDR,
        }
    }

    /// An AV1 keyframe: a temporal delimiter, a sequence header and a
    /// frame, each a sized OBU.
    fn keyframe() -> EncodedPacket {
        let data = vec![
            0x12, 0x00, 0x0A, 0x03, 0xAA, 0xBB, 0xCC, 0x32, 0x05, 0, 0, 0, 0, 0,
        ];
        EncodedPacket {
            video_codec: Some(VideoCodec::Av1),
            framing: PacketFraming::Obu,
            data: data.into(),
            pts: FrameRate::FPS_30.pts(0),
            dts: FrameRate::FPS_30.pts(0),
            is_keyframe: true,
        }
    }

    /// Each file opened by the app's muxer, here two in a row as a split
    /// recording opens them, carries the time it was opened.
    #[test]
    fn each_file_the_app_writes_carries_the_time_it_was_opened() {
        let dir = std::env::temp_dir().join(format!("openrecord-stamp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let muxer = stamped_muxer();
        for part in 0..2 {
            let path = dir.join(format!("part-{part}.mkv"));
            // DateUTC keeps nanoseconds; a second either side allows for
            // a clock that moved under the test.
            let before = SystemTime::now() - Duration::from_secs(1);
            let file = std::fs::File::create(&path).unwrap();
            let mut writer = muxer
                .open(
                    Container::Mkv,
                    vec![TrackConfig::Video(video())],
                    Box::new(file),
                )
                .unwrap();
            writer.write_packet(0, &keyframe()).unwrap();
            writer.finish().unwrap();
            drop(writer);
            let after = SystemTime::now() + Duration::from_secs(1);
            let created = scan_matroska(&std::fs::read(&path).unwrap())
                .unwrap()
                .created
                .expect("the file is stamped");
            assert!(
                before <= created && created <= after,
                "part {part}: {created:?} outside {before:?} to {after:?}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

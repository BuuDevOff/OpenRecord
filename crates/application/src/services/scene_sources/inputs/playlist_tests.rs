//! Media playlists shown through the scene inputs (ADR-0274), timed by a
//! manual clock, with a fake reader.

use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use openrecord_domain::ids::SourceId;
use openrecord_domain::source::{MediaPlaylist, PlaylistOrder, SourceKind};
use openrecord_media_core::{
    ColorSpace, FrameRate, ManualMediaClock, MediaClock, PixelFormat, Timestamp, VideoFrame,
};

use super::{InputPorts, Inputs};
use crate::ports::program::{
    StillImageLoader, VideoFileInfo, VideoFilePicture, VideoFileReader, VideoFileStream,
};
use crate::services::scene::playlists::{NowPlaying, PlaylistBoard};
use crate::services::scene::SceneService;

const MS: u64 = 1_000_000;

/// No still images here.
struct NoImages;

impl StillImageLoader for NoImages {
    fn load(&self, _: &Path) -> Result<VideoFrame, String> {
        Err("No images here.".to_owned())
    }
}

/// A 2 x 2 BGRA frame whose every pixel's blue byte is `shade`.
fn shaded(shade: u8) -> VideoFrame {
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width: 2,
        height: 2,
        stride: 8,
        data: Arc::from([shade, 0, 0, 255].repeat(4).into_boxed_slice()),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::from_nanos(0),
    }
}

fn shade_of(frame: &VideoFrame) -> u8 {
    let VideoFrame::Cpu { data, .. } = frame else {
        panic!("a CPU frame");
    };
    data[0]
}

/// Files named `<shade>x<pictures>.mp4`: pictures 100 ms apart, picture
/// `i` of shade `shade + i`. One named `<shade>x<pictures>!.mp4` says it is
/// a minute long and fails to read after those pictures. Any other name is
/// refused.
#[derive(Default)]
struct FakeReader {
    opened: Arc<Mutex<Vec<String>>>,
}

struct FakeStream {
    shade: u8,
    pictures: u8,
    next: u8,
    breaks: bool,
}

impl VideoFileReader for FakeReader {
    fn open(&self, path: &Path) -> Result<Box<dyn VideoFileStream>, String> {
        let name = path.to_string_lossy().into_owned();
        self.opened
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(name.clone());
        let breaks = name.ends_with("!.mp4");
        let parsed = name
            .strip_suffix("!.mp4")
            .or_else(|| name.strip_suffix(".mp4"))
            .and_then(|stem| stem.split_once('x'))
            .and_then(|(shade, count)| Some((shade.parse().ok()?, count.parse().ok()?)));
        let Some((shade, pictures)) = parsed else {
            return Err("This system cannot read this kind of file.".to_owned());
        };
        Ok(Box::new(FakeStream {
            shade,
            pictures,
            next: 0,
            breaks,
        }))
    }
}

impl VideoFileStream for FakeStream {
    fn info(&self) -> VideoFileInfo {
        VideoFileInfo {
            width: 2,
            height: 2,
            duration_ns: Some(if self.breaks {
                60_000 * MS
            } else {
                u64::from(self.pictures) * 100 * MS
            }),
            has_audio: false,
        }
    }

    fn next_picture(&mut self) -> Result<Option<VideoFilePicture>, String> {
        if self.next >= self.pictures {
            return if self.breaks {
                Err("The video file could not be read.".to_owned())
            } else {
                Ok(None)
            };
        }
        let index = self.next;
        self.next += 1;
        Ok(Some(VideoFilePicture {
            at_ns: u64::from(index) * 100 * MS,
            duration_ns: Some(100 * MS),
            frame: shaded(self.shade + index),
        }))
    }

    fn seek(&mut self, at_ns: u64) -> Result<(), String> {
        let index = at_ns / (100 * MS);
        self.next = u8::try_from(index)
            .unwrap_or(u8::MAX)
            .min(self.pictures.saturating_sub(1));
        Ok(())
    }
}

struct Rig {
    service: SceneService,
    source: SourceId,
    clock: Arc<ManualMediaClock>,
    board: Arc<PlaylistBoard>,
    inputs: Inputs,
    opened: Arc<Mutex<Vec<String>>>,
}

fn playlist(files: &[&str]) -> MediaPlaylist {
    MediaPlaylist {
        files: files.iter().map(|&file| file.to_owned()).collect(),
        ..MediaPlaylist::default()
    }
}

impl Rig {
    fn new(playlist: MediaPlaylist, reader: Option<FakeReader>) -> Self {
        let service = SceneService::in_memory();
        let scene = service.add_scene(Some("Main")).unwrap();
        let (source, _) = service
            .add_source(scene, SourceKind::MediaPlaylist(playlist), Some("Clips"))
            .unwrap();
        let clock = Arc::new(ManualMediaClock::new());
        let opened = reader
            .as_ref()
            .map_or_else(Arc::default, |reader| Arc::clone(&reader.opened));
        let board = service.playlists();
        let inputs = Inputs::new(InputPorts {
            capture: None,
            capture_unavailable: "No capture here.".into(),
            images: Arc::new(NoImages),
            frame_rate: FrameRate { num: 30, den: 1 },
        })
        .with_clock(Arc::clone(&clock) as Arc<dyn MediaClock>)
        .with_playlists(Arc::clone(&board))
        .with_video_files(reader.map(|fake| Arc::new(fake) as Arc<dyn VideoFileReader>));
        let mut rig = Self {
            service,
            source,
            clock,
            board,
            inputs,
            opened,
        };
        rig.show();
        rig
    }

    fn show(&mut self) {
        self.inputs
            .reconcile(&self.service.snapshot(), &HashSet::from([self.source]));
    }

    fn hide(&mut self) {
        self.inputs
            .reconcile(&self.service.snapshot(), &HashSet::new());
    }

    fn at_ms(&self, ms: u64) {
        self.clock
            .set(Timestamp::from_nanos(i64::try_from(ms * MS).unwrap()))
            .unwrap();
    }

    fn settings(&self) -> MediaPlaylist {
        match self
            .service
            .snapshot()
            .source(self.source)
            .map(|source| source.kind.clone())
        {
            Some(SourceKind::MediaPlaylist(playlist)) => playlist,
            other => panic!("a media playlist, not {other:?}"),
        }
    }

    fn edit(&mut self, change: impl FnOnce(&mut MediaPlaylist)) {
        let mut playlist = self.settings();
        change(&mut playlist);
        self.service
            .set_source_kind(self.source, SourceKind::MediaPlaylist(playlist), None)
            .unwrap();
        self.show();
    }

    fn shade(&self) -> Option<u8> {
        let (frames, infos) = self.inputs.frames();
        infos
            .get(&self.source)
            .map(|info| shade_of(&frames[info.index]))
    }

    fn playing(&self) -> Option<NowPlaying> {
        self.board.now_playing(self.source)
    }

    fn problem(&self) -> Option<String> {
        self.inputs
            .problems()
            .find(|(id, _)| *id == self.source)
            .map(|(_, reason)| reason.to_owned())
    }

    fn opened(&self) -> Vec<String> {
        self.opened
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Poll until `done` holds, for at most ten seconds: the helper
    /// thread may be slow on a loaded machine, never wrong.
    fn poll_until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        self.inputs.poll();
        while !done(self) {
            assert!(Instant::now() < deadline, "waited for {what}");
            std::thread::sleep(Duration::from_millis(2));
            self.inputs.poll();
        }
    }

    /// Move the clock to `ms` and wait for the picture of shade `shade`.
    fn expect_at(&mut self, ms: u64, shade: u8) {
        self.at_ms(ms);
        self.poll_until(&format!("shade {shade} at {ms} ms"), |rig| {
            rig.shade() == Some(shade)
        });
    }
}

#[test]
fn the_files_play_one_after_the_other_on_the_clock() {
    // 10x3 lasts 300 ms, 20x2 200 ms.
    let mut rig = Rig::new(
        playlist(&["10x3.mp4", "20x2.mp4"]),
        Some(FakeReader::default()),
    );
    rig.expect_at(0, 10);
    assert_eq!(
        rig.playing(),
        Some(NowPlaying {
            position: 0,
            item: 0
        })
    );
    rig.expect_at(250, 12);
    rig.expect_at(300, 20);
    assert_eq!(
        rig.playing(),
        Some(NowPlaying {
            position: 1,
            item: 1
        })
    );
    rig.expect_at(450, 21);
    // The list loops: the first file again at 500 ms.
    rig.expect_at(500, 10);
    assert_eq!(rig.playing().map(|playing| playing.position), Some(2));
    assert_eq!(rig.problem(), None);
}

#[test]
fn a_list_that_does_not_loop_keeps_its_last_picture() {
    let mut rig = Rig::new(
        MediaPlaylist {
            looping: false,
            ..playlist(&["10x1.mp4", "20x2.mp4"])
        },
        Some(FakeReader::default()),
    );
    rig.expect_at(250, 21);
    rig.at_ms(5_000);
    rig.inputs.poll();
    std::thread::sleep(Duration::from_millis(20));
    rig.inputs.poll();
    assert_eq!(rig.shade(), Some(21));
    assert_eq!(rig.playing().map(|playing| playing.item), Some(1));
    assert_eq!(rig.opened().len(), 2, "no file opened past the end");
}

#[test]
fn a_file_that_cannot_be_played_is_skipped() {
    let mut rig = Rig::new(
        playlist(&["10x1.mp4", "broken.avi", "30x1.mp4"]),
        Some(FakeReader::default()),
    );
    rig.expect_at(0, 10);
    // The broken file takes no time: the third plays after the first.
    rig.expect_at(100, 30);
    assert_eq!(
        rig.playing(),
        Some(NowPlaying {
            position: 2,
            item: 2
        })
    );
    assert_eq!(rig.problem(), None);
}

#[test]
fn the_file_after_one_that_breaks_part_way_starts_from_its_beginning() {
    let mut rig = Rig::new(
        playlist(&["10x5!.mp4", "20x5.mp4"]),
        Some(FakeReader::default()),
    );
    rig.expect_at(400, 14);
    // The first file broke off after 500 ms: the second starts there.
    rig.expect_at(500, 20);
    assert_eq!(rig.playing().map(|playing| playing.position), Some(1));
    rig.expect_at(750, 22);
    rig.expect_at(1_000, 10);
}

#[test]
fn a_looping_list_of_files_that_all_break_near_their_end_goes_on() {
    let mut rig = Rig::new(
        playlist(&["10x2!.mp4", "20x2!.mp4"]),
        Some(FakeReader::default()),
    );
    for (ms, shade) in [(0, 10), (200, 20), (400, 10), (600, 20), (800, 10)] {
        rig.expect_at(ms, shade);
    }
    assert_eq!(rig.problem(), None);
}

#[test]
fn a_list_resumed_into_a_file_that_is_gone_starts_the_next_from_its_beginning() {
    let clock = ManualMediaClock::new();
    let reader: Arc<dyn VideoFileReader> = Arc::new(FakeReader::default());
    // Resumed 30 s into a file that cannot be opened any more.
    let into_ns = 30_000 * MS;
    let mut player = super::PlaylistPlayer::open(
        &playlist(&["gone.avi", "20x5.mp4"]),
        clock.now(),
        0,
        into_ns,
        Some(&reader),
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    while player.frame().is_none() {
        assert!(Instant::now() < deadline, "waited for a picture");
        std::thread::sleep(Duration::from_millis(2));
        player.poll(clock.now());
    }
    // The helper hands over what is due: still the first picture once it
    // had the time to send more.
    std::thread::sleep(Duration::from_millis(50));
    player.poll(clock.now());
    assert_eq!(player.frame().map(shade_of), Some(20));
}

#[test]
fn a_list_of_files_that_cannot_be_played_says_why() {
    let mut rig = Rig::new(playlist(&["a.avi", "b.avi"]), Some(FakeReader::default()));
    rig.poll_until("the problem", |rig| rig.problem().is_some());
    assert_eq!(
        rig.problem().as_deref(),
        Some("None of the playlist's videos can be played. This system cannot read this kind of file.")
    );
    assert_eq!(rig.shade(), None);
    let mut one = Rig::new(playlist(&["a.avi"]), Some(FakeReader::default()));
    one.poll_until("the problem", |rig| rig.problem().is_some());
    assert_eq!(
        one.problem().as_deref(),
        Some("This system cannot read this kind of file.")
    );
}

#[test]
fn an_empty_list_or_a_build_without_a_reader_says_so() {
    let empty = Rig::new(MediaPlaylist::default(), Some(FakeReader::default()));
    assert_eq!(
        empty.problem().as_deref(),
        Some("Add videos to the playlist.")
    );
    let unread = Rig::new(playlist(&["10x1.mp4"]), None);
    assert_eq!(
        unread.problem().as_deref(),
        Some("Video files are not played in this build.")
    );
}

#[test]
fn next_and_previous_jump_to_the_cued_position_in_place() {
    let mut rig = Rig::new(
        playlist(&["10x5.mp4", "20x5.mp4", "30x5.mp4"]),
        Some(FakeReader::default()),
    );
    rig.expect_at(100, 11);
    let settings = rig.settings();
    let next = settings.next_cue(rig.playing().unwrap().position).unwrap();
    rig.edit(|playlist| playlist.cue = next);
    // The picture shown stays until the cued file's first one comes.
    assert_eq!(rig.shade(), Some(11));
    rig.poll_until("the next file", |rig| rig.shade() == Some(20));
    assert_eq!(
        rig.playing(),
        Some(NowPlaying {
            position: 1,
            item: 1
        })
    );
    rig.expect_at(250, 21);
    let previous = rig
        .settings()
        .previous_cue(rig.playing().unwrap().position)
        .unwrap();
    rig.edit(|playlist| playlist.cue = previous);
    rig.poll_until("the first file again", |rig| rig.shade() == Some(10));
    assert_eq!(rig.playing().map(|playing| playing.position), Some(0));
}

#[test]
fn a_paused_list_keeps_its_picture_and_plays_on_from_there() {
    let mut rig = Rig::new(
        playlist(&["10x20.mp4", "40x5.mp4"]),
        Some(FakeReader::default()),
    );
    rig.expect_at(200, 12);
    let opened = rig.opened().len();
    rig.edit(|playlist| playlist.paused = true);
    rig.at_ms(2_000);
    rig.inputs.poll();
    assert_eq!(rig.shade(), Some(12));
    rig.edit(|playlist| playlist.paused = false);
    assert_eq!(rig.opened().len(), opened, "paused and played in place");
    rig.expect_at(2_100, 13);
}

#[test]
fn a_list_that_does_not_restart_goes_on_from_where_it_was() {
    let mut rig = Rig::new(
        MediaPlaylist {
            restart_on_activate: false,
            ..playlist(&["10x5.mp4", "20x5.mp4"])
        },
        Some(FakeReader::default()),
    );
    rig.expect_at(700, 22);
    rig.hide();
    assert_eq!(rig.playing(), None, "nothing plays while hidden");
    rig.at_ms(10_000);
    rig.show();
    rig.poll_until("the same picture", |rig| rig.shade() == Some(22));
    assert_eq!(rig.playing().map(|playing| playing.position), Some(1));
    rig.expect_at(10_100, 23);

    let mut restarting = Rig::new(
        playlist(&["10x5.mp4", "20x5.mp4"]),
        Some(FakeReader::default()),
    );
    restarting.expect_at(700, 22);
    restarting.hide();
    restarting.at_ms(10_000);
    restarting.show();
    restarting.poll_until("the start", |rig| rig.shade() == Some(10));
}

#[test]
fn a_list_edited_while_hidden_goes_on_with_the_file_it_was_playing() {
    let mut rig = Rig::new(
        MediaPlaylist {
            restart_on_activate: false,
            ..playlist(&["10x5.mp4", "20x5.mp4"])
        },
        Some(FakeReader::default()),
    );
    // In the second file of the second pass. The first pass, which a slow
    // helper is still delivering, has the same picture.
    rig.at_ms(1_700);
    rig.poll_until("the second pass", |rig| {
        rig.shade() == Some(22) && rig.playing().is_some_and(|now| now.position == 3)
    });
    rig.hide();
    // A list that ends has no second pass: it goes on in its only one.
    let mut settings = rig.settings();
    settings.looping = false;
    settings.files.insert(0, "40x5.mp4".into());
    rig.service
        .set_source_kind(rig.source, SourceKind::MediaPlaylist(settings), None)
        .unwrap();
    rig.show();
    rig.poll_until("the same picture", |rig| rig.shade() == Some(22));
    let place = NowPlaying {
        position: 2,
        item: 2,
    };
    assert_eq!(rig.playing(), Some(place));

    // Next or Previous asked for meanwhile, from another view.
    rig.hide();
    let mut settings = rig.settings();
    settings.cue = settings.previous_cue(1).unwrap();
    rig.service
        .set_source_kind(rig.source, SourceKind::MediaPlaylist(settings), None)
        .unwrap();
    rig.show();
    rig.poll_until("the cued file", |rig| rig.shade() == Some(40));
}

#[test]
fn a_shuffled_list_plays_the_order_of_its_seed() {
    let files = ["10x1.mp4", "20x1.mp4", "30x1.mp4", "40x1.mp4", "50x1.mp4"];
    let shuffled = MediaPlaylist {
        order: PlaylistOrder::Shuffled { seed: 1234 },
        ..playlist(&files)
    };
    let expected: Vec<u8> = (0..5)
        .map(|position| [10, 20, 30, 40, 50][shuffled.item_at(position).unwrap()])
        .collect();
    assert_ne!(expected, [10, 20, 30, 40, 50], "a shuffled order");
    let mut rig = Rig::new(shuffled, Some(FakeReader::default()));
    for (position, shade) in (0_u64..).zip(&expected) {
        rig.expect_at(position * 100, *shade);
    }
}

#[test]
fn an_edited_list_goes_on_with_the_file_playing() {
    let mut rig = Rig::new(
        playlist(&["10x5.mp4", "20x5.mp4"]),
        Some(FakeReader::default()),
    );
    rig.expect_at(720, 22);
    // The helper reads ahead into the first file of the next pass.
    rig.poll_until("the read ahead", |rig| rig.opened().len() == 3);
    // Nothing of what plays depends on this switch.
    rig.edit(|playlist| playlist.restart_on_activate = false);
    rig.expect_at(730, 22);
    assert_eq!(rig.opened().len(), 3);

    rig.edit(|playlist| playlist.files.insert(0, "40x5.mp4".into()));
    assert_eq!(rig.shade(), Some(22));
    // Next and Previous count from its new place at once.
    let place = NowPlaying {
        position: 2,
        item: 2,
    };
    assert_eq!(rig.playing(), Some(place));
    rig.expect_at(810, 23);
    assert_eq!(rig.playing(), Some(place));
    // Edited twice in a row, before the new list is read.
    rig.edit(|playlist| playlist.files.push("60x5.mp4".into()));
    rig.edit(|playlist| playlist.files.swap(0, 1));
    assert_eq!(rig.shade(), Some(23));
    rig.expect_at(910, 24);
    rig.expect_at(1_000, 60);
    rig.expect_at(1_500, 10);
}

#[test]
fn a_list_that_ended_goes_on_with_what_is_added_or_loops() {
    let once = MediaPlaylist {
        looping: false,
        ..playlist(&["10x2.mp4"])
    };
    let ended = |rig: &Rig| {
        rig.inputs.entries.values().all(|input| match &input.state {
            super::State::Playlist(player) => player.ended(),
            _ => false,
        })
    };
    let mut rig = Rig::new(once, Some(FakeReader::default()));
    rig.expect_at(9_000, 11);
    rig.poll_until("the end", ended);
    rig.edit(|playlist| playlist.files.insert(0, "50x2.mp4".into()));
    assert_eq!(rig.shade(), Some(11), "nothing comes after it");
    rig.edit(|playlist| playlist.files.push("30x2.mp4".into()));
    rig.poll_until("the added file", |rig| rig.shade() == Some(30));
    rig.expect_at(9_100, 31);
    rig.at_ms(20_000);
    rig.poll_until("the end again", ended);
    rig.edit(|playlist| playlist.looping = true);
    assert_eq!(rig.shade(), Some(31));
    rig.poll_until("the first file", |rig| rig.shade() == Some(50));
}

#[test]
fn a_list_emptied_on_air_shows_nothing_and_says_why() {
    let mut rig = Rig::new(playlist(&["10x5.mp4"]), Some(FakeReader::default()));
    rig.expect_at(100, 11);
    rig.edit(|playlist| playlist.files.clear());
    rig.inputs.poll();
    assert_eq!(
        rig.problem().as_deref(),
        Some("Add videos to the playlist.")
    );
    assert_eq!(rig.shade(), None, "the picture of the file taken off");
    assert_eq!(rig.playing(), None);
}

#[test]
fn a_list_without_a_video_left_shows_nothing_and_says_why() {
    let mut rig = Rig::new(playlist(&["10x5.mp4"]), Some(FakeReader::default()));
    rig.expect_at(100, 11);
    rig.edit(|playlist| playlist.files = vec!["a.avi".into()]);
    rig.poll_until("the problem", |rig| rig.problem().is_some());
    assert_eq!(rig.shade(), None);
}

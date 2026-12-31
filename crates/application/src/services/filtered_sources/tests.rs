//! The filtered pictures with a plugin made of a function, which answers
//! when the test lets it.

use std::sync::atomic::AtomicBool;

use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp};

use super::*;
use crate::ports::plugin_filters::{FilterRefusal, RgbaPicture};

const PATIENT: Duration = Duration::from_secs(30);

/// Adds one to the first byte of each picture.
#[derive(Debug, Default)]
struct Fake {
    /// The number of its process, `None` when off.
    run: Mutex<Option<u64>>,
    /// Its answers wait while this is set.
    held: AtomicBool,
    /// The first byte of each picture handed over.
    handed: Mutex<Vec<u8>>,
    ended: Mutex<Vec<u32>>,
    late: AtomicU32,
}

impl PluginFilters for Fake {
    fn filters(&self) -> Vec<PluginSoundSource> {
        Vec::new()
    }

    fn filtering(&self, _: &PluginId) -> Option<u64> {
        *lock(&self.run)
    }

    fn filter(
        &self,
        plugin: &PluginId,
        _: u32,
        mut picture: RgbaPicture,
        _: Duration,
        _: Duration,
    ) -> Result<RgbaPicture, FilterRefusal> {
        lock(&self.handed).push(picture.rgba[0]);
        while self.held.load(Ordering::Acquire) {
            if self.filtering(plugin).is_none() {
                return Err(FilterRefusal::NotRunning);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        picture.rgba[0] += 1;
        Ok(picture)
    }

    fn end_filter(&self, _: &PluginId, place: u32) {
        lock(&self.ended).push(place);
    }

    fn count_late_filter(&self, _: &PluginId) {
        self.late.fetch_add(1, Ordering::Relaxed);
    }
}

/// Reads a texture that is a number.
#[derive(Debug)]
struct Card;

impl CardPictures for Card {
    fn reader(&self) -> Box<dyn CardReader> {
        Box::new(Self)
    }
}

impl CardReader for Card {
    fn read(&mut self, frame: &VideoFrame) -> Option<VideoFrame> {
        let VideoFrame::Gpu { handle, .. } = frame else {
            return None;
        };
        handle.downcast_ref::<u8>().map(|value| picture(*value))
    }
}

fn picture(value: u8) -> VideoFrame {
    VideoFrame::Cpu {
        format: PixelFormat::Rgba8,
        width: 1,
        height: 1,
        stride: 4,
        data: Arc::from([value, 0, 0, 255]),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::from_nanos(0),
    }
}

fn texture(value: u8) -> VideoFrame {
    VideoFrame::Gpu {
        format: PixelFormat::Bgra8,
        width: 1,
        height: 1,
        handle: GpuTextureHandle::new("test", Arc::new(value)),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::from_nanos(0),
    }
}

fn first_byte(frame: Option<VideoFrame>) -> Option<u8> {
    match frame? {
        VideoFrame::Cpu { data, .. } => Some(data[0]),
        VideoFrame::Gpu { .. } => None,
    }
}

fn key(plugins: &[&str]) -> FilteredKey {
    FilteredKey {
        opened: 1,
        source: SourceId::from_raw(5),
        plugins: plugins
            .iter()
            .map(|id| PluginId::parse(id).unwrap())
            .collect(),
    }
}

fn running() -> Arc<Fake> {
    let fake = Arc::new(Fake::default());
    *lock(&fake.run) = Some(1);
    fake
}

/// Ask `view` as it would at each round, until it shows `wanted`.
fn until(view: &FilterView, key: &FilteredKey, frame: &VideoFrame, wanted: Option<u8>) {
    let deadline = Instant::now() + PATIENT;
    loop {
        let shown = first_byte(view.show(key, frame));
        if shown == wanted {
            return;
        }
        assert!(Instant::now() < deadline, "{shown:?} and not {wanted:?}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_source_is_shown_as_it_is_until_its_filtered_picture_comes_and_once_each() {
    let fake = running();
    let sources = FilteredSources::new(fake.clone(), None);
    let (view, key) = (sources.view(false), key(&["org.example.one"]));
    fake.held.store(true, Ordering::Release);
    let still = picture(10);
    assert!(view.show(&key, &still).is_none());
    fake.held.store(false, Ordering::Release);
    until(&view, &key, &still, Some(11));
    for _ in 0..20 {
        assert_eq!(first_byte(view.show(&key, &still)), Some(11));
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(*lock(&fake.handed), [10], "a still picture, filtered once");
    // Two plugins one after the other.
    let both = FilteredKey {
        plugins: self::key(&["org.example.one", "org.example.two"]).plugins,
        ..key
    };
    until(&view, &both, &still, Some(12));
}

#[test]
fn one_picture_is_on_its_way_and_the_next_is_the_newest() {
    let fake = running();
    let sources = FilteredSources::new(fake.clone(), None);
    let (view, key) = (sources.view(false), key(&["org.example.one"]));
    until(&view, &key, &picture(10), Some(11));
    fake.held.store(true, Ordering::Release);
    for value in [20, 30, 40] {
        // Meanwhile the last filtered one stays.
        assert_eq!(first_byte(view.show(&key, &picture(value))), Some(11));
    }
    fake.held.store(false, Ordering::Release);
    until(&view, &key, &picture(50), Some(51));
    let handed = lock(&fake.handed).clone();
    assert_eq!(handed[..2], [10, 20]);
    assert!(!handed.contains(&30) && !handed.contains(&40), "{handed:?}");
}

#[test]
fn a_filter_that_is_late_is_left_out_until_it_answers() {
    let fake = running();
    let sources = FilteredSources::new(fake.clone(), None);
    let (view, key) = (sources.view(false), key(&["org.example.one"]));
    until(&view, &key, &picture(10), Some(11));
    let plugin = &key.plugins[0];
    assert_eq!(
        sources.standing(key.source, plugin),
        Some(FilterStanding::Filtering)
    );
    fake.held.store(true, Ordering::Release);
    let (next, asked) = (picture(20), Instant::now());
    until(&view, &key, &next, None);
    assert!(asked.elapsed() >= LATE_AFTER);
    assert!(view.show(&key, &next).is_none());
    assert_eq!(
        sources.standing(key.source, plugin),
        Some(FilterStanding::Late)
    );
    assert_eq!(fake.late.load(Ordering::Relaxed), 1, "counted once");
    fake.held.store(false, Ordering::Release);
    until(&view, &key, &next, Some(21));
}

#[test]
fn a_plugin_that_is_off_costs_nothing_and_comes_back() {
    let fake = running();
    let sources = FilteredSources::new(fake.clone(), None);
    let (view, key) = (sources.view(false), key(&["org.example.one"]));
    let still = picture(10);
    *lock(&fake.run) = None;
    assert!(view.show(&key, &still).is_none());
    assert_eq!(lock(&sources.shared.slots).len(), 0, "no thread, no slot");

    *lock(&fake.run) = Some(1);
    until(&view, &key, &still, Some(11));
    // Off, the source is as it was at once; on, it is filtered again.
    *lock(&fake.run) = None;
    assert!(view.show(&key, &still).is_none());
    assert_eq!(sources.standing(key.source, &key.plugins[0]), None);
    *lock(&fake.run) = Some(2);
    until(&view, &key, &still, Some(11));
    assert_eq!(*lock(&fake.handed), [10, 10]);
}

#[test]
fn views_share_one_picture_and_the_one_on_air_leads() {
    let fake = running();
    let sources = FilteredSources::new(fake.clone(), None);
    let key = key(&["org.example.one"]);
    let (preview, program) = (sources.view(false), sources.view(true));
    let (of_preview, of_program) = (picture(10), picture(60));
    until(&preview, &key, &of_preview, Some(11));
    until(&program, &key, &of_program, Some(61));
    for _ in 0..20 {
        assert_eq!(first_byte(preview.show(&key, &of_preview)), Some(61));
        assert_eq!(first_byte(program.show(&key, &of_program)), Some(61));
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(*lock(&fake.handed), [10, 60]);
    // The program stops: the preview leads again.
    drop(program);
    until(&preview, &key, &of_preview, Some(11));
}

#[test]
fn a_picture_on_the_card_is_read_or_shown_as_it_is() {
    let key = key(&["org.example.one"]);
    let sources = FilteredSources::new(running(), Some(Arc::new(Card)));
    until(&sources.view(true), &key, &texture(30), Some(31));

    let fake = running();
    let sources = FilteredSources::new(fake.clone(), None);
    let (view, frame) = (sources.view(true), texture(30));
    let deadline = Instant::now() + PATIENT;
    while sources.standing(key.source, &key.plugins[0]) != Some(FilterStanding::Unreadable) {
        assert!(view.show(&key, &frame).is_none());
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(lock(&fake.handed).len(), 0);
    assert_eq!(
        fake.late.load(Ordering::Relaxed),
        0,
        "not the plugin's doing"
    );
}

#[test]
fn a_texture_goes_back_as_soon_as_it_is_read() {
    let sources = FilteredSources::new(running(), Some(Arc::new(Card)));
    let (view, key) = (sources.view(true), key(&["org.example.one"]));
    let texture = Arc::new(7_u8);
    let frame = VideoFrame::Gpu {
        format: PixelFormat::Bgra8,
        width: 1,
        height: 1,
        handle: GpuTextureHandle::new("test", Arc::clone(&texture)),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::from_nanos(0),
    };
    until(&view, &key, &frame, Some(8));
    drop(frame);
    assert_eq!(Arc::strong_count(&texture), 1);
}

#[test]
fn a_source_nobody_shows_is_let_go_and_its_plugin_told() {
    let fake = running();
    let kept_for = Duration::from_millis(50);
    let sources = FilteredSources::keeping(kept_for, fake.clone(), None);
    let (view, key) = (sources.view(false), key(&["org.example.one"]));
    until(&view, &key, &picture(10), Some(11));
    // On a busy computer the rounds above may have been further apart
    // than a slot is kept: it was let go and made again, under the next
    // number. Every number given is let go, once and in order.
    let deadline = Instant::now() + PATIENT;
    let given = loop {
        let given = sources.shared.places.load(Ordering::Relaxed);
        let gone = lock(&sources.shared.slots).is_empty();
        if gone && lock(&fake.ended).len() == given as usize {
            break given;
        }
        assert!(Instant::now() < deadline, "never let go");
        std::thread::sleep(Duration::from_millis(5));
    };
    assert!(given >= 1);
    assert_eq!(*lock(&fake.ended), (0..given).collect::<Vec<u32>>());
    // Shown again, it is filtered again, under another number.
    until(&view, &key, &picture(20), Some(21));
}

#[test]
fn a_plugin_that_stops_lets_its_thread_end_while_the_source_is_shown() {
    let fake = running();
    let sources = FilteredSources::keeping(Duration::from_millis(50), fake.clone(), None);
    let (view, key) = (sources.view(false), key(&["org.example.one"]));
    until(&view, &key, &picture(10), Some(11));
    assert!(view.runs(&key));
    *lock(&fake.run) = None;
    assert!(!view.runs(&key));
    // The view goes on asking at each round, as it does for a source
    // still shown.
    let deadline = Instant::now() + PATIENT;
    while !lock(&sources.shared.slots).is_empty() {
        assert!(view.show(&key, &picture(10)).is_none());
        assert!(
            Instant::now() < deadline,
            "the slot of a stopped plugin stays"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(view.show(&key, &picture(10)).is_none());
    assert!(
        lock(&sources.shared.slots).is_empty(),
        "none is made for it"
    );
}

//! The sound of a clip on a fake listening device (ADR-0354): what the
//! device gets, where the ear is, and that the device's thread neither
//! allocates nor frees. No hardware, no file.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::ports::audio::{AudioDeviceBackend, AudioFlow, StreamEnd};
use openrecord_application::ports::audio_engine::{AudioFileDecoder, DecodedAudio};
use openrecord_application::ports::clip_player::{ClipSound, ClipSounds, SoundClock};
use openrecord_audio::testing::fake_backend::{default_format, FakeDeviceBackend, FakeRender};
use openrecord_audio::ClipSoundPlayer;

struct CountingAllocator;

static TOUCHED: AtomicU64 = AtomicU64::new(0);

thread_local! {
    // Const-initialised and without a destructor: reading it never
    // allocates, so the allocator can consult it.
    static ARMED: Cell<bool> = const { Cell::new(false) };
}

fn count() {
    if ARMED.try_with(Cell::get).unwrap_or(false) {
        TOUCHED.fetch_add(1, Ordering::Relaxed);
    }
}

// SAFETY: every call is passed to the system allocator unchanged.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count();
        // SAFETY: the caller's guarantees are passed on.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        count();
        // SAFETY: the caller's guarantees are passed on.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

/// A file whose left samples count frames in thousandths of a second and
/// whose right samples are half of full scale.
struct Files {
    frames: u64,
}

struct Counting {
    at: u64,
    frames: u64,
}

impl AudioFileDecoder for Files {
    fn open(&self, path: &Path) -> Result<Box<dyn DecodedAudio>, String> {
        if path == Path::new("silent.mp4") {
            return Err("This file has no sound.".to_owned());
        }
        Ok(Box::new(Counting {
            at: 0,
            frames: self.frames,
        }))
    }
}

/// The left sample of `frame`.
#[allow(clippy::cast_precision_loss)]
fn left(frame: u64) -> f32 {
    frame as f32 / 1_000_000.0
}

impl DecodedAudio for Counting {
    fn read(&mut self, out: &mut [f32]) -> Result<usize, String> {
        let mut read = 0;
        for frame in out.as_chunks_mut::<2>().0 {
            if self.at >= self.frames {
                break;
            }
            frame.copy_from_slice(&[left(self.at), 0.5]);
            self.at += 1;
            read += 1;
        }
        Ok(read)
    }

    fn seek(&mut self, frame: u64) -> Result<(), String> {
        self.at = frame.min(self.frames);
        Ok(())
    }
}

/// Frames the fake device holds.
const BUFFER: u32 = 1_920;

fn device() -> FakeDeviceBackend {
    let devices = FakeDeviceBackend::new();
    let mut format = default_format(48_000, 2);
    format.buffer_frames = BUFFER;
    devices.add_endpoint("speakers", "Speakers", AudioFlow::Render, format);
    devices.set_default("speakers");
    devices
}

fn sound(devices: &FakeDeviceBackend, frames: u64) -> Box<dyn ClipSound> {
    let devices: Arc<dyn AudioDeviceBackend> = Arc::new(devices.clone());
    ClipSoundPlayer::new(devices, Arc::new(Files { frames }))
        .open(Path::new("clip.mp4"))
        .unwrap()
}

fn render(devices: &FakeDeviceBackend) -> FakeRender {
    let mut running = devices.running_renders();
    assert_eq!(running.len(), 1);
    running.remove(0)
}

/// Ask the device for `frames` frames, once that many are ready.
fn pull(render: &FakeRender, frames: u32) -> Vec<f32> {
    let mut all = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(10);
    while all.len() < frames as usize * 2 {
        let mut out = vec![0.0; frames as usize * 2 - all.len()];
        let filled = render.pull_into(&mut out) as usize;
        all.extend_from_slice(&out[..filled * 2]);
        assert!(Instant::now() < deadline, "only {} samples", all.len());
        if filled == 0 {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    all
}

fn heard_ns(sound: &dyn ClipSound) -> u64 {
    match sound.clock() {
        SoundClock::At(at) => at,
        other => panic!("{other:?}"),
    }
}

#[test]
fn it_plays_from_the_time_asked_for_without_a_click_or_a_gap() {
    let devices = device();
    let mut sound = sound(&devices, 48_000 * 5);
    assert!(devices.renders().is_empty(), "no device before Play");
    sound.play(1_000_000_000).unwrap();
    assert_eq!(sound.clock(), SoundClock::Starting);
    let out = pull(&render(&devices), 96_000);
    // The gain rises over the first 480 frames.
    assert!(out[1] < 0.01);
    assert!(out
        .chunks(2)
        .zip(out.chunks(2).skip(1))
        .all(|(a, b)| { (b[1] - a[1]).abs() < 0.002 }));
    for (index, frame) in out.chunks(2).enumerate().skip(480) {
        let expected = left(48_000 + index as u64);
        assert!((frame[0] - expected).abs() < 1e-6, "frame {index}");
        assert!((frame[1] - 0.5).abs() < 1e-6);
    }
    sound.pause();
    assert!(devices.running_renders().is_empty());
    assert_eq!(sound.clock(), SoundClock::Over);
    // Again, from elsewhere, on a new stream.
    sound.play(0).unwrap();
    let out = pull(&render(&devices), 1_000);
    assert!((out[999 * 2] - left(999)).abs() < 1e-6);
    drop(sound);
    assert!(devices.running_renders().is_empty());
}

#[test]
fn the_ear_is_behind_the_device_by_what_it_holds() {
    let devices = device();
    let mut sound = sound(&devices, 48_000 * 5);
    sound.play(2_000_000_000).unwrap();
    let render = render(&devices);
    pull(&render, BUFFER);
    // The first frame starts to be heard now, and time goes on.
    let first = heard_ns(sound.as_ref());
    assert!(first >= 2_000_000_000, "{first}");
    // 40 ms are given: the ear never goes past them.
    std::thread::sleep(Duration::from_millis(80));
    assert_eq!(heard_ns(sound.as_ref()), 2_040_000_000);
    // Given 10 ms more, it is at most at their end.
    pull(&render, 480);
    assert!(heard_ns(sound.as_ref()) <= 2_050_000_000);
}

#[test]
fn the_sound_is_over_at_its_end_when_the_device_goes_and_past_the_end() {
    let devices = device();
    let mut sound = sound(&devices, 4_800);
    sound.play(0).unwrap();
    let first = render(&devices);
    pull(&first, 4_800);
    let deadline = Instant::now() + Duration::from_secs(10);
    while sound.clock() != SoundClock::Over {
        assert!(Instant::now() < deadline, "{:?}", sound.clock());
        let _ = first.pull(480);
        std::thread::sleep(Duration::from_millis(1));
    }
    sound.play(0).unwrap();
    render(&devices).end(StreamEnd::DeviceLost);
    assert_eq!(sound.clock(), SoundClock::Over);
    // Nothing to hear there: no device is opened.
    let opened = devices.renders().len();
    sound.play(60_000_000_000).unwrap();
    assert_eq!(sound.clock(), SoundClock::Over);
    assert_eq!(devices.renders().len(), opened);
}

#[test]
fn a_device_that_cannot_be_opened_is_said_and_can_be_tried_again() {
    let none = FakeDeviceBackend::new();
    assert_eq!(
        sound(&none, 48_000).play(0),
        Err("No listening device was found.".to_owned())
    );
    let devices = device();
    let mut sound = sound(&devices, 48_000);
    devices.fail_next_opens(1);
    assert_eq!(
        sound.play(0),
        Err("The listening device could not be opened.".to_owned())
    );
    sound.play(0).unwrap();
    let files = ClipSoundPlayer::new(Arc::new(devices), Arc::new(Files { frames: 1 }));
    assert_eq!(
        files.open(Path::new("silent.mp4")).unwrap_err(),
        "This file has no sound."
    );
}

#[test]
fn the_volume_changes_without_a_click() {
    let devices = device();
    let mut sound = sound(&devices, 48_000 * 5);
    sound.set_volume(0.25);
    sound.play(0).unwrap();
    let render = render(&devices);
    let out = pull(&render, 1_000);
    assert!((out[999 * 2 + 1] - 0.125).abs() < 1e-6);
    sound.set_volume(0.0);
    let out = pull(&render, 1_000);
    assert!(out[1] > 0.12, "it goes down, it is not cut");
    assert!(out[999 * 2 + 1].abs() < 1e-6);
    sound.set_volume(f32::NAN);
    assert!(pull(&render, 10).iter().all(|sample| sample.is_finite()));
}

#[test]
fn the_device_thread_neither_allocates_nor_frees() {
    let devices = device();
    let mut sound = sound(&devices, 24_000);
    sound.play(0).unwrap();
    let render = render(&devices);
    let mut out = vec![0.0; 480 * 2];
    // Through the end of the sound and past it.
    for _ in 0..100 {
        ARMED.with(|armed| armed.set(true));
        render.pull_into(&mut out);
        ARMED.with(|armed| armed.set(false));
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(TOUCHED.load(Ordering::Relaxed), 0);
}

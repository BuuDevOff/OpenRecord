//! The pictures' cache with a fake fetcher: nothing read while off, one
//! read per reference, failures not read again, the caps, at most
//! [`MAX_FETCHING`] reads at once, and a kind turned off dropping its
//! waiting reads.

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use openrecord_domain::chat::ImageRef;

use super::header::tests::png_header;
use super::*;
use crate::ports::chat::{PictureFetchError, PictureFetcher};

/// A fetcher that answers from a table and counts what it was asked;
/// while closed, reads wait at the gate.
#[derive(Default)]
struct Fake {
    answers: Mutex<HashMap<String, Result<Vec<u8>, PictureFetchError>>>,
    asked: Mutex<Vec<String>>,
    open: Mutex<bool>,
    gate: Condvar,
    inside: Mutex<(usize, usize)>,
}

impl Fake {
    fn opened() -> Arc<Self> {
        let fake = Arc::new(Self::default());
        *fake.open.lock().unwrap() = true;
        fake
    }

    fn answer(&self, reference: &str, answer: Result<Vec<u8>, PictureFetchError>) {
        self.answers
            .lock()
            .unwrap()
            .insert(reference.to_owned(), answer);
    }

    fn set_open(&self, open: bool) {
        *self.open.lock().unwrap() = open;
        self.gate.notify_all();
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }

    /// Most reads that were inside the fetcher at once.
    fn most_at_once(&self) -> usize {
        self.inside.lock().unwrap().1
    }
}

impl PictureFetcher for Fake {
    fn fetch(&self, reference: &str, max_bytes: u64) -> Result<Vec<u8>, PictureFetchError> {
        assert_eq!(max_bytes, MAX_PICTURE_BYTES);
        self.asked.lock().unwrap().push(reference.to_owned());
        {
            let mut inside = self.inside.lock().unwrap();
            inside.0 += 1;
            inside.1 = inside.1.max(inside.0);
        }
        let mut open = self.open.lock().unwrap();
        while !*open {
            open = self.gate.wait(open).unwrap();
        }
        drop(open);
        self.inside.lock().unwrap().0 -= 1;
        self.answers
            .lock()
            .unwrap()
            .get(reference)
            .cloned()
            .unwrap_or(Err(PictureFetchError::Refused))
    }
}

fn image(reference: &str) -> ImageRef {
    ImageRef::new(reference).expect("valid")
}

const ON: PictureSettings = PictureSettings {
    emotes: true,
    avatars: true,
};

/// Wait until `done` holds; the deadline is far past what a loaded
/// machine needs, and only a failure waits for it.
fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn nothing_is_read_while_pictures_are_off() {
    let fake = Fake::opened();
    fake.answer("e", Ok(png_header(28, 28)));
    let pictures = ChatPictures::new(fake.clone());
    assert_eq!(pictures.settings(), PictureSettings::default());
    for _ in 0..3 {
        assert!(pictures.picture(PictureKind::Emote, &image("e")).is_none());
        assert!(pictures.picture(PictureKind::Avatar, &image("e")).is_none());
    }
    assert_eq!(fake.asked(), Vec::<String>::new());
    assert_eq!(pictures.fetched(), 0);
}

#[test]
fn a_kind_turned_on_reads_its_pictures_only() {
    let fake = Fake::opened();
    fake.answer("emote", Ok(png_header(28, 28)));
    fake.answer("avatar", Ok(png_header(64, 64)));
    let pictures = ChatPictures::new(fake.clone());
    let before = pictures.revision();
    pictures.set_settings(PictureSettings {
        emotes: true,
        avatars: false,
    });
    assert_ne!(pictures.revision(), before, "the setting redraws");
    assert!(pictures
        .picture(PictureKind::Avatar, &image("avatar"))
        .is_none());
    assert!(pictures
        .picture(PictureKind::Emote, &image("emote"))
        .is_none());
    wait_until("the emote", || {
        pictures
            .picture(PictureKind::Emote, &image("emote"))
            .is_some()
    });
    let emote = pictures
        .picture(PictureKind::Emote, &image("emote"))
        .expect("cached");
    assert_eq!((emote.width(), emote.height()), (28, 28));
    assert_eq!(fake.asked(), ["emote"], "the avatar was never read");
}

#[test]
fn each_reference_is_read_once() {
    let fake = Fake::opened();
    fake.answer("e", Ok(png_header(28, 28)));
    let pictures = ChatPictures::new(fake.clone());
    pictures.set_settings(ON);
    wait_until("the picture", || {
        pictures.picture(PictureKind::Emote, &image("e")).is_some()
    });
    for _ in 0..10 {
        assert!(pictures.picture(PictureKind::Emote, &image("e")).is_some());
    }
    assert_eq!(fake.asked(), ["e"]);
}

#[test]
fn a_failed_or_unchecked_picture_is_not_read_again() {
    let fake = Fake::opened();
    fake.answer("missing", Err(PictureFetchError::Refused));
    fake.answer("gif", Ok(b"GIF89a\x01\x00\x01\x00".to_vec()));
    fake.answer("huge", Ok(png_header(4096, 4096)));
    let pictures = ChatPictures::new(fake.clone());
    pictures.set_settings(ON);
    for reference in ["missing", "gif", "huge"] {
        assert!(pictures
            .picture(PictureKind::Emote, &image(reference))
            .is_none());
    }
    wait_until("three answers", || pictures.fetched() == 3);
    for _ in 0..5 {
        for reference in ["missing", "gif", "huge"] {
            assert!(pictures
                .picture(PictureKind::Emote, &image(reference))
                .is_none());
        }
    }
    assert_eq!(fake.asked().len(), 3);
}

#[test]
fn reads_wait_their_turn_and_a_kind_turned_off_drops_its_queue() {
    let fake = Arc::new(Fake::default());
    for index in 0..20 {
        fake.answer(&format!("p{index}"), Ok(png_header(16, 16)));
    }
    let pictures = ChatPictures::new(fake.clone());
    pictures.set_settings(ON);
    for index in 0..20 {
        assert!(pictures
            .picture(PictureKind::Emote, &image(&format!("p{index}")))
            .is_none());
    }
    wait_until("the first reads", || fake.asked().len() == MAX_FETCHING);
    pictures.set_settings(PictureSettings {
        emotes: false,
        avatars: true,
    });
    fake.set_open(true);
    wait_until("the reads under way", || {
        pictures.fetched() == MAX_FETCHING as u64
    });
    // The helpers ended with an empty queue: nothing else was read.
    pictures.set_settings(ON);
    assert_eq!(fake.asked().len(), MAX_FETCHING);
    assert_eq!(fake.most_at_once(), MAX_FETCHING);
}

#[test]
fn the_queue_is_capped() {
    let fake = Arc::new(Fake::default());
    let pictures = ChatPictures::new(fake.clone());
    pictures.set_settings(ON);
    let asked = MAX_QUEUED + MAX_FETCHING + 50;
    for index in 0..asked {
        pictures.picture(PictureKind::Emote, &image(&format!("p{index}")));
    }
    wait_until("the first reads", || fake.asked().len() == MAX_FETCHING);
    {
        let state = pictures.shared.lock();
        assert!(state.queue.len() <= MAX_QUEUED);
        assert!(state.pending.len() <= MAX_QUEUED + MAX_FETCHING);
    }
    fake.set_open(true);
    wait_until("the queue", || pictures.shared.lock().fetching == 0);
    assert!(fake.asked().len() < asked);
}

#[test]
fn the_cache_drops_the_least_recently_drawn_past_its_caps() {
    let fake = Fake::opened();
    let pictures = ChatPictures::new(fake);
    let mut state = pictures.shared.lock();
    for index in 0..=MAX_CACHED {
        let picture = ChatPicture::check(png_header(8, 8)).expect("valid");
        state.keep(format!("p{index}"), picture);
        if index == 0 {
            continue;
        }
        // Keep the first one in use.
        state.clock += 1;
        let now = state.clock;
        state.cache.get_mut("p0").expect("kept").used = now;
    }
    assert_eq!(state.cache.len(), MAX_CACHED);
    assert!(state.cache.contains_key("p0"));
    assert!(!state.cache.contains_key("p1"), "the oldest unused went");

    let mut big = png_header(8, 8);
    big.resize(usize::try_from(MAX_PICTURE_BYTES).unwrap(), 0);
    for index in 0..100 {
        let picture = ChatPicture::check(big.clone()).expect("valid");
        state.keep(format!("big{index}"), picture);
    }
    assert!(state.cached_bytes <= MAX_CACHED_BYTES);
    let total: usize = state.cache.values().map(|c| c.picture.bytes().len()).sum();
    assert_eq!(total, state.cached_bytes);
}

#[test]
fn failures_remembered_are_capped() {
    let pictures = ChatPictures::new(Fake::opened());
    let mut state = pictures.shared.lock();
    for index in 0..MAX_FAILED + 10 {
        state.fail(format!("f{index}"), None);
    }
    assert_eq!(state.failed.len(), MAX_FAILED);
    assert_eq!(state.failed_order.len(), MAX_FAILED);
    assert!(!state.failed.contains_key("f0"));
}

#[test]
fn an_unreachable_server_is_tried_again_after_a_while() {
    let fake = Fake::opened();
    fake.answer("offline", Err(PictureFetchError::Network));
    let pictures = ChatPictures::new(fake.clone());
    pictures.set_settings(ON);
    assert!(pictures
        .picture(PictureKind::Emote, &image("offline"))
        .is_none());
    wait_until("the answer", || pictures.fetched() == 1);
    for _ in 0..5 {
        assert!(pictures
            .picture(PictureKind::Emote, &image("offline"))
            .is_none());
    }
    assert_eq!(fake.asked().len(), 1, "not read again at once");
    {
        let mut state = pictures.shared.lock();
        let retry_at = state.failed["offline"].expect("a retry time");
        assert!(retry_at > Instant::now() + Duration::from_secs(30));
        // As if the wait were over.
        state
            .failed
            .insert("offline".to_owned(), Some(Instant::now()));
    }
    fake.answer("offline", Ok(png_header(28, 28)));
    wait_until("the second read", || {
        pictures
            .picture(PictureKind::Emote, &image("offline"))
            .is_some()
    });
    assert_eq!(fake.asked().len(), 2);
}

#[test]
fn the_chat_reads_no_picture_until_given_a_fetcher() {
    let chat = crate::services::chat::ChatService::default();
    let pictures = chat.pictures();
    assert_eq!(pictures.settings(), PictureSettings::default());
    pictures.set_settings(ON);
    assert!(pictures.picture(PictureKind::Emote, &image("e")).is_none());
    wait_until("the refusal", || pictures.fetched() == 1);
    assert!(pictures.picture(PictureKind::Emote, &image("e")).is_none());

    let fake = Fake::opened();
    fake.answer("e", Ok(png_header(28, 28)));
    chat.read_pictures_through(fake.clone());
    let pictures = chat.pictures();
    assert_eq!(pictures.settings(), PictureSettings::default(), "off again");
    pictures.set_settings(ON);
    pictures.picture(PictureKind::Emote, &image("e"));
    wait_until("the picture", || {
        pictures.picture(PictureKind::Emote, &image("e")).is_some()
    });
    assert_eq!(fake.asked(), ["e"]);
}

#[test]
fn debug_shows_no_reference() {
    let fake = Fake::opened();
    fake.answer("https://secret.example/a.png", Ok(png_header(8, 8)));
    let pictures = ChatPictures::new(fake);
    pictures.set_settings(ON);
    pictures.picture(PictureKind::Emote, &image("https://secret.example/a.png"));
    wait_until("the picture", || pictures.fetched() == 1);
    assert!(!format!("{pictures:?}").contains("secret"));
}

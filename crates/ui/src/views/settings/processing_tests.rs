//! The Graphics card and threads section of Settings > Advanced in a
//! headless window, over fake cards: they are listed only when the page
//! opens, a choice is saved, and a card that is gone is said.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use gpui::{px, size, Entity, TestAppContext, VisualTestContext, WeakEntity, Window};
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::graphics_cards::identities;

use super::*;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::settings::SettingsCategory;

/// The cards a computer has now, and how often they were listed.
#[derive(Default)]
struct FakeCards {
    cards: Mutex<Vec<GraphicsCard>>,
    listed: AtomicUsize,
    /// How often another card was chosen.
    chosen: AtomicUsize,
}

impl FakeCards {
    fn of(models: &[(u32, u32, &str)]) -> Arc<Self> {
        let fake = Arc::new(Self::default());
        fake.set(models);
        fake
    }

    fn set(&self, models: &[(u32, u32, &str)]) {
        let numbers: Vec<(u32, u32)> = models.iter().map(|card| (card.0, card.1)).collect();
        *self.cards.lock().unwrap() = identities(&numbers)
            .into_iter()
            .zip(models)
            .map(|(id, card)| GraphicsCard {
                id,
                name: card.2.to_owned(),
                dedicated_memory: 0,
            })
            .collect();
    }
}

impl GraphicsCards for FakeCards {
    fn cards(&self) -> Result<Vec<GraphicsCard>, ApplicationError> {
        self.listed.fetch_add(1, Ordering::SeqCst);
        Ok(self.cards.lock().unwrap().clone())
    }

    fn choice_saved(&self) {
        self.chosen.fetch_add(1, Ordering::SeqCst);
    }
}

const TWO: [(u32, u32, &str); 2] = [(0x8086, 1, "Built-in"), (0x10DE, 2, "Big card")];

fn window(
    cards: Option<&Arc<FakeCards>>,
    store: &Arc<InMemoryPreferencesStore>,
) -> (Entity<SettingsView>, VisualTestContext) {
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        graphics_cards: cards.map(|cards| Arc::clone(cards) as _),
        preferences: Arc::clone(store) as _,
        ..UiServices::in_memory()
    });
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1200.0), px(900.0)), |_, cx| {
        SettingsView::new(WeakEntity::new_invalid(), cx)
    });
    let view = window.root(&mut app).expect("the root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    draw(&mut cx);
    (view, cx)
}

fn draw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
}

fn open(view: &Entity<SettingsView>, cx: &mut VisualTestContext, category: SettingsCategory) {
    view.update(cx, |view, cx| view.select(category, cx));
    draw(cx);
    draw(cx);
}

/// Move the choice `name` to its next place, as the keyboard does.
fn next_choice(view: &Entity<SettingsView>, cx: &mut VisualTestContext, name: &'static str) {
    let handle = view.update(cx, |view, cx| view.focus.get(name, 0, cx));
    cx.update(|window, cx| window.focus(&handle, cx));
    cx.simulate_keystrokes("right");
    draw(cx);
}

#[test]
fn the_cards_are_listed_when_the_page_opens_and_a_choice_is_saved() {
    let cards = FakeCards::of(&TWO);
    let store = Arc::new(InMemoryPreferencesStore::default());
    let (view, mut cx) = window(Some(&cards), &store);
    assert_eq!(cards.listed.load(Ordering::SeqCst), 0, "another page");

    open(&view, &mut cx, SettingsCategory::Advanced);
    assert_eq!(cards.listed.load(Ordering::SeqCst), 1);
    draw(&mut cx);
    assert_eq!(cards.listed.load(Ordering::SeqCst), 1, "once an opening");
    assert_eq!(
        store.processing().unwrap(),
        ProcessingPreferences::default()
    );

    next_choice(&view, &mut cx, "processing-card");
    let first = cards.cards.lock().unwrap()[0].id;
    assert_eq!(store.processing().unwrap().graphics_card, Some(first));
    next_choice(&view, &mut cx, "processing-threads");
    let saved = store.processing().unwrap();
    assert_eq!(saved.software_threads.map(NonZeroU8::get), Some(1));
    assert_eq!(saved.graphics_card, Some(first), "the other choice stays");
    let told = cards.chosen.load(Ordering::SeqCst);
    assert_eq!(told, 1, "for the card, not for the threads");

    // The card is taken out: said, and still the choice.
    assert!(cx.debug_bounds("processing-section").is_some());
    cards.set(&TWO[1..]);
    open(&view, &mut cx, SettingsCategory::General);
    open(&view, &mut cx, SettingsCategory::Advanced);
    assert_eq!(cards.listed.load(Ordering::SeqCst), 2);
    view.read_with(&cx, |view, _| {
        let read = view.processing.read.as_ref().expect("read again");
        let cards = read.cards.as_ref().expect("listed");
        let chosen = read.chosen.as_ref().expect("read").graphics_card;
        let (labels, ids, selected) = card_options(cards, chosen, Language::English);
        assert_eq!(selected, 2);
        assert_eq!(ids[selected], Some(first));
        assert_eq!(labels[selected], "The chosen card, not there");
    });
    assert_eq!(store.processing().unwrap().graphics_card, Some(first));
}

/// Of two quick changes only the newest is saved: it still has the card of
/// the first one followed.
#[test]
fn threads_chosen_right_after_a_card_do_not_leave_the_card_behind() {
    let cards = FakeCards::of(&TWO);
    let store = Arc::new(InMemoryPreferencesStore::default());
    let (view, mut cx) = window(Some(&cards), &store);
    open(&view, &mut cx, SettingsCategory::Advanced);
    let card = ProcessingPreferences {
        graphics_card: Some(cards.cards.lock().unwrap()[1].id),
        software_threads: None,
    };
    let both = ProcessingPreferences {
        software_threads: NonZeroU8::new(1),
        ..card
    };
    view.update(&mut cx, |view, cx| {
        view.choose_processing(card, cx);
        view.choose_processing(both, cx);
    });
    draw(&mut cx);
    assert_eq!(store.processing().unwrap(), both);
    assert_eq!(cards.chosen.load(Ordering::SeqCst), 1, "followed once");
}

/// A laptop with a card in a box, and one more that is gone, in the
/// smallest window: every option can be read and clicked.
#[test]
fn the_names_of_several_cards_stay_inside_the_section() {
    let cards = FakeCards::of(&[
        (0x8086, 1, "Intel(R) Iris(R) Xe Graphics"),
        (0x10DE, 2, "NVIDIA GeForce RTX 4070 Laptop GPU"),
        (0x10DE, 3, "NVIDIA GeForce RTX 3080 Ti"),
    ]);
    let store = Arc::new(InMemoryPreferencesStore::default());
    let gone = GraphicsCardId {
        vendor_id: 0x1002,
        device_id: 9,
        copy: 0,
    };
    store
        .save_processing(ProcessingPreferences {
            graphics_card: Some(gone),
            software_threads: None,
        })
        .unwrap();
    let (view, mut cx) = window(Some(&cards), &store);
    cx.simulate_resize(size(px(960.0), px(600.0)));
    open(&view, &mut cx, SettingsCategory::Advanced);
    let section = cx.debug_bounds("processing-section").expect("the section");
    let choice = cx.debug_bounds("processing-card").expect("the choice");
    assert!(choice.right() <= section.right(), "{choice:?} {section:?}");
    let row = px(crate::tokens::control::LG);
    assert!(choice.size.height > row, "on several rows: {choice:?}");
}

#[test]
fn a_build_that_does_not_choose_lists_and_saves_nothing() {
    let store = Arc::new(InMemoryPreferencesStore::default());
    let (view, mut cx) = window(None, &store);
    open(&view, &mut cx, SettingsCategory::Advanced);
    view.update(&mut cx, |view, cx| {
        assert_eq!(view.processing.read, None);
        view.choose_processing(ProcessingPreferences::default(), cx);
    });
    assert_eq!(
        store.processing().unwrap(),
        ProcessingPreferences::default()
    );
}

#[test]
fn a_choice_that_is_not_kept_is_said_and_not_shown_as_chosen() {
    let cards = FakeCards::of(&TWO);
    let (view, mut cx) = window(Some(&cards), &Arc::default());
    open(&view, &mut cx, SettingsCategory::Advanced);
    // More than the store keeps.
    let refused = ProcessingPreferences {
        graphics_card: None,
        software_threads: NonZeroU8::new(u8::MAX),
    };
    view.update(&mut cx, |view, cx| view.choose_processing(refused, cx));
    draw(&mut cx);
    view.read_with(&cx, |view, _| {
        assert!(view.processing.error.is_some());
        let read = view.processing.read.as_ref().expect("read");
        assert_eq!(read.chosen, Ok(ProcessingPreferences::default()));
    });
}

#[test]
fn two_cards_of_one_model_are_told_apart_in_both_languages() {
    let cards = FakeCards::of(&[(1, 1, "Twin"), (1, 1, "Twin"), (2, 1, "Other")]);
    let cards = cards.cards().unwrap();
    for language in Language::ALL {
        let (labels, ids, selected) = card_options(&cards, Some(cards[1].id), language);
        assert_eq!((labels.len(), selected), (4, 2));
        assert_ne!(labels[1], labels[2]);
        assert!(labels[1].contains("Twin"));
        assert_eq!(labels[3], "Other");
        assert_eq!(ids[0], None);
    }
}

#[test]
fn a_count_from_a_bigger_computer_shows_as_the_most_of_this_one() {
    let chosen = |count| ProcessingPreferences {
        graphics_card: None,
        software_threads: NonZeroU8::new(count),
    };
    let shown = |processors, chosen| {
        let (counts, selected) = thread_options(processors, chosen);
        counts[selected].map(NonZeroU8::get)
    };
    assert_eq!(shown(8, chosen(32)), Some(8));
    assert_eq!(shown(8, chosen(4)), Some(4));
    assert_eq!(shown(12, chosen(6)), Some(6), "a count between two choices");
    assert_eq!(shown(8, ProcessingPreferences::default()), None);
}

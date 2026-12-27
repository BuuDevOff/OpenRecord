//! The Graphics card and threads section of Settings > Advanced
//! (`TASK.md` 11.7, ADR-0345): the graphics card that composes and encodes
//! the outputs, and how many threads the encoder that runs on the
//! processor may use. Both are automatic until the user chooses.
//!
//! The cards are listed on the background executor when the page opens,
//! and never before. A choice is saved at once and serves the next output
//! that starts, which the section says. A card chosen and no longer there
//! stays chosen: the section says the automatic choice serves instead.

use std::num::NonZeroU8;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use gpui::{div, prelude::*, AnyElement, Context, Div, FontWeight, SharedString};
use openrecord_application::ports::graphics_cards::{
    resolve, CardChoice, GraphicsCard, GraphicsCardId, GraphicsCards,
};
use openrecord_application::ports::preferences::{
    thread_choices, PreferencesStore, ProcessingPreferences,
};

use openrecord_application::ApplicationError;

use super::page::{error_note, note};
use super::SettingsView;
use crate::components::{glass_panel, section_header, segmented, OnChange};
use crate::locale::{self, fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{px, spacing};
use crate::views::save_order::SaveOrder;

/// What was read when the page opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Read {
    /// The cards there are, or why they are not listed.
    pub(super) cards: Result<Vec<GraphicsCard>, String>,
    /// The choices saved, or why they are not read.
    pub(super) chosen: Result<ProcessingPreferences, String>,
    /// How many threads the computer runs at once.
    pub(super) processors: usize,
}

/// What the section holds between frames.
#[derive(Debug, Default)]
pub(super) struct ProcessingSection {
    /// Asked for since the page opened.
    asked: bool,
    /// Counts the times the page opened: only the last read is shown.
    opened: u64,
    /// What was read, `None` until then.
    pub(super) read: Option<Read>,
    /// Saves the choices in the order they were made.
    saves: SaveOrder,
    /// Another card was chosen and not followed yet: a newer choice may
    /// take the place of the save that would have.
    to_follow: Arc<AtomicBool>,
    /// Why the last choice was not saved.
    pub(super) error: Option<String>,
}

impl ProcessingSection {
    /// The page opens or closes: read again when it is next drawn.
    pub(super) fn forget(&mut self) {
        self.asked = false;
        self.opened += 1;
        self.read = None;
        self.error = None;
    }
}

/// The cards to offer in `language`, what each one saves, and the place of
/// the chosen one. A chosen card that is not there is the last.
pub(super) fn card_options(
    cards: &[GraphicsCard],
    chosen: Option<GraphicsCardId>,
    language: Language,
) -> (Vec<String>, Vec<Option<GraphicsCardId>>, usize) {
    let mut labels = vec![text(Key::ProcessingAutomatic, language).to_owned()];
    let mut ids = vec![None];
    for card in cards {
        let twins = cards.iter().filter(|other| other.name == card.name);
        // Two cards of one model are told apart by their number.
        labels.push(if twins.count() > 1 {
            let number = (u32::from(card.id.copy) + 1).to_string();
            let values = [("name", card.name.as_str()), ("number", &number)];
            fill(Key::ProcessingCardNumbered, language, &values)
        } else {
            card.name.clone()
        });
        ids.push(Some(card.id));
    }
    let listed = cards.iter().map(|card| (card.id, ()));
    if resolve(chosen, listed) == CardChoice::Missing {
        labels.push(text(Key::ProcessingCardGone, language).to_owned());
        ids.push(chosen);
    }
    let selected = ids.iter().position(|id| *id == chosen).unwrap_or(0);
    (labels, ids, selected)
}

/// The thread counts to offer, `None` for the automatic one, and the place
/// of the chosen one. A count saved on another computer shows as the most
/// this one gives it.
pub(super) fn thread_options(
    processors: usize,
    chosen: ProcessingPreferences,
) -> (Vec<Option<NonZeroU8>>, usize) {
    let chosen = chosen.threads_on(processors);
    let mut counts: Vec<NonZeroU8> = thread_choices(processors);
    counts.extend(chosen);
    counts.sort_unstable();
    counts.dedup();
    let counts: Vec<Option<NonZeroU8>> = std::iter::once(None)
        .chain(counts.into_iter().map(Some))
        .collect();
    let selected = counts
        .iter()
        .position(|count| *count == chosen)
        .unwrap_or(0);
    (counts, selected)
}

/// Where the section reads and saves; none where the build does not
/// choose.
fn ports(cx: &gpui::App) -> Option<(Arc<dyn GraphicsCards>, Arc<dyn PreferencesStore>)> {
    let services = cx.try_global::<UiServices>()?;
    let cards = services.graphics_cards.clone()?;
    Some((cards, Arc::clone(&services.preferences)))
}

impl SettingsView {
    /// The Graphics card and threads section.
    pub(super) fn processing_panel(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let say = |key| text(key, language);
        let panel = glass_panel(palette)
            .debug_selector(|| "processing-section".to_owned())
            .child(section_header(say(Key::ProcessingSection), None, palette));
        if ports(cx).is_none() {
            return panel.child(note(say(Key::ProcessingUnavailable), palette));
        }
        self.read_processing(cx);
        let Some(read) = self.processing.read.clone() else {
            return panel.child(note(say(Key::ProcessingReading), palette));
        };
        let chosen = match read.chosen {
            Ok(chosen) => chosen,
            Err(reason) => {
                let line = fill(Key::ProcessingNotRead, language, &[("reason", &reason)]);
                return panel.child(note(line, palette));
            }
        };
        let mut panel = panel
            .child(self.card_rows(&read.cards, chosen, palette, cx))
            .child(self.thread_rows(read.processors, chosen, palette, cx))
            .child(note(say(Key::ProcessingApplies), palette));
        if let Some(reason) = &self.processing.error {
            panel = panel.child(error_note(
                "processing-error",
                fill(Key::ProcessingNotSaved, language, &[("reason", reason)]),
                palette,
            ));
        }
        panel
    }

    /// The choice of the graphics card, or why there is none to make.
    fn card_rows(
        &mut self,
        cards: &Result<Vec<GraphicsCard>, String>,
        chosen: ProcessingPreferences,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let rows = titled(text(Key::ProcessingCard, language));
        let cards = match cards {
            Ok(cards) => cards,
            Err(reason) => {
                let values = [("reason", reason.as_str())];
                let line = fill(Key::ProcessingCardsNotListed, language, &values);
                return rows.child(note(line, palette));
            }
        };
        if chosen.graphics_card.is_none() && cards.len() < 2 {
            let line = match cards.first() {
                Some(card) => fill(
                    Key::ProcessingOneCard,
                    language,
                    &[("name", card.name.as_str())],
                ),
                None => text(Key::ProcessingNoCard, language).to_owned(),
            };
            return rows.child(note(line, palette));
        }
        let (labels, ids, selected) = card_options(cards, chosen.graphics_card, language);
        let gone = selected > cards.len();
        let choice = self.processing_choice(
            "processing-card",
            Key::ProcessingCard,
            labels,
            selected,
            palette,
            cx,
            move |index| {
                Some(ProcessingPreferences {
                    graphics_card: *ids.get(index)?,
                    ..chosen
                })
            },
        );
        let rows = rows
            .child(note(text(Key::ProcessingCardHelp, language), palette))
            .child(choice);
        if gone {
            return rows.child(error_note(
                "processing-card-gone",
                text(Key::ProcessingCardGoneHelp, language),
                palette,
            ));
        }
        rows
    }

    /// The choice of the threads.
    fn thread_rows(
        &mut self,
        processors: usize,
        chosen: ProcessingPreferences,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let (counts, selected) = thread_options(processors, chosen);
        let labels = counts
            .iter()
            .map(|count| match count {
                None => text(Key::ProcessingAutomatic, language).to_owned(),
                Some(count) => count.to_string(),
            })
            .collect();
        let choice = self.processing_choice(
            "processing-threads",
            Key::ProcessingThreads,
            labels,
            selected,
            palette,
            cx,
            move |index| {
                Some(ProcessingPreferences {
                    software_threads: *counts.get(index)?,
                    ..chosen
                })
            },
        );
        titled(text(Key::ProcessingThreads, language))
            .child(note(text(Key::ProcessingThreadsHelp, language), palette))
            .child(choice)
    }

    /// A choice named `id` and `title`, each place saving what `of` makes
    /// of it.
    #[allow(clippy::too_many_arguments)]
    fn processing_choice(
        &mut self,
        id: &'static str,
        title: Key,
        labels: Vec<String>,
        selected: usize,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
        of: impl Fn(usize) -> Option<ProcessingPreferences> + 'static,
    ) -> AnyElement {
        let labels: Vec<SharedString> = labels.into_iter().map(SharedString::from).collect();
        let view = cx.entity().downgrade();
        let on_select: OnChange<usize> = Rc::new(move |index: usize, _, cx| {
            if let Some(next) = of(index) {
                // The view only goes away with its window.
                let _ = view.update(cx, |view, cx| view.choose_processing(next, cx));
            }
        });
        let focus = self.focus.get(id, 0, cx);
        let ringed = self.visible_focus.as_ref() == Some(&focus);
        segmented(id, &labels, selected, &focus, ringed, palette, &on_select)
            .aria_label(text(title, locale::language(cx)))
            // The names of two or three cards do not fit on one row.
            .flex_wrap()
            .max_w_full()
            .debug_selector(move || id.to_owned())
            .into_any_element()
    }

    /// List the cards and read the choices once per opening of the page,
    /// on the background executor.
    fn read_processing(&mut self, cx: &mut Context<'_, Self>) {
        if self.processing.asked {
            return;
        }
        let Some((cards, store)) = ports(cx) else {
            return;
        };
        self.processing.asked = true;
        let opened = self.processing.opened;
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move {
                    Read {
                        cards: cards.cards().map_err(|error| error.to_string()),
                        chosen: store.processing().map_err(|error| error.to_string()),
                        processors: std::thread::available_parallelism()
                            .map_or(1, std::num::NonZeroUsize::get),
                    }
                })
                .await;
            // The view only goes away with its window.
            let _ = this.update(cx, |view, cx| {
                if view.processing.opened == opened {
                    view.processing.read = Some(read);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Show `next` at once and save it on the background executor.
    pub(super) fn choose_processing(
        &mut self,
        next: ProcessingPreferences,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((cards, store)) = ports(cx) else {
            return;
        };
        let section = &mut self.processing;
        let Some(read) = &mut section.read else {
            return;
        };
        let another_card = read
            .chosen
            .as_ref()
            .is_ok_and(|chosen| chosen.graphics_card != next.graphics_card);
        read.chosen = Ok(next);
        section.error = None;
        let save = section.saves.begin();
        if another_card {
            section.to_follow.store(true, Ordering::Release);
        }
        let to_follow = Arc::clone(&section.to_follow);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let ordered = save.clone();
            let (result, kept) = cx
                .background_executor()
                .spawn(async move {
                    let result = ordered.run(|| {
                        store.save_processing(next)?;
                        let left_over = to_follow.swap(false, Ordering::AcqRel);
                        if another_card || left_over {
                            cards.choice_saved();
                        }
                        Ok::<(), ApplicationError>(())
                    });
                    (result, store.processing())
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                if let (true, Some(Err(error))) = (save.is_newest(), result) {
                    // What is not kept is not shown as chosen.
                    if let Some(read) = &mut view.processing.read {
                        read.chosen = kept.map_err(|error| error.to_string());
                    }
                    view.processing.error = Some(error.to_string());
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

/// Rows under `title`.
fn titled(title: &'static str) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_y(px(spacing::XS))
        .pb(px(spacing::S))
        .child(div().font_weight(FontWeight::MEDIUM).child(title))
}

#[cfg(test)]
#[path = "processing_tests.rs"]
mod tests;

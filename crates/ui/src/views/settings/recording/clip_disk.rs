//! Where the content of clips waits (`TASK.md` 18.2c, ADR-0404), in the
//! Saved clips section: in memory, or in a file on the disk for long
//! lengths. Below the switch stands the size of the file, or why the clips
//! are in memory all the same.

use std::time::Duration;

use gpui::{div, prelude::*, AnyElement, Context, Div};
use openrecord_application::ports::clips::ClipStorage;
use openrecord_application::ports::preferences::ClipPreferences;

use crate::locale::{self, fill, service_words, text, Key};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{px, spacing};
use crate::views::settings::delay::gigabytes;
use crate::views::settings::page::{error_note, note};
use crate::views::settings::SettingsView;

/// The focus name of the switch.
pub(in crate::views::settings) const ON_DISK: &str = "recording-clips-on-disk";
/// Why the disk refused.
pub(in crate::views::settings) const DISK_REFUSED: &str = "recording-clips-disk-refused";

/// How often, and how many times, what became of the switch is shown again:
/// the clips follow it a moment later.
const LOOK_EVERY: Duration = Duration::from_millis(500);
const LOOKS: u32 = 20;

impl SettingsView {
    fn choose_disk(&mut self, on: bool, cx: &mut Context<'_, Self>) {
        self.save_clips(move |clips| clips.on_disk = on, cx);
        cx.spawn(async move |this, cx| {
            for _ in 0..LOOKS {
                cx.background_executor().timer(LOOK_EVERY).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// The switch and what became of it; `None` where no clips are kept.
    pub(super) fn clip_disk(
        &mut self,
        clips: &ClipPreferences,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Option<Div> {
        let status = cx.try_global::<UiServices>()?.media.clips.clone()?;
        let language = locale::language(cx);
        let say = |key| text(key, language);
        let on = clips.on_disk;
        let switch = self.selection_switch(
            ON_DISK,
            0,
            say(Key::ClipOnDisk).into(),
            on,
            palette,
            cx,
            move |view, cx| view.choose_disk(!on, cx),
        );
        let now: Option<AnyElement> = match status.storage() {
            _ if !on => None,
            ClipStorage::Memory => None,
            ClipStorage::Disk { bytes } => Some(
                note(
                    fill(
                        Key::ClipOnDiskNow,
                        language,
                        &[("size", &gigabytes(bytes, language))],
                    ),
                    palette,
                )
                .into_any_element(),
            ),
            ClipStorage::Refused(why) => Some(
                error_note(DISK_REFUSED, service_words(&why), palette)
                    .debug_selector(|| DISK_REFUSED.to_owned())
                    .into_any_element(),
            ),
        };
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(spacing::S))
                .child(switch)
                .child(note(say(Key::ClipOnDiskHelp), palette))
                .children(now),
        )
    }
}

//! Every control of every Settings page stays inside its column, from
//! the smallest window to an ultra-wide one, in English and in the others,
//! with device names as long as drivers give. The pages are walked with
//! Tab: the focus ring says where each control is drawn.

use std::sync::Arc;

use gpui::{px, size, Bounds, Pixels, TestAppContext, VisualTestContext, WeakEntity, Window};
use openrecord_application::ports::audio::AudioDeviceError;
use openrecord_application::ports::audio_device_settings::{PlaybackDevice, PlaybackDevices};

use super::page_grid::COLUMN_TAGS;
use super::{SettingsCategory, SettingsView};
use crate::locale::{Language, LanguageChoice, Locale};
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::a11y_audit::press;
use crate::views::accessibility_tests::delayed;

/// More Tab presses than any page has stops.
const MOST_STOPS: usize = 400;
/// The room a focus ring takes around its control.
const RING: f32 = 6.0;

/// Playback devices with the names of real drivers, and longer.
struct LongNames;

impl PlaybackDevices for LongNames {
    fn playback_devices(&self) -> Result<Vec<PlaybackDevice>, AudioDeviceError> {
        Ok((0..12)
            .map(|index| PlaybackDevice {
                endpoint_id: format!("device-{index}"),
                name: format!(
                    "Headset Earphone {index} (Very Long Manufacturer Name \
                     Wireless Gaming Headset High Definition Audio Device)"
                ),
                is_default: index == 0,
            })
            .collect())
    }
}

fn frames(cx: &mut VisualTestContext, count: usize) {
    for _ in 0..count {
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
    }
    cx.run_until_parked();
}

/// Whether `ring` lies between the sides of `room`.
fn inside(ring: Bounds<Pixels>, room: Bounds<Pixels>) -> bool {
    ring.left() >= room.left() - px(RING) && ring.right() <= room.right() + px(RING)
}

/// The controls of every page of a `width` x `height` window that leave
/// their column.
fn outside(language: Language, width: f32, height: f32) -> Vec<String> {
    let mut services: UiServices =
        delayed(openrecord_application::ports::preferences::DelayProfile::Cinematic);
    services.playback_devices = Arc::new(LongNames);
    let mut app = TestAppContext::single();
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    app.set_global(Locale::default().with_choice(LanguageChoice::Fixed(language)));
    let mut problems = Vec::new();
    let mut walked = 0;
    for category in SettingsCategory::ALL {
        // A window of its own: the focus starts from nothing.
        let window = app.open_window(size(px(width), px(height)), |_, cx| {
            let mut view = SettingsView::new(WeakEntity::new_invalid(), cx);
            view.select(category, cx);
            view
        });
        let mut cx = VisualTestContext::from_window(window.into(), &app);
        frames(&mut cx, 6);
        let columns: Vec<_> = COLUMN_TAGS
            .into_iter()
            .filter_map(|tag| cx.debug_bounds(tag))
            .collect();
        for column in &columns {
            if column.right() > px(width) {
                problems.push(format!(
                    "{category:?}: a column ends at {:?}",
                    column.right()
                ));
            }
        }
        let mut seen = Vec::new();
        for _ in 0..MOST_STOPS {
            if cx.update(|window, cx| window.focused(cx)).is_none() {
                cx.update(Window::focus_next);
                frames(&mut cx, 2);
            }
            press(&mut cx, "tab");
            let Some(focus) = cx.update(|window, cx| window.focused(cx)) else {
                continue;
            };
            if seen.contains(&focus) {
                break;
            }
            seen.push(focus);
            let Some(ring) = cx.debug_bounds("focus-ring") else {
                continue;
            };
            walked += 1;
            // The rail and what is across the page stand outside the
            // columns, and inside the window.
            let first = columns.first().map_or(px(0.0), gpui::Bounds::left);
            let centre = ring.center();
            let room = columns
                .iter()
                .find(|column| column.contains(&centre))
                .copied()
                .unwrap_or(Bounds::new(
                    gpui::point(px(0.0), px(0.0)),
                    size(px(width), px(height)),
                ));
            let rail = ring.right() <= first;
            if !rail && !inside(ring, room) {
                problems.push(format!(
                    "{category:?}, stop {}: {ring:?} outside {room:?}",
                    seen.len()
                ));
            }
        }
    }
    println!("{walked} controls walked");
    assert!(walked > 100, "only {walked} controls were walked");
    problems
}

/// Panic with what left its column.
fn check(language: Language, width: f32, height: f32) {
    let problems = outside(language, width, height);
    assert!(
        problems.is_empty(),
        "{width} x {height}, {language:?}:\n{}",
        problems.join("\n")
    );
}

#[test]
fn nothing_leaves_its_column_in_the_smallest_window() {
    check(Language::English, 960.0, 600.0);
}

#[test]
fn nothing_leaves_its_column_in_the_smallest_window_in_french() {
    check(Language::French, 960.0, 600.0);
}

#[test]
fn nothing_leaves_its_column_in_the_smallest_window_in_portuguese() {
    check(Language::Portuguese, 960.0, 600.0);
}

#[test]
fn nothing_leaves_its_column_in_the_smallest_window_in_spanish() {
    check(Language::Spanish, 960.0, 600.0);
}

#[test]
fn nothing_leaves_its_column_in_the_smallest_window_in_german() {
    check(Language::German, 960.0, 600.0);
}

#[test]
fn nothing_leaves_its_column_in_the_smallest_window_in_russian() {
    check(Language::Russian, 960.0, 600.0);
}

#[test]
fn nothing_leaves_its_column_as_soon_as_there_are_two() {
    check(Language::French, 1_140.0, 700.0);
}

#[test]
fn nothing_leaves_its_column_in_a_full_hd_window() {
    check(Language::French, 1_920.0, 1_040.0);
}

#[test]
fn nothing_leaves_its_column_in_an_ultra_wide_window() {
    check(Language::English, 3_440.0, 1_400.0);
}

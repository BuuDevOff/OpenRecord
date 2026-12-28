//! A source's settings in its item's menu (ADR-0028): the display or the
//! window a capture source captures and whether it shows the cursor, the
//! file of an image source, the color of a color source, the alignment,
//! size, color and outline of a text source (ADR-0139), and placing an
//! item on the canvas (ADR-0029). Kinds the preview does not draw yet say
//! so.
//!
//! The displays or the windows are listed on the background executor each
//! time a display or window source's menu opens; the menu shows the
//! previous list meanwhile. Window titles are user content: shown in the
//! menu, never logged (ADR-0026).

use std::path::Path;
use std::sync::Arc;

use gpui::Context;
use openrecord_application::ports::capture::GAME_SOURCE_ID;
use openrecord_application::services::program_preview::PreviewConfig;
use openrecord_domain::ids::{SceneId, SceneItemId, SourceId};
use openrecord_domain::scene::SceneError;
use openrecord_domain::scene::{
    Affine2, BoundsFit, ItemContent, SceneCollection, SceneItem, Transform,
};
use openrecord_domain::source::{
    CaptureTarget, NetworkSource, SourceKind, SourceRegion, TextAlign, TextOutline,
    DEFAULT_COLOR_RGBA,
};

use super::device_settings::{device_lines, DeviceModes};
use super::menus::{
    entry, entry_unless, first_available, hinted, Arrangement, Command, MenuKind, MenuLine,
};
use super::model::kind_label;
use super::plugin_settings::plugin_lines;
use super::words::align_words;
use super::{Pane, ScenesRail};
use crate::locale::{current, say, say_with, service_words, text, Key};
use crate::native::file_dialog::{pick_path, OpenRequest, Picked};
use crate::services::UiServices;
use crate::views::production::arrange;

/// The hint of the display, window, device or color a source uses now.
pub(super) const IN_USE: Key = Key::RailInUse;

/// The most displays or windows a menu lists, front first, so that it
/// fits the window: the one in use is listed past them, and a caption
/// says how many more there are.
pub(super) const MOST_LISTED: usize = 12;

/// Colors offered for color sources, as `0xRRGGBBAA`.
pub(super) const COLORS: [(Key, u32); 6] = [
    (Key::ColourViolet, DEFAULT_COLOR_RGBA),
    (Key::RailBlack, 0x00_00_00_FF),
    (Key::RailWhite, 0xFF_FF_FF_FF),
    (Key::RailGrey, 0x80_80_80_FF),
    (Key::RailChromaGreen, 0x00_B1_40_FF),
    (Key::RailChromaBlue, 0x00_47_BB_FF),
];

/// Font sizes Larger and Smaller step through, in pixels.
pub(super) const TEXT_SIZES: [u32; 8] = [16, 24, 32, 48, 64, 96, 128, 192];

/// Colors offered for text, as `0xRRGGBBAA`: white first, the default.
const TEXT_COLORS: [(Key, u32); 5] = [
    (Key::RailWhite, 0xFF_FF_FF_FF),
    (Key::RailBlack, 0x00_00_00_FF),
    (Key::ColourViolet, DEFAULT_COLOR_RGBA),
    (Key::RailYellow, 0xFA_CC_15_FF),
    (Key::RailGrey, 0x80_80_80_FF),
];

/// Outlines offered for text sources: none, thin and thick, in black.
const TEXT_OUTLINES: [(Key, Option<TextOutline>); 3] = [
    (Key::RailNone, None),
    (
        Key::RailThin,
        Some(TextOutline {
            width_px: 2,
            rgba: 0x00_00_00_FF,
        }),
    ),
    (
        Key::RailThick,
        Some(TextOutline {
            width_px: 6,
            rgba: 0x00_00_00_FF,
        }),
    ),
];

/// A change to one setting of a text source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TextEdit {
    Align(TextAlign),
    Size(u32),
    Color(u32),
    Outline(Option<TextOutline>),
}

/// The displays or the windows as the rail knows them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) enum Targets {
    /// Not listed yet.
    #[default]
    Loading,
    /// What can be captured, in the capture adapter's order.
    Listed(Vec<CaptureTarget>),
    /// Why they could not be listed.
    Failed(String),
}

/// The lists a capture source's menu offers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct CaptureLists {
    /// The connected displays.
    pub displays: Targets,
    /// The open windows, front to back.
    pub windows: Targets,
    /// The cameras and capture cards (ADR-0164).
    pub devices: Targets,
    /// The modes of the chosen camera or capture card.
    pub modes: DeviceModes,
    /// The installed plugins that provide a video source (ADR-0306).
    pub plugins: Targets,
}

/// Which list a capture source chooses from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TargetKind {
    Display,
    Window,
}

impl TargetKind {
    /// The kind of list `kind` chooses from, if it captures a display or a
    /// window.
    fn of(kind: &SourceKind) -> Option<Self> {
        match kind {
            SourceKind::Display { .. } => Some(Self::Display),
            SourceKind::Window { .. } => Some(Self::Window),
            _ => None,
        }
    }

    /// What the menu says while listing, when the list is empty, and when
    /// the chosen target is not in it.
    fn captions(self) -> [Key; 3] {
        match self {
            Self::Display => [
                Key::RailLookingForDisplays,
                Key::RailNoDisplay,
                Key::RailDisplayMissing,
            ],
            Self::Window => [
                Key::RailLookingForWindows,
                Key::RailNoWindow,
                Key::RailWindowMissing,
            ],
        }
    }
}

/// The settings at the top of `item`'s menu, ending with a separator;
/// none for groups and nested scenes.
pub(super) fn settings_lines(
    collection: &SceneCollection,
    item: &SceneItem,
    lists: &CaptureLists,
) -> Vec<MenuLine> {
    let ItemContent::Source(id) = item.content else {
        return Vec::new();
    };
    let Some(source) = collection.source(id) else {
        return Vec::new();
    };
    let mut lines = vec![MenuLine::Section(kind_label(source.kind.tag()))];
    match &source.kind {
        SourceKind::Display { target, cursor } | SourceKind::Window { target, cursor } => {
            let (kind, list) = match &source.kind {
                SourceKind::Display { .. } => (TargetKind::Display, &lists.displays),
                _ => (TargetKind::Window, &lists.windows),
            };
            lines.extend(target_lines(id, target.as_ref(), list, kind.captions()));
            if kind == TargetKind::Display {
                lines.extend(area_lines(id, source.region));
            }
            let label = if *cursor {
                say(Key::RailHideCursor)
            } else {
                say(Key::RailShowCursor)
            };
            lines.push(entry(label, &[], Command::SetCursor(id, !cursor)));
        }
        SourceKind::Image { file } => {
            if let Some(name) = file.as_deref().and_then(file_name) {
                lines.push(MenuLine::Caption(name));
            }
            lines.push(entry(
                say(Key::RailChooseImage),
                &[],
                Command::ChooseImage(id),
            ));
        }
        SourceKind::Color { rgba, .. } => {
            lines.extend(COLORS.iter().map(|(name, value)| {
                hinted(
                    entry(say(*name), &[], Command::SetColor(id, *value)),
                    (value == rgba).then(|| say(IN_USE)),
                )
            }));
        }
        SourceKind::Text {
            size_px,
            rgba,
            align,
            outline,
            ..
        } => {
            lines.push(entry(
                say(Key::RailEditText),
                &[],
                Command::EditText(item.id),
            ));
            lines.extend(text_lines(id, *size_px, *rgba, *align, *outline));
        }
        SourceKind::Slideshow(show) => {
            lines.extend(super::slideshow_settings::slideshow_lines(id, show));
        }
        SourceKind::VideoFile(video) => {
            lines.extend(super::video_file_settings::video_file_lines(id, video));
        }
        SourceKind::Browser(browser) => {
            lines.extend(super::browser_settings::browser_lines(id, item.id, browser));
        }
        SourceKind::ChatWidget(widget) => {
            lines.extend(super::widget_settings::chat_widget_lines(id, widget));
        }
        SourceKind::AlertWidget(widget) => {
            lines.extend(super::widget_settings::alert_widget_lines(id, widget));
        }
        SourceKind::MediaPlaylist(playlist) => {
            lines.extend(super::media_settings::playlist_lines(id, playlist));
        }
        SourceKind::Network(network) => {
            lines.extend(super::network_settings::network_lines(item.id, network));
        }
        SourceKind::AudioFile(audio) => {
            lines.extend(super::media_settings::audio_file_lines(id, audio));
        }
        SourceKind::VideoDevice { device, mode } => {
            lines.extend(device_lines(
                id,
                device.as_ref(),
                *mode,
                &lists.devices,
                &lists.modes,
            ));
        }
        SourceKind::Plugin { plugin } => {
            lines.extend(plugin_lines(id, plugin.as_ref(), &lists.plugins));
        }
    }
    lines.push(MenuLine::Separator);
    lines
}

/// The area a display source keeps, and the entry opening its picker
/// (ADR-0196).
fn area_lines(source: SourceId, region: Option<SourceRegion>) -> Vec<MenuLine> {
    let area = region.map_or_else(
        || say(Key::RailAreaWhole).to_owned(),
        |region| {
            say_with(
                Key::RailArea,
                &[
                    ("width", &region.width.to_string()),
                    ("height", &region.height.to_string()),
                    ("x", &region.x.to_string()),
                    ("y", &region.y.to_string()),
                ],
            )
        },
    );
    vec![
        MenuLine::Caption(area),
        entry(
            say(Key::RailDisplayAndArea),
            &[],
            Command::ChooseArea(source),
        ),
    ]
}

/// The settings of a text source in a few lines, so that its menu stays
/// as short as a color source's: each entry shows the setting in use and
/// moves to the next one, and two entries step the size.
fn text_lines(
    source: SourceId,
    size_px: u32,
    rgba: u32,
    align: TextAlign,
    outline: Option<TextOutline>,
) -> Vec<MenuLine> {
    let command = |edit| Command::Text(source, edit);
    let next_align = TextAlign::ALL[(TextAlign::ALL
        .iter()
        .position(|&each| each == align)
        .unwrap_or(0)
        + 1)
        % TextAlign::ALL.len()];
    let color = TEXT_COLORS.iter().position(|&(_, value)| value == rgba);
    let next_color = TEXT_COLORS[color.map_or(0, |at| (at + 1) % TEXT_COLORS.len())].1;
    let line = TEXT_OUTLINES.iter().position(|&(_, each)| each == outline);
    let next_outline = TEXT_OUTLINES[line.map_or(0, |at| (at + 1) % TEXT_OUTLINES.len())].1;
    let larger = TEXT_SIZES.iter().copied().find(|&each| each > size_px);
    let smaller = TEXT_SIZES
        .iter()
        .rev()
        .copied()
        .find(|&each| each < size_px);
    vec![
        hinted(
            entry(
                say(Key::RailAlignment),
                &[],
                command(TextEdit::Align(next_align)),
            ),
            Some(align_words(align)),
        ),
        MenuLine::Caption(say_with(
            Key::RailTextSize,
            &[("size", &size_px.to_string())],
        )),
        entry_unless(
            say(Key::RailLargerText),
            &[],
            command(TextEdit::Size(larger.unwrap_or(size_px))),
            larger
                .is_none()
                .then(|| say(Key::RailLargestSize).to_owned()),
        ),
        entry_unless(
            say(Key::RailSmallerText),
            &[],
            command(TextEdit::Size(smaller.unwrap_or(size_px))),
            smaller
                .is_none()
                .then(|| say(Key::RailSmallestSize).to_owned()),
        ),
        hinted(
            entry(
                say(Key::RailTextColor),
                &[],
                command(TextEdit::Color(next_color)),
            ),
            Some(say(
                color.map_or(Key::SlideshowOther, |at| TEXT_COLORS[at].0)
            )),
        ),
        hinted(
            entry(
                say(Key::RailOutline),
                &[],
                command(TextEdit::Outline(next_outline)),
            ),
            Some(say(
                line.map_or(Key::SlideshowOther, |at| TEXT_OUTLINES[at].0)
            )),
        ),
    ]
}

/// One entry per display or window, the one in use marked; a note when
/// there is none or when the chosen one is gone.
pub(super) fn target_lines(
    source: SourceId,
    current: Option<&CaptureTarget>,
    targets: &Targets,
    captions: [Key; 3],
) -> Vec<MenuLine> {
    let [loading, none, missing] = captions.map(say);
    let list = match targets {
        Targets::Loading => return vec![MenuLine::Caption(loading.into())],
        Targets::Failed(reason) => {
            return vec![MenuLine::Caption(service_words(reason))];
        }
        Targets::Listed(list) if list.is_empty() => return vec![MenuLine::Caption(none.into())],
        Targets::Listed(list) => list,
    };
    let in_use = |target: &CaptureTarget| current.is_some_and(|chosen| chosen.key == target.key);
    let mut lines: Vec<MenuLine> = list
        .iter()
        .enumerate()
        .filter(|(index, target)| *index < MOST_LISTED || in_use(target))
        .map(|(index, target)| {
            hinted(
                entry(
                    target_label(target),
                    &[],
                    Command::ChooseTarget(source, index),
                ),
                in_use(target).then(|| say(IN_USE)),
            )
        })
        .collect();
    let hidden = list
        .iter()
        .skip(MOST_LISTED)
        .filter(|target| !in_use(target))
        .count();
    if hidden > 0 {
        lines.push(MenuLine::Caption(say_with(
            Key::DeviceMoreNotListed,
            &[("count", &hidden.to_string())],
        )));
    }
    if current.is_some() && !list.iter().any(in_use) {
        lines.push(MenuLine::Caption(missing.into()));
    }
    lines
}

/// How `target` reads in the menu: its own label, or for the source that
/// follows the full-screen game a name in the interface's language.
fn target_label(target: &CaptureTarget) -> String {
    if target.key == GAME_SOURCE_ID {
        text(Key::SourceFullScreenGame, current()).to_owned()
    } else {
        super::model::target_label(&target.label)
    }
}

/// The text of the text source `item` of `scene` shows, if it shows one.
pub(super) fn item_text(
    collection: &SceneCollection,
    scene: SceneId,
    item: SceneItemId,
) -> Option<String> {
    let ItemContent::Source(source) = collection.item(scene, item)?.content else {
        return None;
    };
    match &collection.source(source)?.kind {
        SourceKind::Text { text, .. } => Some(text.clone()),
        SourceKind::Network(network) => Some(network.address.clone().unwrap_or_default()),
        _ => None,
    }
}

/// `text` for the one-line field: a line break is written `\n` and a
/// backslash `\\`, so that the field gives back exactly the same text.
pub(super) fn escape_text(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\\' => escaped.push_str("\\\\"),
            '\n' => escaped.push_str("\\n"),
            other => escaped.push(other),
        }
    }
    escaped
}

/// The text typed in the one-line field: `\n` is a line break and `\\`
/// a backslash; any other backslash stays as typed.
pub(super) fn unescape_text(typed: &str) -> String {
    let mut text = String::with_capacity(typed.len());
    let mut chars = typed.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.peek() {
                Some('n') => {
                    chars.next();
                    text.push('\n');
                    continue;
                }
                Some('\\') => {
                    chars.next();
                    text.push('\\');
                    continue;
                }
                _ => {}
            }
        }
        text.push(c);
    }
    text
}

/// `kind` with `edit` applied, if it is a text source and `edit` changes
/// it.
fn edited_text(kind: &SourceKind, edit: TextEdit) -> Option<SourceKind> {
    let SourceKind::Text {
        text,
        size_px,
        rgba,
        align,
        outline,
    } = kind
    else {
        return None;
    };
    let (mut size_px, mut rgba, mut align, mut outline) = (*size_px, *rgba, *align, *outline);
    match edit {
        TextEdit::Align(value) => align = value,
        TextEdit::Size(value) => size_px = value,
        TextEdit::Color(value) => rgba = value,
        TextEdit::Outline(value) => outline = value,
    }
    let edited = SourceKind::Text {
        text: text.clone(),
        size_px,
        rgba,
        align,
        outline,
    };
    (edited != *kind).then_some(edited)
}

/// The last part of `file`, shown in the menu.
fn file_name(file: &str) -> Option<String> {
    Path::new(file)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
}

impl ScenesRail {
    /// List the displays or the windows again if `kind` is the menu of a
    /// display or window source.
    pub(super) fn refresh_targets_for(&mut self, kind: MenuKind, cx: &mut Context<'_, Self>) {
        let MenuKind::Item(item) = kind else {
            return;
        };
        if let Some((_, chosen)) = self.video_device_of(item) {
            self.refresh_devices(chosen, cx);
            return;
        }
        if self.shows_plugin(item) {
            self.refresh_plugins(cx);
            return;
        }
        let Some(target) = self
            .active_scene()
            .and_then(|scene| scene.item(item))
            .and_then(|item| match item.content {
                ItemContent::Source(id) => self.snapshot.source(id),
                _ => None,
            })
            .and_then(|source| TargetKind::of(&source.kind))
        else {
            return;
        };
        let task = match target {
            TargetKind::Display => &self.displays_task,
            TargetKind::Window => &self.windows_task,
        };
        if task.is_some() {
            return;
        }
        let targets = Arc::clone(&cx.global::<UiServices>().capture_targets);
        let spawned = cx.spawn(async move |this, cx| {
            let listed = cx
                .background_executor()
                .spawn(async move {
                    match target {
                        TargetKind::Display => targets.displays(),
                        TargetKind::Window => targets.windows(),
                    }
                })
                .await;
            this.update(cx, |rail, cx| {
                let listed = match listed {
                    Ok(list) => Targets::Listed(list),
                    Err(reason) => Targets::Failed(reason),
                };
                match target {
                    TargetKind::Display => {
                        rail.displays_task = None;
                        rail.captures.displays = listed;
                    }
                    TargetKind::Window => {
                        rail.windows_task = None;
                        rail.captures.windows = listed;
                    }
                }
                // Entries moved: a menu opened from the keyboard starts on
                // the first one again.
                if let Some(open) = rail.menu.as_ref() {
                    if open.highlighted.is_some() {
                        let first = first_available(&rail.menu_lines(open.kind));
                        if let Some(open) = rail.menu.as_mut() {
                            open.highlighted = first;
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        });
        match target {
            TargetKind::Display => self.displays_task = Some(spawned),
            TargetKind::Window => self.windows_task = Some(spawned),
        }
    }

    /// The kind of `source` now, if it still exists.
    pub(super) fn source_kind(&self, source: SourceId) -> Option<SourceKind> {
        self.snapshot.source(source).map(|found| found.kind.clone())
    }

    pub(super) fn set_kind(
        &mut self,
        source: SourceId,
        kind: SourceKind,
        cx: &mut Context<'_, Self>,
    ) {
        self.pane = Pane::Sources;
        let result = self.service().set_source_kind(source, kind, None);
        self.apply(result, cx);
    }

    /// Capture display or window number `index` of the list shown.
    pub(super) fn choose_target(
        &mut self,
        source: SourceId,
        index: usize,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(kind) = self.source_kind(source) else {
            return;
        };
        if matches!(kind, SourceKind::VideoDevice { .. }) {
            self.choose_device(source, index, cx);
            return;
        }
        if matches!(kind, SourceKind::Plugin { .. }) {
            self.choose_plugin(source, index, cx);
            return;
        }
        let Some(target) = TargetKind::of(&kind) else {
            return;
        };
        let list = match target {
            TargetKind::Display => &self.captures.displays,
            TargetKind::Window => &self.captures.windows,
        };
        let Targets::Listed(list) = list else {
            return;
        };
        let Some(chosen) = list.get(index).cloned() else {
            return;
        };
        let kind = match kind {
            SourceKind::Display {
                target: Some(now), ..
            }
            | SourceKind::Window {
                target: Some(now), ..
            } if now.key == chosen.key => return,
            SourceKind::Display { cursor, .. } => {
                // An area belongs to the display it was drawn on: another
                // display is kept whole, in the same undo step (ADR-0196).
                let kind = SourceKind::Display {
                    target: Some(chosen),
                    cursor,
                };
                self.pane = Pane::Sources;
                let result = self
                    .service()
                    .set_source_kind_and_region(source, kind, None);
                self.apply(result, cx);
                return;
            }
            SourceKind::Window { cursor, .. } => SourceKind::Window {
                target: Some(chosen),
                cursor,
            },
            _ => return,
        };
        self.set_kind(source, kind, cx);
    }

    /// Show or hide the cursor of a display or window source.
    pub(super) fn set_cursor(
        &mut self,
        source: SourceId,
        cursor: bool,
        cx: &mut Context<'_, Self>,
    ) {
        match self.source_kind(source) {
            Some(SourceKind::Display { target, .. }) => {
                self.set_kind(source, SourceKind::Display { target, cursor }, cx);
            }
            Some(SourceKind::Window { target, .. }) => {
                self.set_kind(source, SourceKind::Window { target, cursor }, cx);
            }
            _ => {}
        }
    }

    /// Fill a color source with `rgba`.
    pub(super) fn set_color(&mut self, source: SourceId, rgba: u32, cx: &mut Context<'_, Self>) {
        if let Some(SourceKind::Color { rgba: now, size }) = self.source_kind(source) {
            if now != rgba {
                self.set_kind(source, SourceKind::Color { rgba, size }, cx);
            }
        }
    }

    /// Whether `item` shows a network source, whose address is typed
    /// where a text source's text is.
    pub(super) fn is_network(&self, scene: SceneId, item: SceneItemId) -> bool {
        let source = match self.snapshot.item(scene, item).map(|found| &found.content) {
            Some(ItemContent::Source(source)) => self.snapshot.source(*source),
            _ => None,
        };
        source.is_some_and(|source| matches!(source.kind, SourceKind::Network(_)))
    }

    /// Show `text` in the text source `item` of `scene` shows.
    pub(super) fn set_item_text(
        &mut self,
        scene: SceneId,
        item: SceneItemId,
        text: String,
    ) -> Result<(), SceneError> {
        let Some(ItemContent::Source(source)) = self
            .snapshot
            .item(scene, item)
            .map(|found| found.content.clone())
        else {
            return Ok(());
        };
        let kind = match self.source_kind(source) {
            Some(SourceKind::Text {
                size_px,
                rgba,
                align,
                outline,
                ..
            }) => SourceKind::Text {
                text,
                size_px,
                rgba,
                align,
                outline,
            },
            Some(SourceKind::Network(_)) => SourceKind::Network(NetworkSource {
                address: super::network_settings::typed_address(&text),
            }),
            _ => return Ok(()),
        };
        self.service().set_source_kind(source, kind, None)
    }

    /// Change one setting of a text source.
    pub(super) fn edit_text(
        &mut self,
        source: SourceId,
        edit: TextEdit,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(now) = self.source_kind(source) else {
            return;
        };
        if let Some(kind) = edited_text(&now, edit) {
            self.set_kind(source, kind, cx);
        }
    }

    /// Ask for an image file and show it in an image source.
    pub(super) fn choose_image(&mut self, source: SourceId, cx: &mut Context<'_, Self>) {
        self.pane = Pane::Sources;
        let picked = pick_path(OpenRequest::file(say(Key::SlideshowChoosePrompt)), cx);
        let opened = self.collection.opened;
        cx.spawn(async move |this, cx| {
            let path = match picked.await {
                Picked::Chosen(path) => path,
                Picked::Cancelled => return,
                Picked::Failed => {
                    this.update(cx, |rail, cx| {
                        rail.notice = Some((Pane::Sources, say(Key::SlideshowNoDialog).into()));
                        cx.notify();
                    })
                    .ok();
                    return;
                }
            };
            this.update(cx, |rail, cx| {
                if !rail.still_edits(opened) {
                    return;
                }
                let Some(file) = path.to_str() else {
                    rail.notice = Some((Pane::Sources, say(Key::SlideshowBadPath).into()));
                    cx.notify();
                    return;
                };
                if matches!(rail.source_kind(source), Some(SourceKind::Image { .. })) {
                    let kind = SourceKind::Image {
                        file: Some(file.to_owned()),
                    };
                    rail.set_kind(source, kind, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Place `item` of the active scene on the canvas as `how` says.
    pub(super) fn arrange_item(
        &mut self,
        item: SceneItemId,
        how: Arrangement,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(scene) = self.active else {
            return;
        };
        let Some(transform) = self
            .active_scene()
            .and_then(|found| found.item(item))
            .map(|found| found.transform)
        else {
            return;
        };
        let canvas = PreviewConfig::DEFAULT.canvas;
        self.pane = Pane::Sources;
        let arranged = match how {
            Arrangement::Fit | Arrangement::Stretch => {
                let parent = self
                    .active_scene()
                    .and_then(|found| arrange::parent_of(found, item))
                    .unwrap_or(Affine2::IDENTITY);
                let fit = if how == Arrangement::Fit {
                    BoundsFit::Contain
                } else {
                    BoundsFit::Stretch
                };
                arrange::filled(transform, parent, canvas, fit)
            }
            Arrangement::Reset => Transform::IDENTITY,
            Arrangement::Center => {
                let sizes = cx.global::<UiServices>().preview.source_sizes();
                let layout = arrange::layout(&self.snapshot, scene, canvas, &|source| {
                    sizes.get(&source).copied()
                });
                let Some(placed) = layout.item(item) else {
                    self.notice = Some((Pane::Sources, say(Key::RailSizeUnknown).into()));
                    cx.notify();
                    return;
                };
                arrange::centered(placed, canvas)
            }
        };
        let result = self
            .service()
            .set_item_transform(scene, item, arranged, None);
        self.apply(result, cx);
    }
}
#[cfg(test)]
mod tests {
    use openrecord_application::services::scene::SceneService;
    use openrecord_domain::source::SourceKindTag;

    use super::*;
    use crate::views::production::scenes::menus::MenuEntry;

    fn labels(lines: &[MenuLine]) -> Vec<String> {
        lines
            .iter()
            .map(|line| match line {
                MenuLine::Entry(entry) => match entry.hint {
                    Some(hint) => format!("{} [{hint}]", entry.label),
                    None => entry.label.clone(),
                },
                MenuLine::Section(title) => format!("# {title}"),
                MenuLine::Caption(text) => format!("({text})"),
                MenuLine::Separator => "---".to_owned(),
            })
            .collect()
    }

    fn target(key: &str, label: &str) -> CaptureTarget {
        CaptureTarget {
            key: key.to_owned(),
            label: label.to_owned(),
        }
    }

    /// The settings of a new source of `kind` after `edit`.
    fn settings(
        tag: SourceKindTag,
        edit: impl FnOnce(&SceneService, SourceId),
        lists: &CaptureLists,
    ) -> Vec<String> {
        let service = SceneService::in_memory();
        let scene = service.add_scene(Some("Main")).unwrap();
        let (source, item) = service
            .add_source(scene, tag.default_kind(), Some("Source"))
            .unwrap();
        edit(&service, source);
        let snapshot = service.snapshot();
        let found = snapshot.scene(scene).unwrap().item(item).unwrap();
        labels(&settings_lines(&snapshot, found, lists))
    }

    #[test]
    fn a_display_source_lists_the_displays_and_marks_the_one_in_use() {
        let listed = CaptureLists {
            displays: Targets::Listed(vec![target("a", "Display 1"), target("b", "Display 2")]),
            windows: Targets::Loading,
            ..CaptureLists::default()
        };
        let choose_b = |service: &SceneService, source| {
            let kind = SourceKind::Display {
                target: Some(target("b", "Display 2")),
                cursor: true,
            };
            service.set_source_kind(source, kind, None).unwrap();
        };
        assert_eq!(
            settings(SourceKindTag::Display, choose_b, &listed),
            [
                "# Display",
                "Display 1",
                "Display 2 [In use]",
                "(Area: whole display)",
                "Display and area…",
                "Hide cursor",
                "---"
            ]
        );
        let choose_c = |service: &SceneService, source| {
            let kind = SourceKind::Display {
                target: Some(target("c", "Display 3")),
                cursor: false,
            };
            service.set_source_kind(source, kind, None).unwrap();
        };
        let lines = settings(SourceKindTag::Display, choose_c, &listed);
        assert!(lines.contains(&"(The chosen display is not connected.)".to_owned()));
        assert!(lines.contains(&"Show cursor".to_owned()));
        let loading = settings(SourceKindTag::Display, |_, _| {}, &CaptureLists::default());
        assert_eq!(loading[1], "(Looking for displays…)");
        let failed = CaptureLists {
            displays: Targets::Failed("Not on this system.".into()),
            windows: Targets::Loading,
            ..CaptureLists::default()
        };
        let lines = settings(SourceKindTag::Display, |_, _| {}, &failed);
        assert_eq!(lines[1], "(Not on this system.)");
    }

    #[test]
    fn a_window_source_offers_the_full_screen_game_before_the_windows() {
        let listed = CaptureLists {
            windows: Targets::Listed(vec![
                target(GAME_SOURCE_ID, "what the adapter calls it"),
                target("w1", "Editor"),
            ]),
            ..CaptureLists::default()
        };
        let choose = |service: &SceneService, source| {
            let kind = SourceKind::Window {
                target: Some(target(GAME_SOURCE_ID, "saved")),
                cursor: true,
            };
            service.set_source_kind(source, kind, None).unwrap();
        };
        assert_eq!(
            settings(SourceKindTag::Window, choose, &listed),
            [
                "# Window",
                "Full-screen game [In use]",
                "Editor",
                "Hide cursor",
                "---"
            ]
        );
    }

    #[test]
    fn a_window_source_lists_the_windows_and_says_when_its_window_closed() {
        let listed = CaptureLists {
            displays: Targets::Listed(vec![target("d", "Display 1")]),
            windows: Targets::Listed(vec![target("w1", "Editor"), target("w2", "Browser")]),
            ..CaptureLists::default()
        };
        let choose = |key: &'static str, cursor: bool| {
            move |service: &SceneService, source| {
                let kind = SourceKind::Window {
                    target: Some(target(key, "Old title")),
                    cursor,
                };
                service.set_source_kind(source, kind, None).unwrap();
            }
        };
        assert_eq!(
            settings(SourceKindTag::Window, choose("w2", true), &listed),
            [
                "# Window",
                "Editor",
                "Browser [In use]",
                "Hide cursor",
                "---"
            ]
        );
        let lines = settings(SourceKindTag::Window, choose("gone", false), &listed);
        assert!(lines.contains(&"(The chosen window is not open.)".to_owned()));
        assert!(lines.contains(&"Show cursor".to_owned()));
        assert!(!lines.contains(&"Display 1".to_owned()), "windows only");
        let loading = settings(SourceKindTag::Window, |_, _| {}, &CaptureLists::default());
        assert_eq!(loading[1], "(Looking for windows…)");
        let empty = CaptureLists {
            displays: Targets::Loading,
            windows: Targets::Listed(Vec::new()),
            ..CaptureLists::default()
        };
        let lines = settings(SourceKindTag::Window, |_, _| {}, &empty);
        assert_eq!(lines[1], "(No window found.)");
    }

    #[test]
    fn a_long_window_list_shows_the_front_ones_and_the_one_in_use() {
        let windows: Vec<_> = (0..20)
            .map(|n| target(&format!("w{n}"), &format!("Window {n}")))
            .collect();
        let lists = CaptureLists {
            displays: Targets::Loading,
            windows: Targets::Listed(windows),
            ..CaptureLists::default()
        };
        let choose_last = |service: &SceneService, source| {
            let kind = SourceKind::Window {
                target: Some(target("w19", "Window 19")),
                cursor: true,
            };
            service.set_source_kind(source, kind, None).unwrap();
        };
        let lines = settings(SourceKindTag::Window, choose_last, &lists);
        let entries: Vec<_> = lines.iter().filter(|l| l.starts_with("Window")).collect();
        assert_eq!(entries.len(), MOST_LISTED + 1);
        assert_eq!(entries[MOST_LISTED], "Window 19 [In use]");
        assert!(lines.contains(&"(7 more not listed.)".to_owned()));
        let lines = settings(SourceKindTag::Window, |_, _| {}, &lists);
        assert!(lines.contains(&"(8 more not listed.)".to_owned()));
    }

    #[test]
    fn image_color_and_other_sources_offer_their_own_settings() {
        let none = CaptureLists::default();
        let lines = settings(SourceKindTag::Image, |_, _| {}, &none);
        assert_eq!(lines, ["# Image", "Choose image…", "---"]);
        let chosen = |service: &SceneService, source| {
            let kind = SourceKind::Image {
                file: Some("C:/pictures/logo.png".into()),
            };
            service.set_source_kind(source, kind, None).unwrap();
        };
        let lines = settings(SourceKindTag::Image, chosen, &none);
        assert_eq!(lines[1], "(logo.png)");

        let lines = settings(SourceKindTag::Color, |_, _| {}, &none);
        assert_eq!(lines[1], "Violet [In use]");
        assert_eq!(lines.len(), COLORS.len() + 2);

        let lines = settings(SourceKindTag::VideoDevice, |_, _| {}, &none);
        assert_eq!(lines[1], "(Looking for cameras and capture cards…)");
    }

    #[test]
    fn a_text_source_offers_its_alignment_size_color_and_outline() {
        let none = CaptureLists::default();
        assert_eq!(
            settings(SourceKindTag::Text, |_, _| {}, &none),
            [
                "# Text",
                "Edit text…",
                "Alignment [Left]",
                "(Size: 64 px)",
                "Larger text",
                "Smaller text",
                "Text color [White]",
                "Outline [None]",
                "---"
            ]
        );
    }

    /// The text settings of a source styled as `kind`, as entries.
    fn text_entries(kind: SourceKind) -> Vec<MenuEntry> {
        let service = SceneService::in_memory();
        let scene = service.add_scene(Some("Main")).unwrap();
        let (_, item) = service.add_source(scene, kind, Some("Text")).unwrap();
        let snapshot = service.snapshot();
        let found = snapshot.scene(scene).unwrap().item(item).unwrap();
        settings_lines(&snapshot, found, &CaptureLists::default())
            .into_iter()
            .filter_map(|line| match line {
                MenuLine::Entry(entry) => Some(entry),
                _ => None,
            })
            .collect()
    }

    fn text(size_px: u32, rgba: u32, align: TextAlign, outline: Option<TextOutline>) -> SourceKind {
        SourceKind::Text {
            text: "Live".into(),
            size_px,
            rgba,
            align,
            outline,
        }
    }

    #[test]
    fn each_text_entry_moves_its_setting_to_the_next_one() {
        let edits = |entries: &[MenuEntry]| -> Vec<Option<TextEdit>> {
            entries
                .iter()
                .map(|entry| match entry.command {
                    Command::Text(_, edit) => Some(edit),
                    _ => None,
                })
                .collect()
        };
        let plain = text_entries(text(64, 0xFFFF_FFFF, TextAlign::Left, None));
        assert_eq!(
            edits(&plain),
            [
                None,
                Some(TextEdit::Align(TextAlign::Center)),
                Some(TextEdit::Size(96)),
                Some(TextEdit::Size(48)),
                Some(TextEdit::Color(0x0000_00FF)),
                Some(TextEdit::Outline(TEXT_OUTLINES[1].1)),
            ]
        );
        assert!(plain.iter().all(|entry| entry.disabled.is_none()));

        // The last of each list goes back to the first; a size between two
        // steps to its neighbours.
        let last = text_entries(text(80, 0x8080_80FF, TextAlign::Right, TEXT_OUTLINES[2].1));
        assert_eq!(
            edits(&last)[1..],
            [
                Some(TextEdit::Align(TextAlign::Left)),
                Some(TextEdit::Size(96)),
                Some(TextEdit::Size(64)),
                Some(TextEdit::Color(0xFFFF_FFFF)),
                Some(TextEdit::Outline(None)),
            ]
        );
        assert_eq!(last[4].hint, Some("Grey"));
        assert_eq!(last[5].hint, Some("Thick"));

        // A colour or an outline from elsewhere says so and starts the
        // list again.
        let custom = Some(TextOutline {
            width_px: 9,
            rgba: 0xFF00_00FF,
        });
        let other = text_entries(text(192, 0x1234_56FF, TextAlign::Center, custom));
        assert_eq!(other[4].hint, Some("Other"));
        assert_eq!(other[5].hint, Some("Other"));
        assert_eq!(edits(&other)[4], Some(TextEdit::Color(0xFFFF_FFFF)));
        assert_eq!(edits(&other)[5], Some(TextEdit::Outline(None)));
        // At either end of the sizes, one step is unavailable.
        assert!(other[2].disabled.is_some(), "no size past 192 px");
        assert!(other[3].disabled.is_none());
        let tiny = text_entries(text(16, 0xFFFF_FFFF, TextAlign::Left, None));
        assert!(tiny[2].disabled.is_none());
        assert!(tiny[3].disabled.is_some(), "no size under 16 px");
    }

    #[test]
    fn the_text_field_gives_back_exactly_the_text() {
        for text in [
            "",
            "Live",
            "Line one\nLine two",
            "\n\nend",
            "C:\\shows\\new",
            "a\\nb",
            "trailing\\",
            "😀 é\n\\\\",
        ] {
            assert_eq!(unescape_text(&escape_text(text)), text, "{text:?}");
            assert!(!escape_text(text).contains('\n'));
        }
        assert_eq!(escape_text("a\nb\\c"), "a\\nb\\\\c");
        // Typed by hand: a lone backslash stays.
        assert_eq!(unescape_text("50\\% \\t"), "50\\% \\t");
        assert_eq!(unescape_text("one\\ntwo"), "one\ntwo");
    }

    #[test]
    fn a_text_edit_changes_one_setting_and_only_text_sources() {
        let kind = SourceKindTag::Text.default_kind();
        let outline = TEXT_OUTLINES[1].1;
        let SourceKind::Text {
            text,
            size_px,
            rgba,
            align,
            outline: none,
        } = edited_text(&kind, TextEdit::Outline(outline)).unwrap()
        else {
            panic!("a text kind");
        };
        assert_eq!((text.as_str(), size_px, rgba), ("Text", 64, 0xFFFF_FFFF));
        assert_eq!(align, TextAlign::Left);
        assert_eq!(none, outline);
        let SourceKind::Text { size_px, .. } = edited_text(&kind, TextEdit::Size(128)).unwrap()
        else {
            panic!("a text kind");
        };
        assert_eq!(size_px, 128);
        let SourceKind::Text { align, .. } =
            edited_text(&kind, TextEdit::Align(TextAlign::Center)).unwrap()
        else {
            panic!("a text kind");
        };
        assert_eq!(align, TextAlign::Center);
        // No change, or not a text source: nothing to do.
        assert_eq!(edited_text(&kind, TextEdit::Color(0xFFFF_FFFF)), None);
        assert_eq!(edited_text(&kind, TextEdit::Size(64)), None);
        let color = SourceKindTag::Color.default_kind();
        assert_eq!(edited_text(&color, TextEdit::Size(32)), None);
    }

    #[test]
    fn fitting_to_the_canvas_keeps_the_crop_and_the_mirror() {
        use openrecord_domain::scene::Vec2;

        let mut transform = Transform::IDENTITY;
        transform.position = Vec2::new(300.0, 200.0);
        transform.scale = Vec2::new(-0.5, 0.5);
        transform.rotation_deg = 45.0;
        transform.crop.left = 10;
        let canvas = PreviewConfig::DEFAULT.canvas;
        let fitted = arrange::filled(transform, Affine2::IDENTITY, canvas, BoundsFit::Contain);
        assert_eq!(fitted.position, Vec2::ZERO);
        assert!(fitted.rotation_deg.abs() < f32::EPSILON);
        assert_eq!(fitted.scale, transform.scale);
        assert_eq!(fitted.crop, transform.crop);
        let bounds = fitted.bounds.unwrap();
        assert_eq!(bounds.size, Vec2::new(1920.0, 1080.0));
        assert_eq!(bounds.fit, BoundsFit::Contain);
    }
}

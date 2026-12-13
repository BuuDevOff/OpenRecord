//! A source's settings in its item's menu (ADR-0028): the display a
//! display source captures and whether it shows the cursor, the file of an
//! image source, the color of a color source, and placing an item on the
//! canvas (ADR-0029). Kinds the preview does not draw yet say so.
//!
//! The displays are listed on the background executor each time a display
//! source's menu opens; the menu shows the previous list meanwhile.

use std::path::Path;
use std::sync::Arc;

use gpui::{Context, PathPromptOptions};
use openrecord_application::services::program_preview::PreviewConfig;
use openrecord_domain::ids::{SceneItemId, SourceId};
use openrecord_domain::scene::{
    Affine2, BoundsFit, ItemContent, SceneCollection, SceneItem, Transform,
};
use openrecord_domain::source::{CaptureTarget, SourceKind, DEFAULT_COLOR_RGBA};

use super::menus::{entry, first_available, hinted, Arrangement, Command, MenuKind, MenuLine};
use super::{Pane, ScenesRail};
use crate::services::UiServices;
use crate::views::production::arrange;

/// The hint of the display or color a source uses now.
const IN_USE: &str = "In use";

/// Colors offered for color sources, as `0xRRGGBBAA`.
pub(super) const COLORS: [(&str, u32); 6] = [
    ("Violet", DEFAULT_COLOR_RGBA),
    ("Black", 0x00_00_00_FF),
    ("White", 0xFF_FF_FF_FF),
    ("Grey", 0x80_80_80_FF),
    ("Chroma green", 0x00_B1_40_FF),
    ("Chroma blue", 0x00_47_BB_FF),
];

/// The displays as the rail knows them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) enum Displays {
    /// Not listed yet.
    #[default]
    Loading,
    /// The connected displays, in the capture adapter's order.
    Listed(Vec<CaptureTarget>),
    /// Why they could not be listed.
    Failed(String),
}

/// The settings at the top of `item`'s menu, ending with a separator;
/// none for groups and nested scenes.
pub(super) fn settings_lines(
    collection: &SceneCollection,
    item: &SceneItem,
    displays: &Displays,
) -> Vec<MenuLine> {
    let ItemContent::Source(id) = item.content else {
        return Vec::new();
    };
    let Some(source) = collection.source(id) else {
        return Vec::new();
    };
    let mut lines = vec![MenuLine::Section(source.kind.tag().label())];
    match &source.kind {
        SourceKind::Display { target, cursor } => {
            lines.extend(display_lines(id, target.as_ref(), displays));
            let label = if *cursor {
                "Hide cursor"
            } else {
                "Show cursor"
            };
            lines.push(entry(label, &[], Command::SetCursor(id, !cursor)));
        }
        SourceKind::Image { file } => {
            if let Some(name) = file.as_deref().and_then(file_name) {
                lines.push(MenuLine::Caption(name));
            }
            lines.push(entry("Choose image…", &[], Command::ChooseImage(id)));
        }
        SourceKind::Color { rgba, .. } => {
            lines.extend(COLORS.iter().map(|(name, value)| {
                hinted(
                    entry(*name, &[], Command::SetColor(id, *value)),
                    (value == rgba).then_some(IN_USE),
                )
            }));
        }
        SourceKind::Window { .. } | SourceKind::VideoDevice { .. } | SourceKind::Text { .. } => {
            lines.push(MenuLine::Caption("Not available yet.".into()));
        }
    }
    lines.push(MenuLine::Separator);
    lines
}

/// One entry per display, the one in use marked; a note when there is
/// none or when the chosen one is not connected.
fn display_lines(
    source: SourceId,
    current: Option<&CaptureTarget>,
    displays: &Displays,
) -> Vec<MenuLine> {
    let list = match displays {
        Displays::Loading => return vec![MenuLine::Caption("Looking for displays…".into())],
        Displays::Failed(reason) => return vec![MenuLine::Caption(reason.clone())],
        Displays::Listed(list) if list.is_empty() => {
            return vec![MenuLine::Caption("No display found.".into())]
        }
        Displays::Listed(list) => list,
    };
    let in_use = |target: &CaptureTarget| current.is_some_and(|chosen| chosen.key == target.key);
    let mut lines: Vec<MenuLine> = list
        .iter()
        .enumerate()
        .map(|(index, target)| {
            hinted(
                entry(
                    target.label.clone(),
                    &[],
                    Command::ChooseDisplay(source, index),
                ),
                in_use(target).then_some(IN_USE),
            )
        })
        .collect();
    if current.is_some() && !list.iter().any(in_use) {
        lines.push(MenuLine::Caption(
            "The chosen display is not connected.".into(),
        ));
    }
    lines
}

/// The last part of `file`, shown in the menu.
fn file_name(file: &str) -> Option<String> {
    Path::new(file)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
}

impl ScenesRail {
    /// List the displays again if `kind` is the menu of a display source.
    pub(super) fn refresh_displays_for(&mut self, kind: MenuKind, cx: &mut Context<'_, Self>) {
        let MenuKind::Item(item) = kind else {
            return;
        };
        let is_display = self
            .active_scene()
            .and_then(|scene| scene.item(item))
            .and_then(|item| match item.content {
                ItemContent::Source(id) => self.snapshot.source(id),
                _ => None,
            })
            .is_some_and(|source| matches!(source.kind, SourceKind::Display { .. }));
        if !is_display || self.displays_task.is_some() {
            return;
        }
        let targets = Arc::clone(&cx.global::<UiServices>().capture_targets);
        self.displays_task = Some(cx.spawn(async move |this, cx| {
            let listed = cx
                .background_executor()
                .spawn(async move { targets.displays() })
                .await;
            this.update(cx, |rail, cx| {
                rail.displays_task = None;
                rail.displays = match listed {
                    Ok(list) => Displays::Listed(list),
                    Err(reason) => Displays::Failed(reason),
                };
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
        }));
    }

    /// The kind of `source` now, if it still exists.
    fn source_kind(&self, source: SourceId) -> Option<SourceKind> {
        self.snapshot.source(source).map(|found| found.kind.clone())
    }

    fn set_kind(&mut self, source: SourceId, kind: SourceKind, cx: &mut Context<'_, Self>) {
        self.pane = Pane::Sources;
        let result = self.service().set_source_kind(source, kind, None);
        self.apply(result, cx);
    }

    /// Capture display number `index` of the list shown.
    pub(super) fn choose_display(
        &mut self,
        source: SourceId,
        index: usize,
        cx: &mut Context<'_, Self>,
    ) {
        let Displays::Listed(list) = &self.displays else {
            return;
        };
        let Some(chosen) = list.get(index).cloned() else {
            return;
        };
        let Some(SourceKind::Display { target, cursor }) = self.source_kind(source) else {
            return;
        };
        if target
            .as_ref()
            .is_some_and(|target| target.key == chosen.key)
        {
            return;
        }
        let kind = SourceKind::Display {
            target: Some(chosen),
            cursor,
        };
        self.set_kind(source, kind, cx);
    }

    /// Show or hide the cursor of a display source.
    pub(super) fn set_cursor(
        &mut self,
        source: SourceId,
        cursor: bool,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(SourceKind::Display { target, .. }) = self.source_kind(source) {
            self.set_kind(source, SourceKind::Display { target, cursor }, cx);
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

    /// Ask for an image file and show it in an image source.
    pub(super) fn choose_image(&mut self, source: SourceId, cx: &mut Context<'_, Self>) {
        self.pane = Pane::Sources;
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose".into()),
        });
        cx.spawn(async move |this, cx| {
            let path = match picked.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                Ok(Ok(None)) | Err(_) => None,
                Ok(Err(_)) => {
                    this.update(cx, |rail, cx| {
                        rail.notice =
                            Some((Pane::Sources, "The system file dialog did not open.".into()));
                        cx.notify();
                    })
                    .ok();
                    None
                }
            };
            let Some(path) = path else {
                return;
            };
            this.update(cx, |rail, cx| {
                let Some(file) = path.to_str() else {
                    rail.notice = Some((Pane::Sources, "This file's path cannot be used.".into()));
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
                    self.notice = Some((
                        Pane::Sources,
                        "Its size is not known: show it in the preview first.".into(),
                    ));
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
        displays: &Displays,
    ) -> Vec<String> {
        let service = SceneService::in_memory();
        let scene = service.add_scene(Some("Main")).unwrap();
        let (source, item) = service
            .add_source(scene, tag.default_kind(), Some("Source"))
            .unwrap();
        edit(&service, source);
        let snapshot = service.snapshot();
        let found = snapshot.scene(scene).unwrap().item(item).unwrap();
        labels(&settings_lines(&snapshot, found, displays))
    }

    #[test]
    fn a_display_source_lists_the_displays_and_marks_the_one_in_use() {
        let listed = Displays::Listed(vec![target("a", "Display 1"), target("b", "Display 2")]);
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
        let loading = settings(SourceKindTag::Display, |_, _| {}, &Displays::Loading);
        assert_eq!(loading[1], "(Looking for displays…)");
        let failed = Displays::Failed("Not on this system.".into());
        let lines = settings(SourceKindTag::Display, |_, _| {}, &failed);
        assert_eq!(lines[1], "(Not on this system.)");
    }

    #[test]
    fn image_color_and_other_sources_offer_their_own_settings() {
        let none = Displays::Loading;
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

        for tag in [
            SourceKindTag::Window,
            SourceKindTag::VideoDevice,
            SourceKindTag::Text,
        ] {
            let lines = settings(tag, |_, _| {}, &none);
            assert_eq!(lines[1], "(Not available yet.)");
        }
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

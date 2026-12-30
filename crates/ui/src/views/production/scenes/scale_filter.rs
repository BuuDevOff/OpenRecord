//! The Scale filter entry of an item's menu (TASK.md 5.4, ADR-0293): how
//! its source is sampled when it is drawn at another size.

use gpui::Context;
use openrecord_domain::scene::{ItemContent, ScaleFilter, SceneItem};

use super::menus::{entry, hinted, Command, MenuLine};
use super::{Pane, ScenesRail};
use crate::locale::{current, text, Key, Language};
use crate::views::production::selection::ItemOn;

/// The name of `filter`, for its menu entry and its button.
pub(in crate::views::production) fn filter_name(
    filter: ScaleFilter,
    language: Language,
) -> &'static str {
    text(
        match filter {
            ScaleFilter::Automatic => Key::ScaleFilterAutomatic,
            ScaleFilter::Nearest => Key::ScaleFilterNearest,
            ScaleFilter::Bilinear => Key::ScaleFilterBilinear,
            ScaleFilter::Bicubic => Key::ScaleFilterBicubic,
            ScaleFilter::Area => Key::ScaleFilterArea,
        },
        language,
    )
}

/// The entry of `item`, which is `found`, in the language of the moment:
/// it shows the filter in use and moves to the next one, so the menu
/// stays short; the transform editor lists all five. None for a group or
/// a nested scene, whose items have their own.
pub(super) fn scale_filter_entry(item: ItemOn, found: &SceneItem) -> Option<MenuLine> {
    if !matches!(found.content, ItemContent::Source(_)) {
        return None;
    }
    let language = current();
    Some(hinted(
        entry(
            text(Key::ScaleFilterTitle, language),
            &[],
            Command::ScaleFilter(item, after(found.scale_filter)),
        ),
        Some(filter_name(found.scale_filter, language)),
    ))
}

/// The filter offered after `filter`, the first one after the last.
fn after(filter: ScaleFilter) -> ScaleFilter {
    ScaleFilter::ALL
        .into_iter()
        .cycle()
        .skip_while(|candidate| *candidate != filter)
        .nth(1)
        .unwrap_or_default()
}

impl ScenesRail {
    /// Sample the source of `item` with `filter`.
    pub(super) fn set_scale_filter(
        &mut self,
        item: ItemOn,
        filter: ScaleFilter,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(scene) = self.scene_id_on(item.canvas) else {
            return;
        };
        self.pane = Pane::Sources;
        let result = self
            .service()
            .set_item_scale_filter(scene, &[item.id], filter);
        self.apply(result, cx);
    }

    /// Give the source of `item` a blurred background, or take it away
    /// (ADR-0446).
    pub(super) fn set_blurred_background(
        &mut self,
        item: ItemOn,
        blurred: bool,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(scene) = self.scene_id_on(item.canvas) else {
            return;
        };
        self.pane = Pane::Sources;
        let result = self
            .service()
            .set_item_blurred_background(scene, item.id, blurred);
        self.apply(result, cx);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use gpui::{px, size, TestAppContext, VisualTestContext};
    use openrecord_application::services::scene::SceneService;
    use openrecord_domain::source::SourceKindTag;

    use super::super::menus::item_menu;
    use super::super::source_settings::CaptureLists;
    use super::*;
    use crate::locale::{self, LanguageChoice};
    use crate::services::UiServices;
    use crate::theme::{Appearance, ThemeSettings};
    use crate::views::production::ProductionView;

    /// What the entry named `label` shows in use, and what it does.
    fn found(lines: &[MenuLine], label: &str) -> Option<(&'static str, Command)> {
        lines.iter().find_map(|line| match line {
            MenuLine::Entry(entry) if entry.label == label => Some((entry.hint?, entry.command)),
            _ => None,
        })
    }

    #[test]
    fn the_item_menu_shows_the_filter_in_use_and_moves_to_the_next() {
        let service = Arc::new(SceneService::in_memory());
        let scene = service.add_scene(Some("Main")).unwrap();
        let inner = service.add_scene(Some("Inner")).unwrap();
        service.set_active(scene).unwrap();
        let kind = SourceKindTag::Color.default_kind();
        let (_, item) = service.add_source(scene, kind, Some("A")).unwrap();
        let nested = service.add_nested_scene(scene, inner).unwrap();
        let mut services = UiServices::in_memory();
        services.scenes.service = Arc::clone(&service);
        let mut app = TestAppContext::single();
        app.set_global(services);
        app.set_global(Appearance {
            settings: ThemeSettings::default(),
        });
        let window = app.open_window(size(px(1440.0), px(900.0)), |_, cx| ProductionView::new(cx));
        let view = window.root(&mut app).expect("the view");
        let mut cx = VisualTestContext::from_window(window.into(), &app);
        cx.run_until_parked();
        let rail = view.read_with(&cx, |view, _| view.scenes.clone());

        let menu = |item| {
            let snapshot = service.snapshot();
            let host = snapshot.scene(scene).unwrap();
            item_menu(
                &snapshot,
                host,
                ItemOn::pc(item),
                None,
                &[item],
                &CaptureLists::default(),
            )
        };
        let depth = service.undo_depth();
        for (shown, filter) in [
            ("Automatic", ScaleFilter::Nearest),
            ("Nearest", ScaleFilter::Bilinear),
            ("Bilinear", ScaleFilter::Bicubic),
            ("Bicubic", ScaleFilter::Area),
            ("Area", ScaleFilter::Automatic),
        ] {
            let (in_use, command) = found(&menu(item), "Scale filter").expect("the entry");
            assert_eq!(in_use, shown);
            rail.update_in(&mut cx, |rail, window, cx| {
                rail.run_command(command, window, cx);
            });
            assert_eq!(
                service.snapshot().item(scene, item).unwrap().scale_filter,
                filter
            );
        }
        assert_eq!(service.undo_depth(), depth + 5);
        // The blurred background is turned on and off by one entry.
        for (shown, blurred) in [("Off", true), ("On", false)] {
            let (in_use, command) = found(&menu(item), "Blurred background").expect("the entry");
            assert_eq!(in_use, shown);
            rail.update_in(&mut cx, |rail, window, cx| {
                rail.run_command(command, window, cx);
            });
            let snapshot = service.snapshot();
            assert_eq!(
                snapshot.item(scene, item).unwrap().blurred_background,
                blurred
            );
        }
        assert_eq!(service.undo_depth(), depth + 7);
        assert_eq!(found(&menu(nested), "Blurred background"), None);
        // A nested scene has none: its items have their own.
        assert_eq!(found(&menu(nested), "Scale filter"), None);

        cx.update(|_, cx| locale::choose(LanguageChoice::Fixed(Language::French), cx));
        let french = found(&menu(item), "Filtre d’échelle").expect("the entry");
        assert_eq!(french.0, "Automatique");
    }
}

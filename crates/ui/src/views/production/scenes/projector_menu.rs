//! The displays a scene, or the Preview, can be shown on, fullscreen, at
//! the end of a scene's menu and of the PC canvas's menu (ADR-0334).

use gpui::Context;
use openrecord_domain::projector::ProjectorSource;

use super::menus::{entry, hinted, Command, MenuKind, MenuLine};
use super::ScenesRail;
use crate::locale::{self, text, Key};
use crate::views::projector::control::{self, ScreenRow};

/// What the open menu can project, and the displays there were as it
/// opened.
#[derive(Default)]
pub(super) struct Projection(Option<(ProjectorSource, Vec<ScreenRow>)>);

impl ScenesRail {
    /// A menu of `kind` opens: list the displays for what it projects.
    pub(super) fn list_displays(&mut self, kind: MenuKind, cx: &Context<'_, Self>) {
        let source = match kind {
            _ if !control::available(cx) => None,
            MenuKind::Scene(scene) => control::scene_source(scene, cx),
            MenuKind::Canvas => control::preview_source(cx),
            _ => None,
        };
        self.projection =
            Projection(source.map(|source| (source, control::screen_rows(source, cx))));
    }

    /// The displays of the open menu; none where no projector can open.
    pub(super) fn projector_lines(&self) -> Vec<MenuLine> {
        let Some((_, rows)) = &self.projection.0 else {
            return Vec::new();
        };
        let title = text(Key::ProjectorButton, locale::current());
        let rows = rows
            .iter()
            .enumerate()
            .map(|(index, row)| hinted(entry(&*row.label, &[], Command::Project(index)), row.hint));
        [MenuLine::Separator, MenuLine::Section(title)]
            .into_iter()
            .chain(rows)
            .collect()
    }

    /// Show what the menu projects on its display number `index`, or close
    /// it when it is shown there.
    pub(super) fn project(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        if let Some((source, rows)) = std::mem::take(&mut self.projection).0 {
            if let Some(row) = rows.get(index) {
                control::toggle(source, &row.key, cx);
            }
        }
    }
}

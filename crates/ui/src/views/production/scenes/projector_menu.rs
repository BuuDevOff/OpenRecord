//! The displays a scene, or the Preview, can be shown on, fullscreen, at
//! the end of a scene's menu and of the menu of a canvas of the stage
//! (ADR-0334).

use gpui::{Context, Subscription};
use openrecord_domain::projector::ProjectorSource;

use super::menus::{entry, hinted, Command, MenuKind, MenuLine};
use super::ScenesRail;
use crate::locale::{self, text, Key};
use crate::views::projector::control::{self, ScreenRow};
use crate::views::projector::ProjectorHost;

/// What the open menu can project, and the displays there are.
#[derive(Default)]
pub(super) struct Projection(Option<Listed>);

struct Listed {
    source: ProjectorSource,
    rows: Vec<ScreenRow>,
    /// Lists them again as they or their names change.
    _follow: Subscription,
}

impl ScenesRail {
    /// A menu of `kind` opens: list the displays for what it projects.
    pub(super) fn list_displays(&mut self, kind: MenuKind, cx: &mut Context<'_, Self>) {
        let source = match kind {
            _ if !control::available(cx) => None,
            MenuKind::Scene(scene) => control::scene_source(scene, cx),
            MenuKind::Canvas(canvas) => control::preview_source_of(canvas, cx),
            _ => None,
        };
        self.projection = Projection(source.map(|source| Listed {
            source,
            rows: control::screen_rows(source, cx),
            _follow: cx.observe_global::<ProjectorHost>(Self::list_displays_again),
        }));
        if self.projection.0.is_some() {
            control::read_displays(cx);
        }
    }

    fn list_displays_again(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(listed) = &mut self.projection.0 {
            let rows = control::screen_rows(listed.source, cx);
            if listed.rows != rows {
                listed.rows = rows;
                cx.notify();
            }
        }
    }

    /// The displays of the open menu; none where no projector can open.
    pub(super) fn projector_lines(&self) -> Vec<MenuLine> {
        let Some(Listed { rows, .. }) = &self.projection.0 else {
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
        if let Some(Listed { source, rows, .. }) = std::mem::take(&mut self.projection).0 {
            if let Some(row) = rows.get(index) {
                control::toggle(source, &row.key, cx);
            }
        }
    }
}

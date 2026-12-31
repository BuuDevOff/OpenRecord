//! The Automation page (ADR-0466): the rules' own view under the page's
//! title. It is made when the page is first shown and kept, so that a rule
//! being edited is still there when the user comes back.

use gpui::{prelude::*, AnyElement, App, Context, Entity};

use super::page::{category_header, column};
use super::{SettingsCategory, SettingsView};
use crate::theme::Palette;
use crate::views::automation::AutomationView;

/// What the page keeps between frames.
#[derive(Debug, Default)]
pub(super) struct AutomationPage {
    view: Option<Entity<AutomationView>>,
    shown: bool,
}

impl AutomationPage {
    /// The page goes away: nothing is read for it any more.
    pub(super) fn leave(&mut self, cx: &mut App) {
        if std::mem::take(&mut self.shown) {
            if let Some(view) = &self.view {
                view.update(cx, |view, _| view.leave());
            }
        }
    }
}

impl SettingsView {
    /// The page.
    pub(super) fn render_automation(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let view = self
            .automation
            .view
            .get_or_insert_with(|| cx.new(AutomationView::new))
            .clone();
        if !std::mem::replace(&mut self.automation.shown, true) {
            view.update(cx, |view, _| view.shown());
        }
        let category = SettingsCategory::Automation;
        column()
            .child(category_header(
                category,
                crate::locale::language(cx),
                palette,
            ))
            .child(view)
            .into_any_element()
    }
}

//! What the registry's last list says of the plugins installed, above the
//! list in the Marketplace tab (ADR-0346): the versions it withdrew and
//! those it has an update for. Read from memory as the tab is shown.

use gpui::{prelude::*, AnyElement, Role, SharedString};

use super::browse::RegistryBrowser;
use super::look::Look;
use crate::locale::Language;
use crate::theme::Palette;
use crate::views::settings::news_text;

impl RegistryBrowser {
    /// One line for each installed plugin the list has news of.
    pub(super) fn news_lines(&self, language: Language, palette: &Palette) -> Vec<AnyElement> {
        let told = self.news.iter().flat_map(|news| &news.plugins);
        told.map(|news| {
            let said = SharedString::from(news_text(news, language));
            let color = if news.withdrawn {
                palette.error_text
            } else {
                palette.text
            };
            let id = SharedString::from(format!("marketplace-news-{}", news.id));
            let drawn = Look::line(said.clone(), color)
                .id(id.clone())
                .role(Role::Status)
                .aria_label(said);
            #[cfg(test)]
            let drawn = drawn.debug_selector(move || id.to_string());
            drawn.into_any_element()
        })
        .collect()
    }
}

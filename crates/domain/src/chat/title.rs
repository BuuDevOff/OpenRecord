//! The chat's title.

use std::collections::BTreeSet;

use crate::platform::{self, PlatformId};

/// Title of the chat when it shows more than one provider.
pub const GLOBAL_TITLE: &str = "Chat Global";

/// What the chat is called.
///
/// The chat is named after a provider only when exactly that provider is
/// selected. No selection (which shows every provider), several providers,
/// or a provider the catalog does not know (or the custom endpoint, which
/// has no chat) all keep the global title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChatTitle {
    /// The unified chat of every selected provider.
    Global,
    /// The chat of one provider, from the catalog.
    Provider {
        /// The provider.
        platform: PlatformId,
        /// Its display name in the catalog.
        name: &'static str,
    },
}

impl ChatTitle {
    /// The title for the providers in `selected`.
    #[must_use]
    pub fn for_selection(selected: &BTreeSet<PlatformId>) -> Self {
        let mut providers = selected.iter();
        let (Some(only), None) = (providers.next(), providers.next()) else {
            return Self::Global;
        };
        match platform::find(only) {
            Some(info) if !info.is_custom() && !info.is_plugin() => Self::Provider {
                platform: only.clone(),
                name: info.name,
            },
            _ => Self::Global,
        }
    }

    /// The title as shown, such as `Chat Global` or `Twitch Chat`.
    #[must_use]
    pub fn label(&self) -> String {
        match self {
            Self::Global => GLOBAL_TITLE.to_owned(),
            Self::Provider { name, .. } => format!("{name} Chat"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn selection(ids: &[&str]) -> BTreeSet<PlatformId> {
        ids.iter().map(|id| PlatformId::new(*id)).collect()
    }

    #[test]
    fn no_selection_is_global() {
        let title = ChatTitle::for_selection(&selection(&[]));
        assert_eq!(title, ChatTitle::Global);
        assert_eq!(title.label(), "Chat Global");
    }

    #[test]
    fn exactly_one_provider_names_the_chat() {
        let title = ChatTitle::for_selection(&selection(&["twitch"]));
        assert_eq!(
            title,
            ChatTitle::Provider {
                platform: PlatformId::new("twitch"),
                name: "Twitch",
            }
        );
        assert_eq!(title.label(), "Twitch Chat");
        assert_eq!(
            ChatTitle::for_selection(&selection(&["youtube"])).label(),
            "YouTube Chat"
        );
    }

    #[test]
    fn two_providers_are_global() {
        assert_eq!(
            ChatTitle::for_selection(&selection(&["twitch", "youtube"])),
            ChatTitle::Global
        );
    }

    #[test]
    fn an_unknown_or_custom_provider_is_global() {
        assert_eq!(
            ChatTitle::for_selection(&selection(&["no-such-platform"])),
            ChatTitle::Global
        );
        assert_eq!(
            ChatTitle::for_selection(&selection(&[platform::CUSTOM_ID])),
            ChatTitle::Global
        );
    }
}

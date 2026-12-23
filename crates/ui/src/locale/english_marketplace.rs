//! The English table of the registry browsed in the Marketplace tab
//! (ADR-0320).

use super::Key;

/// The keys of the registry's list with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::MarketplaceBrowseTitle, "Plugins of your registry"),
    (Key::MarketplaceSearch, "Search plugins"),
    (Key::MarketplaceCategory, "Category"),
    (Key::MarketplaceAll, "All"),
    (Key::MarketplaceRead, "Read the list"),
    (Key::MarketplaceRefresh, "Refresh the list"),
    (Key::MarketplaceReading, "Reading the registry’s list…"),
    (Key::MarketplaceNeverRead, "The list has not been read yet. Reading it connects to the registry your plugin-trust.json names, only when you press the button."),
    (Key::MarketplaceExpired, "This list is out of date. Refresh it before you install a plugin from it."),
    (Key::MarketplaceEmpty, "The registry lists no plugin."),
    (Key::MarketplaceNothingFound, "No plugin matches this search and category."),
    (Key::MarketplaceMore, "{count} more plugins match. Narrow the search to see them."),
    (Key::MarketplaceInstall, "Install…"),
    (Key::MarketplaceInstallName, "Install {name} {version}"),
    (Key::MarketplaceUpdate, "Update to {version}…"),
    (Key::MarketplaceUpdateName, "Update {name} from {from} to {version}"),
    (Key::MarketplaceInstalled, "Installed"),
    (Key::MarketplaceDownloading, "Downloading {name}…"),
    (Key::MarketplaceWhyOffline, "The registry cannot be reached. Check your connection and try again."),
    (Key::MarketplaceWhyNotSetUp, "The list has to be read before a plugin can be installed from it."),
    (Key::MarketplaceWhyUntrusted, "The registry’s list is not signed by the key your plugin-trust.json gives, so it was refused."),
    (Key::MarketplaceWhyUnreadable, "The registry’s answer cannot be read. Nothing was changed."),
    (Key::MarketplaceWhyNewer, "The registry’s list needs a newer version of Open Record."),
    (Key::MarketplaceWhyOutOfDate, "The registry’s list is out of date, so it was refused."),
    (Key::MarketplaceWhyNotOffered, "The registry does not offer this version any more. Refresh the list."),
    (Key::MarketplaceWhyStorage, "The registry’s files could not be written to this computer."),
    (Key::MarketplaceManage, "On this computer"),
    (Key::MarketplaceManageBody, "Settings > Plugins shows the plugins installed and what each may do, updates them, takes them back and uninstalls them, and installs a plugin you have as files."),
    (Key::PrivacyRegistry, "The Marketplace and Settings > Plugins connect to the plugin registry your plugin-trust.json names only when you read its list or download a plugin, with no account, token or identifier."),
];

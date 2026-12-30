//! The English table of the registry browsed in the Marketplace tab
//! (ADR-0320).

use super::Key;

/// The keys of the registry's list with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::MarketplaceBrowseTitle, "Plugins of the registry"),
    (Key::MarketplaceSearch, "Search plugins"),
    (Key::MarketplaceCategory, "Category"),
    (Key::MarketplaceAll, "All"),
    (Key::MarketplaceRead, "Read the list"),
    (Key::MarketplaceRefresh, "Refresh the list"),
    (Key::MarketplaceReading, "Reading the registry’s list…"),
    (Key::MarketplaceNeverRead, "The list has not been read yet. Open Record connects to the registry only when you press the button."),
    (Key::MarketplaceExpired, "This list is out of date. Refresh it before you install a plugin from it."),
    (Key::MarketplaceEmpty, "The registry lists no plugin."),
    (Key::MarketplaceNothingFound, "No plugin matches this search and category."),
    (Key::MarketplaceMore, "{count} more plugins match. Narrow the search to see them."),
    (Key::MarketplaceAsks, "Permissions: {list}"),
    (Key::MarketplaceAskStorage, "Keep data of its own"),
    (Key::MarketplaceAskUnknown, "{word} (not known to this version)"),
    (Key::MarketplaceAdded, "Added by you"),
    (Key::MarketplaceAddedBody, "You added these plugins with the command “or plugin add”. The registry has not checked them. To take one out of this list, use “or plugin delete”."),
    (Key::MarketplaceAddedFailed, "The package of {name} could not be read where you added it from, or it is no longer the same file. Add it again with “or plugin add”."),
    (Key::MarketplaceInstall, "Install…"),
    (Key::MarketplaceInstallName, "Install {name} {version}"),
    (Key::MarketplaceUpdate, "Update to {version}…"),
    (Key::MarketplaceUpdateName, "Update {name} from {from} to {version}"),
    (Key::MarketplaceInstalled, "Installed"),
    (Key::MarketplaceDownloading, "Downloading {name}…"),
    (Key::MarketplaceWhyOffline, "The registry cannot be reached. Check your connection and try again."),
    (Key::MarketplaceWhyNotSetUp, "The list has to be read before a plugin can be installed from it."),
    (Key::MarketplaceWhyUntrusted, "The registry’s list is not signed by the key Open Record trusts for it, so it was refused."),
    (Key::MarketplaceWhyUnreadable, "The registry’s answer cannot be read. Nothing was changed."),
    (Key::MarketplaceWhyNewer, "The registry’s list needs a newer version of Open Record."),
    (Key::MarketplaceWhyOutOfDate, "The registry’s list is out of date, so it was refused."),
    (Key::MarketplaceWhyNotOffered, "The registry does not offer this version any more. Refresh the list."),
    (Key::MarketplaceWhyStorage, "The registry’s files could not be written to this computer."),
    (Key::MarketplaceManage, "On this computer"),
    (Key::MarketplaceManageBody, "Settings > Plugins shows the plugins installed and what each may do, updates them, takes them back and uninstalls them, and installs a plugin you have as files. To add a plugin to this page from GitHub or from a folder, use the command “or plugin add” in a terminal."),
];

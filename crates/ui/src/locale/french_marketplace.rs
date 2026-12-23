//! The French table of the registry browsed in the Marketplace tab
//! (ADR-0320).

use super::Key;

/// The keys of the registry's list with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::MarketplaceBrowseTitle, "Extensions de votre registre"),
    (Key::MarketplaceSearch, "Rechercher une extension"),
    (Key::MarketplaceCategory, "Catégorie"),
    (Key::MarketplaceAll, "Toutes"),
    (Key::MarketplaceRead, "Lire la liste"),
    (Key::MarketplaceRefresh, "Actualiser la liste"),
    (Key::MarketplaceReading, "Lecture de la liste du registre…"),
    (Key::MarketplaceNeverRead, "La liste n’a pas encore été lue. La lire se connecte au registre que nomme votre fichier plugin-trust.json, seulement quand vous appuyez sur le bouton."),
    (Key::MarketplaceExpired, "Cette liste est périmée. Actualisez-la avant d’installer une extension qu’elle propose."),
    (Key::MarketplaceEmpty, "Le registre ne propose aucune extension."),
    (Key::MarketplaceNothingFound, "Aucune extension ne correspond à cette recherche et à cette catégorie."),
    (Key::MarketplaceMore, "{count} autres extensions correspondent. Précisez la recherche pour les voir."),
    (Key::MarketplaceInstall, "Installer…"),
    (Key::MarketplaceInstallName, "Installer {name} {version}"),
    (Key::MarketplaceUpdate, "Mettre à jour vers {version}…"),
    (Key::MarketplaceUpdateName, "Mettre à jour {name} de {from} à {version}"),
    (Key::MarketplaceInstalled, "Installée"),
    (Key::MarketplaceDownloading, "Téléchargement de {name}…"),
    (Key::MarketplaceWhyOffline, "Le registre est injoignable. Vérifiez votre connexion et réessayez."),
    (Key::MarketplaceWhyNotSetUp, "La liste doit être lue avant d’installer une extension qu’elle propose."),
    (Key::MarketplaceWhyUntrusted, "La liste du registre n’est pas signée par la clé que donne votre fichier plugin-trust.json\u{a0}: elle a été refusée."),
    (Key::MarketplaceWhyUnreadable, "La réponse du registre est illisible. Rien n’a été modifié."),
    (Key::MarketplaceWhyNewer, "La liste du registre demande une version plus récente d’Open Record."),
    (Key::MarketplaceWhyOutOfDate, "La liste du registre est périmée\u{a0}: elle a été refusée."),
    (Key::MarketplaceWhyNotOffered, "Le registre ne propose plus cette version. Actualisez la liste."),
    (Key::MarketplaceWhyStorage, "Les fichiers du registre n’ont pas pu être écrits sur cet ordinateur."),
    (Key::MarketplaceManage, "Sur cet ordinateur"),
    (Key::MarketplaceManageBody, "Paramètres > Extensions montre les extensions installées et ce que chacune peut faire, les met à jour, les ramène à leur version précédente et les désinstalle, et installe une extension que vous avez sous forme de fichiers."),
    (Key::PrivacyRegistry, "Le Marketplace et Paramètres > Extensions ne se connectent au registre d’extensions que nomme votre fichier plugin-trust.json que lorsque vous lisez sa liste ou téléchargez une extension, sans compte, jeton ni identifiant."),
];

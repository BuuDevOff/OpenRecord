//! The French table of the registry browsed in the Marketplace tab
//! (ADR-0320).

use super::Key;

/// The keys of the registry's list with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::MarketplaceBrowseTitle, "Extensions du registre"),
    (Key::MarketplaceSearch, "Rechercher une extension"),
    (Key::MarketplaceCategory, "Catégorie"),
    (Key::MarketplaceAll, "Toutes"),
    (Key::MarketplaceRead, "Lire la liste"),
    (Key::MarketplaceRefresh, "Actualiser la liste"),
    (Key::MarketplaceReading, "Lecture de la liste du registre…"),
    (Key::MarketplaceNeverRead, "La liste n’a pas encore été lue. Open Record ne se connecte au registre que lorsque vous appuyez sur le bouton."),
    (Key::MarketplaceExpired, "Cette liste est périmée. Actualisez-la avant d’installer une extension qu’elle propose."),
    (Key::MarketplaceEmpty, "Le registre ne propose aucune extension."),
    (Key::MarketplaceNothingFound, "Aucune extension ne correspond à cette recherche et à cette catégorie."),
    (Key::MarketplaceMore, "{count} autres extensions correspondent. Précisez la recherche pour les voir."),
    (Key::MarketplaceAsks, "Autorisations\u{a0}: {list}"),
    (Key::MarketplaceAskStorage, "Garder ses propres données"),
    (Key::MarketplaceAskUnknown, "{word} (inconnue de cette version)"),
    (Key::MarketplaceAdded, "Ajoutées par vous"),
    (Key::MarketplaceAddedBody, "Vous avez ajouté ces extensions avec la commande «\u{a0}or plugin add\u{a0}». Le registre ne les a pas vérifiées. Pour en retirer une de cette liste, utilisez «\u{a0}or plugin delete\u{a0}»."),
    (Key::MarketplaceAddedFailed, "Le paquet de {name} n’a pas pu être lu là où vous l’avez ajouté, ou ce n’est plus le même fichier. Ajoutez-le de nouveau avec «\u{a0}or plugin add\u{a0}»."),
    (Key::MarketplaceInstall, "Installer…"),
    (Key::MarketplaceInstallName, "Installer {name} {version}"),
    (Key::MarketplaceUpdate, "Mettre à jour vers {version}…"),
    (Key::MarketplaceUpdateName, "Mettre à jour {name} de {from} à {version}"),
    (Key::MarketplaceInstalled, "Installée"),
    (Key::MarketplaceDownloading, "Téléchargement de {name}…"),
    (Key::MarketplaceWhyOffline, "Le registre est injoignable. Vérifiez votre connexion et réessayez."),
    (Key::MarketplaceWhyNotSetUp, "La liste doit être lue avant d’installer une extension qu’elle propose."),
    (Key::MarketplaceWhyUntrusted, "La liste du registre n’est pas signée par la clé de confiance d’Open Record\u{a0}: elle a été refusée."),
    (Key::MarketplaceWhyUnreadable, "La réponse du registre est illisible. Rien n’a été modifié."),
    (Key::MarketplaceWhyNewer, "La liste du registre demande une version plus récente d’Open Record."),
    (Key::MarketplaceWhyOutOfDate, "La liste du registre est périmée\u{a0}: elle a été refusée."),
    (Key::MarketplaceWhyNotOffered, "Le registre ne propose plus cette version. Actualisez la liste."),
    (Key::MarketplaceWhyStorage, "Les fichiers du registre n’ont pas pu être écrits sur cet ordinateur."),
    (Key::MarketplaceManage, "Sur cet ordinateur"),
    (Key::MarketplaceManageBody, "Paramètres > Extensions montre les extensions installées et ce que chacune peut faire, les met à jour, les ramène à leur version précédente et les désinstalle, et installe une extension que vous avez sous forme de fichiers. Pour ajouter une extension à cette page depuis GitHub ou un dossier, utilisez la commande «\u{a0}or plugin add\u{a0}» dans un terminal."),
];

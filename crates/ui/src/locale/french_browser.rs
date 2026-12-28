//! The French table of the browser sources (ADR-0313).

use super::Key;

/// The keys of the browser sources with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::SourceKindBrowser, "Navigateur"),
    // The settings in its item's menu.
    (Key::BrowserNoPage, "Aucune page choisie."),
    (Key::BrowserAddress, "Adresse web…"),
    (Key::BrowserFile, "Choisir une page locale…"),
    (Key::BrowserSize, "Taille…"),
    (Key::BrowserFps, "Images par seconde"),
    (Key::BrowserCss, "Feuille de style personnalisée…"),
    (
        Key::BrowserMuted,
        "La page est muette\u{a0}: son audio n’est ni enregistré, ni diffusé, ni entendu.",
    ),
    (Key::BrowserReload, "Recharger la page"),
    (Key::BrowserSwitch, "Toutes les sources navigateur"),
    // The fields.
    (Key::BrowserAddressField, "Adresse web, http ou https"),
    (
        Key::BrowserSizeField,
        "Largeur et hauteur en pixels, par exemple 1920×1080",
    ),
    (
        Key::BrowserCssField,
        "Feuille de style, \\n pour aller à la ligne",
    ),
    (Key::BrowserNotChanged, "Réglage non modifié. {reason}"),
    // Why a setting was refused.
    (
        Key::BrowserRefusedScheme,
        "Seules les adresses http et https peuvent être ouvertes. Pour un fichier, choisissez \
         une page locale.",
    ),
    (
        Key::BrowserRefusedAddress,
        "Ce n’est pas une adresse web\u{a0}: vérifiez le nom du site, sans espace ni nom \
         d’utilisateur.",
    ),
    (Key::BrowserRefusedLong, "L’adresse dépasse 2048 octets."),
    (
        Key::BrowserRefusedFile,
        "Le chemin de ce fichier ne peut pas être utilisé.",
    ),
    (
        Key::BrowserRefusedSize,
        "Saisissez deux côtés de 16 à 4096 pixels, par exemple 1920×1080.",
    ),
    (
        Key::BrowserRefusedFps,
        "Choisissez de 1 à 60 images par seconde.",
    ),
    (
        Key::BrowserRefusedCss,
        "La feuille de style dépasse 8192 octets ou contient un caractère de contrôle.",
    ),
    // Why a source shows nothing.
    (
        Key::PageNoPage,
        "Choisissez une page web ou un fichier local.",
    ),
    (
        Key::PageNotInThisBuild,
        "Cette version ne peut pas afficher de page web.",
    ),
    (
        Key::PageTurnedOff,
        "Les sources navigateur sont désactivées.",
    ),
    (
        Key::PageRuntimeMissing,
        "Microsoft Edge WebView2 Runtime n’est pas installé, ou est trop ancien. Open Record \
         ne l’installe pas.",
    ),
    (
        Key::PageBrowserMissing,
        "Aucun navigateur capable d’afficher des pages web n’a été trouvé. Installez Chromium, \
         Google Chrome, Microsoft Edge, Brave ou Vivaldi, puis rechargez la page.",
    ),
    (
        Key::PageNotLoaded,
        "La page n’a pas pu être chargée. Un nouvel essai a lieu de temps en temps.",
    ),
    (
        Key::PageFileMissing,
        "Le fichier de la page est introuvable. Un nouvel essai a lieu de temps en temps.",
    ),
    (
        Key::PageStopped,
        "La page s’est arrêtée\u{a0}; elle est en cours de réouverture.",
    ),
    (
        Key::PageStoppedTooOften,
        "La page s’est arrêtée plusieurs fois. Rechargez-la pour réessayer.",
    ),
    (
        Key::PageTooMuchMemory,
        "La page a pris plus de mémoire que permis et a été fermée. Rechargez-la pour \
         réessayer.",
    ),
    (
        Key::PageNotOpened,
        "La page n’a pas pu être ouverte. Rechargez-la pour réessayer.",
    ),
];

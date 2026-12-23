//! The French table of the chat and alert widget editors and of the
//! alerts drawn on the canvas (ADR-0232, ADR-0239).

use super::Key;

/// The keys of the widget editors whose French text is the English one.
#[cfg(test)]
pub(super) const SAME_AS_ENGLISH: &[Key] = &[
    Key::WidgetColorViolet,
    Key::AlertWidgetAnimation,
    Key::AlertKindRaid,
];

/// The keys of the widget editors and the alerts with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::SourceKindAlertWidget, "Widget d’alertes"),
    // Settings both widgets share.
    (Key::WidgetFont, "Police"),
    (Key::WidgetFontSans, "Sans empattement"),
    (Key::WidgetFontSerif, "Avec empattement"),
    (Key::WidgetFontMonospace, "Chasse fixe"),
    (Key::WidgetTextSize, "Taille du texte\u{a0}: {size}\u{a0}px"),
    (Key::WidgetLarger, "Texte plus grand"),
    (Key::WidgetSmaller, "Texte plus petit"),
    (Key::WidgetLargest, "C’est la plus grande taille proposée."),
    (Key::WidgetSmallest, "C’est la plus petite taille proposée."),
    (Key::WidgetTextColor, "Couleur du texte"),
    (Key::WidgetBackground, "Fond"),
    (Key::WidgetOpacityValue, "Opacité\u{a0}: {percent}\u{a0}%"),
    (
        Key::WidgetMarginValue,
        "Marge intérieure\u{a0}: {px}\u{a0}px",
    ),
    (Key::WidgetColorWhite, "Blanc"),
    (Key::WidgetColorBlack, "Noir"),
    (Key::WidgetColorViolet, "Violet"),
    (Key::WidgetColorYellow, "Jaune"),
    (Key::WidgetColorGrey, "Gris"),
    (Key::WidgetColorOther, "Autre"),
    (Key::WidgetBackgroundNone, "Aucun"),
    (Key::WidgetBackgroundDim, "Sombre translucide"),
    (Key::WidgetBackgroundDark, "Sombre"),
    (Key::WidgetOn, "Activé"),
    (Key::WidgetOff, "Désactivé"),
    (Key::WidgetShown, "Affiché"),
    (Key::WidgetHidden, "Masqué"),
    (Key::WidgetSizeCaption, "Taille\u{a0}: {width} × {height}"),
    (Key::WidgetLayoutLandscape, "Taille pour un canevas paysage"),
    (Key::WidgetLayoutPortrait, "Taille pour un canevas portrait"),
    (
        Key::WidgetNeedsChat,
        "Alimenté par vos chats\u{a0}: ouvrez le chat avant de passer en direct, sinon ce widget reste vide.",
    ),
    // The chat widget.
    (
        Key::ChatWidgetAuthorColors,
        "Noms aux couleurs de la plateforme",
    ),
    (
        Key::ChatWidgetSpacingValue,
        "Espacement\u{a0}: {px}\u{a0}px",
    ),
    (Key::ChatWidgetBadges, "Badges de plateforme"),
    (
        Key::ChatWidgetLifetimeValue,
        "Les messages restent\u{a0}: {secs}\u{a0}s",
    ),
    (
        Key::ChatWidgetLifetimeForever,
        "Les messages restent jusqu’à ce que de plus récents les remplacent",
    ),
    (
        Key::ChatWidgetCountValue,
        "Messages affichés\u{a0}: {count}",
    ),
    (Key::ChatWidgetLinks, "Liens"),
    (Key::ChatWidgetPortrait, "Sur un canevas mobile"),
    (Key::ChatWidgetPortraitItem, "Là où est son élément"),
    (Key::ChatWidgetPortraitTop, "En haut"),
    (Key::ChatWidgetPortraitMiddle, "Au milieu"),
    (Key::ChatWidgetPortraitBottom, "En bas"),
    // The alert widget.
    (Key::AlertWidgetAccent, "Couleur d’accent"),
    (Key::AlertWidgetAnimation, "Animation"),
    (Key::AlertAnimationNone, "Aucune"),
    (Key::AlertAnimationFade, "Fondu"),
    (Key::AlertAnimationSlide, "Glissement"),
    (Key::AlertAnimationPop, "Rebond"),
    (
        Key::AlertWidgetShownValue,
        "Chaque alerte reste\u{a0}: {secs}\u{a0}s",
    ),
    (
        Key::AlertWidgetGapValue,
        "Pause entre deux alertes\u{a0}: {secs}\u{a0}s",
    ),
    (
        Key::AlertWidgetPerMinuteValue,
        "Au plus {count}\u{a0}alertes par minute",
    ),
    (Key::AlertWidgetMessages, "Messages des spectateurs"),
    (Key::AlertWidgetKinds, "Alertes affichées\u{a0}:"),
    (
        Key::AlertWidgetFrom,
        "Twitch signale les abonnements, les cadeaux, les raids et les bits. YouTube signale les abonnements payants, les cadeaux et les messages payants.",
    ),
    (
        Key::AlertWidgetNotFrom,
        "Open Record ne reçoit encore les suivis d’aucune plateforme, ni aucune alerte de Kick.",
    ),
    (Key::AlertKindFollow, "Suivis"),
    (Key::AlertKindSubscription, "Abonnements"),
    (Key::AlertKindGifted, "Abonnements offerts"),
    (Key::AlertKindRaid, "Raids"),
    (Key::AlertKindCheer, "Bits"),
    (Key::AlertKindDonation, "Dons"),
    // Test alerts.
    (Key::AlertWidgetTestSection, "Alertes de test"),
    (
        Key::AlertWidgetTestCaption,
        "Sur ce widget seulement. Un enregistrement ou un direct les montre.",
    ),
    (Key::AlertWidgetTest, "Tester\u{a0}: {kind}"),
    (Key::AlertWidgetSkip, "Passer l’alerte affichée"),
    (Key::AlertWidgetClear, "Vider les alertes en attente"),
    (Key::AlertTestQueued, "Alerte de test ajoutée à ce widget."),
    (
        Key::AlertTestQueueFull,
        "Trop d’alertes attendent. Passez-les ou videz-les d’abord.",
    ),
    (
        Key::AlertTestNoWidget,
        "Ce widget d’alertes n’est pas dans les scènes.",
    ),
    (
        Key::AlertTestNotDrawn,
        "Rien n’affiche ce widget. Affichez-le dans l’aperçu, puis testez-le.",
    ),
    // The sentences drawn on the canvas.
    (Key::AlertPhraseFollow, "{name} suit la chaîne"),
    (
        Key::AlertPhraseFollows,
        "{name} et {count}\u{a0}autres suivent la chaîne",
    ),
    (
        Key::AlertPhraseFollowAndOne,
        "{name} et 1\u{a0}autre suivent la chaîne",
    ),
    (Key::AlertPhraseSubscription, "{name} s’abonne"),
    (
        Key::AlertPhraseResubscription,
        "{name}\u{a0}: {months}\u{a0}mois d’abonnement",
    ),
    (
        Key::AlertPhraseGiftedSubscription,
        "{name} reçoit un abonnement",
    ),
    (
        Key::AlertPhraseGiftedSubscriptions,
        "{name} offre {count}\u{a0}abonnements",
    ),
    (
        Key::AlertPhraseOneSubscriptionGiven,
        "{name} offre 1\u{a0}abonnement",
    ),
    (
        Key::AlertPhraseRaid,
        "{name} lance un raid avec {viewers}\u{a0}spectateurs",
    ),
    (
        Key::AlertPhraseRaidOfOne,
        "{name} lance un raid avec 1\u{a0}spectateur",
    ),
    (Key::AlertPhraseCheerOfOne, "{name} envoie 1\u{a0}bit"),
    (Key::AlertPhraseCheer, "{name} envoie {bits}\u{a0}bits"),
    (Key::AlertPhraseDonation, "{name} donne {amount}"),
    (Key::AlertTestName, "Spectateur test"),
    (Key::AlertTestMessage, "Ceci est une alerte de test."),
];

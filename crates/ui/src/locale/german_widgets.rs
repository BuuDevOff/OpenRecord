//! The German texts of `english_widgets.rs`.

use super::Key;

/// The keys of the widget editors and the alerts with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::SourceKindAlertWidget, "Alert-Widget"),
    (Key::WidgetFont, "Schrift"),
    (Key::WidgetFontSans, "Serifenlos"),
    (Key::WidgetFontSerif, "Mit Serifen"),
    (Key::WidgetFontMonospace, "Feste Breite"),
    (Key::WidgetTextSize, "Textgröße: {size}\u{a0}px"),
    (Key::WidgetLarger, "Größerer Text"),
    (Key::WidgetSmaller, "Kleinerer Text"),
    (Key::WidgetLargest, "Das ist die größte verfügbare Größe."),
    (
        Key::WidgetSmallest,
        "Das ist die kleinste verfügbare Größe.",
    ),
    (Key::WidgetTextColor, "Textfarbe"),
    (Key::WidgetBackground, "Hintergrund"),
    (Key::WidgetOpacityValue, "Deckkraft: {percent}\u{a0}%"),
    (Key::WidgetMarginValue, "Innenabstand: {px}\u{a0}px"),
    (Key::WidgetColorWhite, "Weiß"),
    (Key::WidgetColorBlack, "Schwarz"),
    (Key::WidgetColorViolet, "Violett"),
    (Key::WidgetColorYellow, "Gelb"),
    (Key::WidgetColorGrey, "Grau"),
    (Key::WidgetColorOther, "Andere"),
    (Key::WidgetBackgroundNone, "Keiner"),
    (Key::WidgetBackgroundDim, "Abgedunkelt"),
    (Key::WidgetBackgroundDark, "Dunkel"),
    (Key::WidgetOn, "Ein"),
    (Key::WidgetOff, "Aus"),
    (Key::WidgetShown, "Sichtbar"),
    (Key::WidgetHidden, "Verborgen"),
    (Key::WidgetSizeCaption, "Größe: {width} × {height}"),
    (Key::WidgetLayoutLandscape, "Größe für Querformat"),
    (Key::WidgetLayoutPortrait, "Größe für Hochformat"),
    (
        Key::WidgetNeedsChat,
        "Kommt aus Ihren Chats: Öffnen Sie den Chat, bevor Sie live gehen, sonst bleibt \
         dieses Widget leer.",
    ),
    (
        Key::ChatWidgetAuthorColors,
        "Namen in den Farben der Plattform",
    ),
    (Key::ChatWidgetSpacingValue, "Abstand: {px}\u{a0}px"),
    (Key::ChatWidgetBadges, "Abzeichen der Plattform"),
    (
        Key::ChatWidgetLifetimeValue,
        "Nachrichten bleiben: {secs}\u{a0}s",
    ),
    (
        Key::ChatWidgetLifetimeForever,
        "Nachrichten bleiben, bis neuere sie verdrängen",
    ),
    (Key::ChatWidgetCountValue, "Gezeigte Nachrichten: {count}"),
    (Key::ChatWidgetLinks, "Links"),
    (Key::ChatWidgetPortrait, "Auf einer Mobil-Leinwand"),
    (Key::ChatWidgetPortraitItem, "Wo das Element ist"),
    (Key::ChatWidgetPortraitTop, "Oben"),
    (Key::ChatWidgetPortraitMiddle, "Mitte"),
    (Key::ChatWidgetPortraitBottom, "Unten"),
    (Key::AlertWidgetAccent, "Akzentfarbe"),
    (Key::AlertWidgetAnimation, "Animation"),
    (Key::AlertAnimationNone, "Keine"),
    (Key::AlertAnimationFade, "Blende"),
    (Key::AlertAnimationSlide, "Gleiten"),
    (Key::AlertAnimationPop, "Pop"),
    (
        Key::AlertWidgetShownValue,
        "Jeder Alert bleibt: {secs}\u{a0}s",
    ),
    (
        Key::AlertWidgetGapValue,
        "Pause zwischen Alerts: {secs}\u{a0}s",
    ),
    (
        Key::AlertWidgetPerMinuteValue,
        "Höchstens {count}\u{a0}{count:Alert|Alerts} pro Minute",
    ),
    (Key::AlertWidgetMessages, "Nachrichten des Publikums"),
    (Key::AlertWidgetKinds, "Gezeigte Alerts:"),
    (
        Key::AlertWidgetFrom,
        "Twitch meldet Abos, verschenkte Abos, Raids und Cheers. YouTube meldet \
         Mitgliedschaften, Geschenke und bezahlte Nachrichten.",
    ),
    (
        Key::AlertWidgetNotFrom,
        "Noch meldet keine Plattform Open Record neue Follower, und Kick meldet keine \
         Alerts.",
    ),
    (Key::AlertKindFollow, "Follower"),
    (Key::AlertKindSubscription, "Abos"),
    (Key::AlertKindGifted, "Verschenkte Abos"),
    (Key::AlertKindRaid, "Raids"),
    (Key::AlertKindCheer, "Cheers"),
    (Key::AlertKindDonation, "Spenden"),
    (Key::AlertWidgetTestSection, "Test-Alerts"),
    (
        Key::AlertWidgetTestCaption,
        "Nur auf diesem Widget. Eine Aufnahme oder ein Stream zeigt sie.",
    ),
    (Key::AlertWidgetTest, "Test: {kind}"),
    (Key::AlertWidgetSkip, "Gezeigten Alert überspringen"),
    (Key::AlertWidgetClear, "Wartende Alerts löschen"),
    (
        Key::AlertTestQueued,
        "Test-Alert für dieses Widget eingereiht.",
    ),
    (
        Key::AlertTestQueueFull,
        "Zu viele Alerts warten. Überspringen oder löschen Sie sie zuerst.",
    ),
    (
        Key::AlertTestNoWidget,
        "Dieses Alert-Widget ist nicht in den Szenen.",
    ),
    (
        Key::AlertTestNotDrawn,
        "Zurzeit ist dieses Widget nirgends zu sehen. Zeigen Sie es zuerst in der \
         Vorschau.",
    ),
    (Key::AlertPhraseFollow, "{name} folgt jetzt"),
    (
        Key::AlertPhraseFollows,
        "{name} und {count}\u{a0}{count:anderer folgen|andere folgen} jetzt",
    ),
    (
        Key::AlertPhraseFollowAndOne,
        "{name} und 1\u{a0}anderer folgen jetzt",
    ),
    (Key::AlertPhraseSubscription, "{name} hat abonniert"),
    (
        Key::AlertPhraseResubscription,
        "{name} ist seit {months}\u{a0}{months:Monat|Monaten} Abonnent",
    ),
    (
        Key::AlertPhraseGiftedSubscription,
        "{name} hat ein Abo erhalten",
    ),
    (
        Key::AlertPhraseGiftedSubscriptions,
        "{name} hat {count}\u{a0}{count:Abo|Abos} verschenkt",
    ),
    (
        Key::AlertPhraseOneSubscriptionGiven,
        "{name} hat 1\u{a0}Abo verschenkt",
    ),
    (
        Key::AlertPhraseRaid,
        "{name} startet einen Raid mit {viewers}\u{a0}{viewers:Zuschauer|Zuschauern}",
    ),
    (
        Key::AlertPhraseRaidOfOne,
        "{name} startet einen Raid mit 1\u{a0}Zuschauer",
    ),
    (Key::AlertPhraseCheerOfOne, "{name} hat 1\u{a0}Bit gecheert"),
    (
        Key::AlertPhraseCheer,
        "{name} hat {bits}\u{a0}{bits:Bit|Bits} gecheert",
    ),
    (Key::AlertPhraseDonation, "{name} hat {amount} gespendet"),
    (Key::AlertTestName, "Testzuschauer"),
    (Key::AlertTestMessage, "Das ist ein Test-Alert."),
];

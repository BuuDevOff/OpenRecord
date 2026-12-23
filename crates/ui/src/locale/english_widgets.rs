//! The English table of the chat and alert widget editors and of the
//! alerts drawn on the canvas (ADR-0232, ADR-0239).

use super::Key;

/// The keys of the widget editors and the alerts with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::SourceKindAlertWidget, "Alert widget"),
    // Settings both widgets share.
    (Key::WidgetFont, "Font"),
    (Key::WidgetFontSans, "Sans-serif"),
    (Key::WidgetFontSerif, "Serif"),
    (Key::WidgetFontMonospace, "Monospace"),
    (Key::WidgetTextSize, "Text size: {size} px"),
    (Key::WidgetLarger, "Larger text"),
    (Key::WidgetSmaller, "Smaller text"),
    (Key::WidgetLargest, "It is the largest size offered."),
    (Key::WidgetSmallest, "It is the smallest size offered."),
    (Key::WidgetTextColor, "Text color"),
    (Key::WidgetBackground, "Background"),
    (Key::WidgetOpacityValue, "Opacity: {percent} %"),
    (Key::WidgetMarginValue, "Inner margin: {px} px"),
    (Key::WidgetColorWhite, "White"),
    (Key::WidgetColorBlack, "Black"),
    (Key::WidgetColorViolet, "Violet"),
    (Key::WidgetColorYellow, "Yellow"),
    (Key::WidgetColorGrey, "Grey"),
    (Key::WidgetColorOther, "Other"),
    (Key::WidgetBackgroundNone, "None"),
    (Key::WidgetBackgroundDim, "Dim"),
    (Key::WidgetBackgroundDark, "Dark"),
    (Key::WidgetOn, "On"),
    (Key::WidgetOff, "Off"),
    (Key::WidgetShown, "Shown"),
    (Key::WidgetHidden, "Hidden"),
    (Key::WidgetSizeCaption, "Size: {width} × {height}"),
    (Key::WidgetLayoutLandscape, "Size for a landscape canvas"),
    (Key::WidgetLayoutPortrait, "Size for a portrait canvas"),
    (
        Key::WidgetNeedsChat,
        "Fed by your chats: open the chat before you go live, or this widget stays empty.",
    ),
    // The chat widget.
    (Key::ChatWidgetAuthorColors, "Names in platform colors"),
    (Key::ChatWidgetSpacingValue, "Spacing: {px} px"),
    (Key::ChatWidgetBadges, "Platform badges"),
    (Key::ChatWidgetLifetimeValue, "Messages stay: {secs} s"),
    (
        Key::ChatWidgetLifetimeForever,
        "Messages stay until newer ones push them out",
    ),
    (Key::ChatWidgetCountValue, "Messages shown: {count}"),
    (Key::ChatWidgetLinks, "Links"),
    (Key::ChatWidgetPortrait, "On a mobile canvas"),
    (Key::ChatWidgetPortraitItem, "Where its item is"),
    (Key::ChatWidgetPortraitTop, "Top"),
    (Key::ChatWidgetPortraitMiddle, "Middle"),
    (Key::ChatWidgetPortraitBottom, "Bottom"),
    // The alert widget.
    (Key::AlertWidgetAccent, "Accent color"),
    (Key::AlertWidgetAnimation, "Animation"),
    (Key::AlertAnimationNone, "None"),
    (Key::AlertAnimationFade, "Fade"),
    (Key::AlertAnimationSlide, "Slide"),
    (Key::AlertAnimationPop, "Pop"),
    (Key::AlertWidgetShownValue, "Each alert stays: {secs} s"),
    (Key::AlertWidgetGapValue, "Gap between alerts: {secs} s"),
    (
        Key::AlertWidgetPerMinuteValue,
        "At most {count} alerts a minute",
    ),
    (Key::AlertWidgetMessages, "Viewer messages"),
    (Key::AlertWidgetKinds, "Alerts shown:"),
    (
        Key::AlertWidgetFrom,
        "Twitch tells subscriptions, gifts, raids and cheers. YouTube tells memberships, gifts and paid messages.",
    ),
    (
        Key::AlertWidgetNotFrom,
        "Open Record gets no follow from any platform yet, and no alert from Kick.",
    ),
    (Key::AlertKindFollow, "Follows"),
    (Key::AlertKindSubscription, "Subscriptions"),
    (Key::AlertKindGifted, "Gifted subscriptions"),
    (Key::AlertKindRaid, "Raids"),
    (Key::AlertKindCheer, "Cheers"),
    (Key::AlertKindDonation, "Donations"),
    // Test alerts.
    (Key::AlertWidgetTestSection, "Test alerts"),
    (
        Key::AlertWidgetTestCaption,
        "On this widget only. A recording or a stream shows it.",
    ),
    (Key::AlertWidgetTest, "Test: {kind}"),
    (Key::AlertWidgetSkip, "Skip the alert shown"),
    (Key::AlertWidgetClear, "Clear the alerts waiting"),
    (Key::AlertTestQueued, "Test alert queued on this widget."),
    (
        Key::AlertTestQueueFull,
        "Too many alerts are waiting. Skip or clear them first.",
    ),
    (
        Key::AlertTestNoWidget,
        "This alert widget is not in the scenes.",
    ),
    (
        Key::AlertTestNotDrawn,
        "Nothing shows this widget now. Show it in the preview, then test it.",
    ),
    // The sentences drawn on the canvas.
    (Key::AlertPhraseFollow, "{name} followed"),
    (
        Key::AlertPhraseFollows,
        "{name} and {count} others followed",
    ),
    (
        Key::AlertPhraseFollowAndOne,
        "{name} and 1 other followed",
    ),
    (Key::AlertPhraseSubscription, "{name} subscribed"),
    (
        Key::AlertPhraseResubscription,
        "{name} subscribed for {months} months",
    ),
    (
        Key::AlertPhraseGiftedSubscription,
        "{name} received a subscription",
    ),
    (
        Key::AlertPhraseGiftedSubscriptions,
        "{name} gave {count} subscriptions",
    ),
    (
        Key::AlertPhraseOneSubscriptionGiven,
        "{name} gave 1 subscription",
    ),
    (
        Key::AlertPhraseRaid,
        "{name} is raiding with {viewers} viewers",
    ),
    (
        Key::AlertPhraseRaidOfOne,
        "{name} is raiding with 1 viewer",
    ),
    (Key::AlertPhraseCheerOfOne, "{name} cheered 1 bit"),
    (Key::AlertPhraseCheer, "{name} cheered {bits} bits"),
    (Key::AlertPhraseDonation, "{name} gave {amount}"),
    (Key::AlertTestName, "Test viewer"),
    (Key::AlertTestMessage, "This is a test alert."),
];

//! The English table of the browser sources (ADR-0313).

use super::Key;

/// The keys of the browser sources with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::SourceKindBrowser, "Browser"),
    // The settings in its item's menu.
    (Key::BrowserNoPage, "No page chosen."),
    (Key::BrowserAddress, "Web address…"),
    (Key::BrowserFile, "Choose a local page…"),
    (Key::BrowserSize, "Size…"),
    (Key::BrowserFps, "Pictures per second"),
    (Key::BrowserCss, "Custom style sheet…"),
    (
        Key::BrowserMuted,
        "The page plays muted: its sound is not recorded, streamed or heard.",
    ),
    (Key::BrowserReload, "Reload the page"),
    (Key::BrowserSwitch, "All browser sources"),
    // The fields.
    (Key::BrowserAddressField, "Web address, http or https"),
    (
        Key::BrowserSizeField,
        "Width and height in pixels, such as 1920×1080",
    ),
    (Key::BrowserCssField, "Style sheet, \\n for a new line"),
    (Key::BrowserNotChanged, "Setting not changed. {reason}"),
    // Why a setting was refused.
    (
        Key::BrowserRefusedScheme,
        "Only http and https addresses can be opened. Choose a local page for a file.",
    ),
    (
        Key::BrowserRefusedAddress,
        "This is not a web address: check the site’s name, and leave out spaces and user names.",
    ),
    (
        Key::BrowserRefusedLong,
        "The address is longer than 2048 bytes.",
    ),
    (Key::BrowserRefusedFile, "This file’s path cannot be used."),
    (
        Key::BrowserRefusedSize,
        "Type two sides between 16 and 4096 pixels, such as 1920×1080.",
    ),
    (
        Key::BrowserRefusedFps,
        "Choose between 1 and 60 pictures per second.",
    ),
    (
        Key::BrowserRefusedCss,
        "The style sheet is longer than 8192 bytes, or holds a control character.",
    ),
    // Why a source shows nothing.
    (Key::PageNoPage, "Choose a web page or a local file."),
    (Key::PageNotInThisBuild, "This build cannot draw web pages."),
    (Key::PageTurnedOff, "Browser sources are turned off."),
    (
        Key::PageRuntimeMissing,
        "Microsoft Edge WebView2 Runtime is not installed, or is too old. Open Record does \
         not install it.",
    ),
    (
        Key::PageBrowserMissing,
        "No browser that can draw web pages was found. Install Chromium, Google Chrome, \
         Microsoft Edge, Brave or Vivaldi, then reload the page.",
    ),
    (
        Key::PageNotLoaded,
        "The page could not be loaded. It is tried again from time to time.",
    ),
    (
        Key::PageFileMissing,
        "The page’s file was not found. It is looked for again from time to time.",
    ),
    (
        Key::PageStopped,
        "The page stopped; it is being opened again.",
    ),
    (
        Key::PageStoppedTooOften,
        "The page stopped several times. Reload it to try again.",
    ),
    (
        Key::PageTooMuchMemory,
        "The page took more memory than it may and was closed. Reload it to try again.",
    ),
    (
        Key::PageNotOpened,
        "The page could not be opened. Reload it to try again.",
    ),
];

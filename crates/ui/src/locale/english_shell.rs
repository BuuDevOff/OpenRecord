//! The English table of the window's frame and the smaller views around
//! it: the title bar, the Marketplace tab, the System section of
//! Settings > Advanced, the Appearance page, the Canvases and tracks
//! section of Settings > Recording, the shared menu and the text field
//! (ADR-0207).

use super::Key;

/// The keys of the frame that start with a small letter in every
/// language: the title bar's badges, written in small letters as a tag
/// is, and the clauses the System section joins into a line.
#[cfg(test)]
pub(super) const FRAGMENTS: &[Key] = &[
    Key::TitleBarPreAlpha,
    Key::TitleBarDeveloperMode,
    Key::SystemAdapterSoftware,
    Key::SystemWarpAvailable,
    Key::SystemWarpUnavailable,
    Key::SystemWarpUnknown,
];

/// The keys of the frame with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // The title bar.
    (Key::TitleBarPreAlpha, "pre-alpha"),
    (Key::TitleBarDeveloperMode, "developer-mode"),
    (Key::TitleBarMinimize, "Minimize"),
    (Key::TitleBarMaximize, "Maximize"),
    (Key::TitleBarRestore, "Restore"),
    (Key::TitleBarClose, "Close"),
    // The Marketplace tab.
    (Key::MarketplaceTitle, "Marketplace"),
    (Key::MarketplaceSources, "Sources"),
    (Key::MarketplaceAudioEffects, "Audio effects"),
    (Key::MarketplaceWidgets, "Widgets"),
    (Key::MarketplaceDestinations, "Destinations"),
    (Key::MarketplaceThemes, "Themes"),
    (Key::MarketplaceNotYet, "Not available yet"),
    (
        Key::MarketplaceBody,
        "Plugins for these categories will be listed here to browse, install and update. \
         This build cannot browse or install them yet.",
    ),
    (
        Key::MarketplaceSandbox,
        "Plugins will run sandboxed, with declared permissions.",
    ),
    // Settings > Advanced: the System section.
    (Key::SystemTitle, "System"),
    (
        Key::SystemIntro,
        "What this computer offers Open Record. Where something is missing, Open Record \
         takes the next path listed here.",
    ),
    (Key::SystemChecking, "Checking this computer…"),
    (
        Key::SystemNotWired,
        "This build does not check the computer.",
    ),
    (Key::SystemFound, "Found"),
    (Key::SystemUsed, "Used"),
    (Key::SystemCheckAgain, "Check again"),
    (Key::SystemCheckingButton, "Checking…"),
    (
        Key::SystemAllPreferred,
        "Everything Open Record prefers is available.",
    ),
    (Key::SystemNoticeLine, "{severity}: {notice}"),
    (Key::SystemSeverityError, "Error"),
    (Key::SystemSeverityWarning, "Warning"),
    (Key::SystemSeverityNote, "Note"),
    // What the probes found.
    (Key::SystemAvailable, "Available"),
    (Key::SystemUnavailable, "Not available"),
    (Key::SystemNotChecked, "Not checked on this system"),
    (Key::SystemNotUsed, "Not used on this system"),
    (Key::SystemNone, "None"),
    (Key::SystemLabelOs, "Operating system"),
    (Key::SystemOsUnread, "Could not be read"),
    (Key::SystemLabelAdapter, "Graphics adapter"),
    (Key::SystemAdaptersNone, "None found"),
    (Key::SystemAdaptersUnlisted, "Not listed on this system"),
    (Key::SystemAdapterGb, "{count} GB of video memory"),
    (Key::SystemAdapterMb, "{count} MB of video memory"),
    (Key::SystemAdapterSoftware, "software"),
    (
        Key::SystemDirect3dHardware,
        "Hardware device, feature level {level}; {warp}",
    ),
    (Key::SystemDirect3dNoHardware, "No hardware device; {warp}"),
    (
        Key::SystemWarpAvailable,
        "software rasterizer (WARP) available",
    ),
    (Key::SystemWarpUnavailable, "no software rasterizer (WARP)"),
    (
        Key::SystemWarpUnknown,
        "software rasterizer (WARP) not checked",
    ),
    (Key::SystemLabelNvenc, "NVIDIA encoder"),
    (
        Key::SystemNvencPresent,
        "Driver installed, NVENC API {major}.{minor}",
    ),
    (
        Key::SystemNvencTooOld,
        "Driver too old, NVENC API {major}.{minor}",
    ),
    (Key::SystemNvencAbsent, "No NVIDIA driver"),
    (Key::SystemLabelTransparency, "Window transparency"),
    // The path each part takes.
    (Key::SystemLabelCapture, "Display capture"),
    (
        Key::SystemCaptureDuplication,
        "Desktop Duplication, displays only",
    ),
    (Key::SystemLabelDrawing, "Drawing"),
    (
        Key::SystemRenderHardware,
        "Graphics adapter, Direct3D 11 at {level}",
    ),
    (Key::SystemRenderWarp, "Software rasterizer (WARP), slower"),
    (Key::SystemLabelEncoder, "Video encoder"),
    (Key::SystemEncoderSoftware, "Software encoder"),
    (Key::SystemLabelSurfaces, "Window surfaces"),
    (Key::SystemSurfacesGlass, "Glass, as set in Appearance"),
    (
        Key::SystemSurfacesOpaque,
        "Opaque is advised: the system cannot show glass",
    ),
    // What the user should know.
    (
        Key::SystemNoticeUnsupportedWindows,
        "This version of Windows is not supported. Open Record needs Windows 10 or later.",
    ),
    (
        Key::SystemNoticeUnknownOs,
        "The version of the system could not be read.",
    ),
    (
        Key::SystemNoticeNoVirtualCamera,
        "The virtual camera needs Windows 11.",
    ),
    (
        Key::SystemNoticeCaptureByDuplication,
        "Windows.Graphics.Capture is not available, so displays are captured with Desktop \
         Duplication and windows cannot be captured.",
    ),
    (
        Key::SystemNoticeNoScreenCapture,
        "No way to capture a display was found.",
    ),
    (
        Key::SystemNoticeSoftwareRendering,
        "No graphics adapter can draw with Direct3D 11, so the software rasterizer draws \
         instead. Expect the previews and outputs to be slow.",
    ),
    (
        Key::SystemNoticeSoftwareAdapter,
        "The default graphics adapter is a software one. Installing the graphics driver \
         makes drawing faster.",
    ),
    (
        Key::SystemNoticeNoDirect3d11,
        "Direct3D 11 is not available, so nothing can be drawn.",
    ),
    (
        Key::SystemNoticeNvencDriverTooOld,
        "The NVIDIA driver is too old for the NVIDIA encoder. Updating it makes the encoder \
         available.",
    ),
    (
        Key::SystemNoticeSoftwareEncoding,
        "Videos are encoded in software, which uses more CPU.",
    ),
    (
        Key::SystemNoticeOpaqueWindows,
        "The system cannot show translucent windows. Opaque surfaces, in Appearance, look \
         right here.",
    ),
    // Settings > Appearance.
    (Key::AppearanceNoteSaved, "Changes apply live and are saved."),
    (Key::AppearanceNoteMemory, "Changes apply live and reset when Open Record closes."),
    (Key::AppearanceThemeTitle, "Theme"),
    (Key::AppearanceDarkGlass, "Dark Glass"),
    (Key::AppearanceLightGlass, "Light Glass"),
    (Key::AppearanceGlassTitle, "Glass"),
    (Key::AppearanceHighContrast, "High contrast is on in this computer's settings, so Open Record draws opaque high-contrast colours without lights, and the glass settings below have no effect. They apply again once you turn it off."),
    (Key::AppearanceOpacity, "Window opacity"),
    (Key::AppearanceOpacityCaption, "How much of the desktop shows through."),
    (Key::AppearanceBlur, "Background blur"),
    (Key::AppearanceBlurCaption, "Blurs what is behind the window."),
    (Key::AppearanceLight, "Ambient light"),
    (Key::AppearanceLightCaption, "Coloured light and edge reflections."),
    (Key::AppearanceGlow, "Glow"),
    (Key::AppearanceGlowCaption, "Halo around active controls."),
    (Key::AppearanceMaterialTitle, "Blur material"),
    (Key::AppearanceMaterialCaption, "Acrylic blurs windows; Mica tints from the wallpaper."),
    (Key::AppearanceAcrylic, "Acrylic"),
    (Key::AppearanceMica, "Mica"),
    (Key::AppearanceOpaque, "Opaque mode"),
    (Key::AppearanceOpaqueCaption, "Solid surfaces instead of glass."),
    (Key::AppearanceOpaqueCanvases, "Opaque canvases"),
    (Key::AppearanceOpaqueCanvasesCaption, "Previews never show the desktop."),
    (Key::AppearancePointerLight, "Pointer light"),
    (Key::AppearancePointerLightCaption, "Glass catches light from the pointer."),
    (Key::AppearanceDisplayTitle, "Display"),
    (Key::AppearanceScaleTitle, "Interface scale"),
    (Key::AppearanceScaleCaption, "Sizes text and controls as far as the window has room."),
    (Key::AppearanceMotionTitle, "Motion"),
    (Key::AppearanceMotionCaption, "System follows the animation setting of this computer."),
    (Key::AppearanceMotionCaptionUnread, "This computer's animation setting is not read here."),
    (Key::AppearanceMotionSystem, "System"),
    (Key::AppearanceMotionFull, "Full"),
    (Key::AppearanceMotionReduced, "Reduced"),
    (Key::AppearancePreviewQualityTitle, "Preview quality"),
    (Key::AppearancePreviewQualityCaption, "Lower draws fewer preview pixels."),
    (Key::PreviewQualityFull, "Full"),
    (Key::PreviewQualityBalanced, "Balanced"),
    (Key::PreviewQualityLow, "Low"),
    (Key::AppearanceLayoutTitle, "Layout"),
    (Key::AppearanceLayoutCaption, "Arranges the Production tab at once."),
    (Key::AppearanceLayoutDefault, "Default"),
    (Key::AppearanceLayoutPreview, "Focus on the preview"),
    (Key::AppearanceLayoutMixer, "Large mixer"),
    (Key::DisplayReadFailed, "Could not read the display settings, so defaults are used: {error}."),
    (Key::DisplaySaveFailed, "Could not save the display settings: {error}."),
    // Settings > Recording: canvases and tracks; the shared menu.
    (Key::MenuUnavailable, "Unavailable: {reason}"),
    (Key::SelectionTitle, "Canvases and tracks"),
    (Key::SelectionHelp, "Choose what Record records. Both records two files from one start, one per canvas; the canvas's name ends each file's name unless the pattern holds {canvas}."),
    (Key::SelectionReading, "Reading what recordings record…"),
    (Key::SelectionCanvas, "Canvas"),
    (Key::SelectionPc, "PC"),
    (Key::SelectionMobile, "Mobile"),
    (Key::SelectionBoth, "Both"),
    (Key::SelectionEveryTrack, "Every track"),
    (Key::SelectionEveryTrackHelp, "Every track the audio routing records goes into the files, tracks added later too."),
    (Key::SelectionNoTrack, "No track is chosen: the files have no sound."),
    (Key::SelectionNoRouting, "The audio routing did not load: every track is recorded."),
    (Key::SelectionSaved, "Saved. The next recording records it."),
    (Key::SelectionNotSaved, "Could not save what recordings record: {reason}."),
    // The shared text field.
    (Key::TextInputShow, "Show"),
    (Key::TextInputHide, "Hide"),
    (Key::TextInputShowNamed, "Show {name}"),
    (Key::TextInputHideNamed, "Hide {name}"),
];

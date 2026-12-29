//! The English table of the window's frame and the smaller views around
//! it: the title bar, the Marketplace tab, the System section of
//! Settings > Advanced, the Appearance page, the Canvases and tracks
//! section of Settings > Recording, the Devices panel of Settings >
//! Audio, the shared menu and the text field (ADR-0207).

use super::Key;

/// The keys of the frame that start with a small letter in every
/// language: the title bar's badges, written in small letters as a tag
/// is, and the clauses the System section joins into a line.
#[cfg(test)]
pub(super) const FRAGMENTS: &[Key] = &[
    Key::TitleBarAlpha,
    Key::TitleBarDeveloperMode,
    Key::SystemAdapterSoftware,
    Key::SystemWarpAvailable,
    Key::SystemWarpUnavailable,
    Key::SystemWarpUnknown,
    Key::AudioDevicesInputNotOpen,
    Key::AudioDevicesFeedbackLoopback,
    Key::AudioDevicesFeedbackSameDevice,
    Key::AudioDevicesAnotherInput,
];

/// The keys of the frame with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // The title bar.
    (Key::TitleBarAlpha, "alpha"),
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
    (Key::MarketplacePlanned, "The categories a registry will sort plugins into:"),
    (Key::MarketplaceNoRegistry, "No plugin registry is set up"),
    (Key::MarketplaceNoRegistryBody, "A registry is an online list of plugins. Open Record has none of its own yet and none is set up on this computer, so there is nothing to browse, search or update here."),
    (Key::MarketplaceCannotBrowse, "This version cannot browse a registry"),
    (Key::MarketplaceCannotBrowseBody, "Your plugin-trust.json names a registry, but this version connects to none. Nothing was sent to it."),
    (Key::MarketplaceFromFile, "You can install a plugin you have as files, signed by a publisher you trust, from Settings > Plugins."),
    (Key::MarketplaceRights, "A plugin runs as a program with your rights, or in a sandbox with only the permissions it asks for. Open Record says which, checks its files and its publisher’s signature, and asks you before it runs."),
    (Key::MarketplaceOpenPlugins, "Open Settings > Plugins"),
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
    (
        Key::SystemEncoderWindows,
        "Windows H.264 encoder, on the graphics card when it can",
    ),
    (Key::SystemEncoderOnOutput, "Named on the Output page"),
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
    (Key::AppearanceThemeTitle, "Theme"),
    (Key::AppearanceDarkGlass, "Dark Glass"),
    (Key::AppearanceLightGlass, "Light Glass"),
    (Key::AppearanceGlassTitle, "Glass"),
    (Key::AppearanceHighContrast, "High contrast is on in this computer's settings, so Open Record draws opaque high-contrast colours without lights, and the glass settings below have no effect. They apply again once you turn it off."),
    (Key::AppearanceNoTransparency, "Transparency effects are off in this computer's settings, so Open Record draws opaque surfaces, and the opacity and blur below have no effect. They apply again once you turn the effects on."),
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
    (Key::SelectionHelp, "Both records two files, one per canvas."),
    (Key::SelectionReading, "Reading what recordings record…"),
    (Key::SelectionCanvas, "Canvas"),
    (Key::SelectionPc, "PC"),
    (Key::SelectionMobile, "Mobile"),
    (Key::SelectionBoth, "Both"),
    (Key::SelectionEveryTrack, "Every track"),
    (Key::SelectionEveryTrackHelp, "Every track the audio routing records goes into the files, tracks added later too."),
    (Key::SelectionNoTrack, "No track is chosen: the files have no sound."),
    (Key::SelectionNoRouting, "The audio routing did not load: every track is recorded."),
    (Key::SelectionPcOnly, "On this computer Record uses the software encoder, which records the PC canvas only: Both records PC alone, and Mobile does not start."),
    (Key::SelectionSaved, "Saved. The next recording records it."),
    (Key::SelectionNotSaved, "Could not save what recordings record: {reason}."),
    // The shared text field.
    (Key::TextInputShow, "Show"),
    (Key::TextInputHide, "Hide"),
    (Key::TextInputShowNamed, "Show {name}"),
    (Key::TextInputHideNamed, "Hide {name}"),
    // Settings > Audio: the Devices panel.
    (Key::AudioDevicesRefusedTitle, "What you cannot listen to here"),
    (Key::AudioDevicesMeansOpening, "Opening…"),
    (Key::AudioDevicesBufferLabel, "Buffer"),
    (Key::AudioDevicesBufferName, "Buffer of {name}"),
    (Key::AudioDevicesMeansReconnecting, "Reconnecting: its sound stopped."),
    (Key::AudioDevicesMeansGone, "Not connected. You hear it again as soon as it is back."),
    (Key::AudioDevicesMeansClosed, "This application is not open. You hear it again when it is."),
    (Key::AudioDevicesBufferShared, "It runs at {size}: another input of Open Record already has this device open at {other}."),
    (Key::AudioDevicesBufferRefused, "No buffer size can be chosen: {reason}."),
    (Key::AudioDevicesInputNotOpen, "not open yet"),
    (Key::AudioDevicesProcessingWithEffects, "{processing} with {effects} of effects"),
    (Key::AudioDevicesLatency, "You hear it {total} late: input {input}, processing {processing}, output {output}."),
    (Key::AudioDevicesLatencyAtLeast, "You hear it at least {total} late: input {input}, processing {processing}; the device you listen on does not report its buffer."),
    (Key::AudioDevicesInputLate, "Its buffer is longer than the audio engine's latency, so it is heard as silence."),
    (Key::AudioDevicesFeedbackLoopback, "it records the device you listen on, so you would hear it again and again"),
    (Key::AudioDevicesFeedbackSameDevice, "its microphone is on the device you listen on, so the sound would feed back"),
    (Key::AudioDevicesAnotherInput, "another input"),
    (Key::AudioDevicesKeptOff, "You do not hear {name}: {reason}."),
    (Key::AudioDevicesSharesOne, "{names} shares a mix with it, so you do not hear it through that mix either."),
    (Key::AudioDevicesSharesMany, "{names} share a mix with it, so you do not hear them through that mix either."),
    (Key::AudioDevicesMonitorBuffer, "It plays with a buffer of {size}."),
    (Key::AudioDevicesMonitorNoBuffer, "This device does not report its buffer size."),
    (Key::AudioDevicesMonitorUnusable, "The device you listen on cannot be used: {reason}."),
    (Key::AudioDevicesReadFailed, "The audio devices cannot be read: {error}."),
    (Key::AudioDevicesBufferNotChanged, "The buffer size was not changed: {error}."),
    // The window's tabs.
    (Key::ShellTabProduction, "Production"),
    (Key::ShellTabLibrary, "Library"),
    (Key::ShellTabSettings, "Settings"),
    (Key::ShellTabMarketplace, "Marketplace"),
    (Key::ShellTabs, "Sections"),
    (Key::ShellAppearanceNotSaved, "Could not save the appearance settings: {error}."),
    (Key::WorkspaceNotSaved, "Could not save the Production tab’s layout, which lasts until Open Record closes: {reason}."),
];

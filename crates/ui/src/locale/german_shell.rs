//! The German texts of `english_shell.rs`.

use super::Key;

/// The keys of the frame with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::TitleBarAlpha, "Alpha"),
    (Key::TitleBarBeta, "Beta"),
    (Key::TitleBarDeveloperMode, "Entwicklermodus"),
    (Key::TitleBarMinimize, "Minimieren"),
    (Key::TitleBarMaximize, "Maximieren"),
    (Key::TitleBarRestore, "Wiederherstellen"),
    (Key::TitleBarClose, "Schließen"),
    (Key::MarketplaceTitle, "Marketplace"),
    (Key::MarketplaceSources, "Quellen"),
    (Key::MarketplaceAudioEffects, "Audioeffekte"),
    (Key::MarketplaceWidgets, "Widgets"),
    (Key::MarketplaceDestinations, "Ziele"),
    (Key::MarketplaceThemes, "Designs"),
    (
        Key::MarketplacePlanned,
        "In diese Kategorien ordnet ein Verzeichnis die Plugins ein:",
    ),
    (
        Key::MarketplaceNoRegistry,
        "Kein Plugin-Verzeichnis eingerichtet",
    ),
    (
        Key::MarketplaceNoRegistryBody,
        "Ein Verzeichnis ist eine Online-Liste von Plugins. Auf diesem Computer ist keines \
         eingerichtet, daher gibt es hier nichts zu durchsuchen oder zu aktualisieren.",
    ),
    (
        Key::MarketplaceCannotBrowse,
        "Diese Version kann kein Verzeichnis durchsuchen",
    ),
    (
        Key::MarketplaceCannotBrowseBody,
        "Ihre plugin-trust.json nennt ein Verzeichnis, aber diese Version verbindet sich \
         mit keinem. Es wurde nichts dorthin gesendet.",
    ),
    (
        Key::MarketplaceFromFile,
        "Ein Plugin, das Sie als Dateien haben, installieren Sie unter Einstellungen > \
         Plugins.",
    ),
    (
        Key::MarketplaceRights,
        "Ein Plugin läuft als Programm mit Ihren Rechten oder in einer Sandbox, nur mit \
         den Berechtigungen, die es anfordert. Open Record sagt, was zutrifft, prüft die \
         Dateien und die Signatur des Herausgebers und fragt Sie, bevor es läuft.",
    ),
    (
        Key::MarketplaceOpenPlugins,
        "Einstellungen > Plugins öffnen",
    ),
    (Key::SystemTitle, "System"),
    (
        Key::SystemIntro,
        "Was dieser Computer Open Record bietet. Fehlt etwas, nimmt Open Record den \
         nächsten hier genannten Weg.",
    ),
    (Key::SystemChecking, "Dieser Computer wird geprüft…"),
    (
        Key::SystemNotWired,
        "Diese Version prüft den Computer nicht.",
    ),
    (Key::SystemFound, "Gefunden"),
    (Key::SystemUsed, "Genutzt"),
    (Key::SystemCheckAgain, "Erneut prüfen"),
    (Key::SystemCheckingButton, "Wird geprüft…"),
    (
        Key::SystemAllPreferred,
        "Alles, was Open Record bevorzugt, ist verfügbar.",
    ),
    (Key::SystemNoticeLine, "{severity}: {notice}"),
    (Key::SystemSeverityError, "Fehler"),
    (Key::SystemSeverityWarning, "Warnung"),
    (Key::SystemSeverityNote, "Hinweis"),
    (Key::SystemAvailable, "Verfügbar"),
    (Key::SystemUnavailable, "Nicht verfügbar"),
    (Key::SystemNotChecked, "Auf diesem System nicht geprüft"),
    (Key::SystemNotUsed, "Auf diesem System nicht genutzt"),
    (Key::SystemNone, "Keine"),
    (Key::SystemLabelOs, "Betriebssystem"),
    (Key::SystemOsUnread, "Nicht lesbar"),
    (Key::SystemLabelAdapter, "Grafikkarte"),
    (Key::SystemAdaptersNone, "Keine gefunden"),
    (Key::SystemAdaptersUnlisted, "Hier nicht aufgelistet"),
    (Key::SystemAdapterGb, "{count}\u{a0}GB Videospeicher"),
    (Key::SystemAdapterMb, "{count}\u{a0}MB Videospeicher"),
    (Key::SystemAdapterSoftware, "per Software"),
    (
        Key::SystemDirect3dHardware,
        "Hardwaregerät, Funktionsebene {level}; {warp}",
    ),
    (Key::SystemDirect3dNoHardware, "Kein Hardwaregerät; {warp}"),
    (
        Key::SystemWarpAvailable,
        "Software-Rasterizer (WARP) verfügbar",
    ),
    (
        Key::SystemWarpUnavailable,
        "kein Software-Rasterizer (WARP)",
    ),
    (
        Key::SystemWarpUnknown,
        "Software-Rasterizer (WARP) nicht geprüft",
    ),
    (Key::SystemLabelNvenc, "NVIDIA-Encoder"),
    (
        Key::SystemNvencPresent,
        "Treiber installiert, NVENC-API {major}.{minor}",
    ),
    (
        Key::SystemNvencTooOld,
        "Treiber zu alt, NVENC-API {major}.{minor}",
    ),
    (Key::SystemNvencAbsent, "Kein NVIDIA-Treiber"),
    (Key::SystemLabelTransparency, "Fenstertransparenz"),
    (Key::SystemLabelCapture, "Bildschirmaufnahme"),
    (
        Key::SystemCaptureDuplication,
        "Desktop Duplication, nur Bildschirme",
    ),
    (Key::SystemLabelDrawing, "Zeichnen"),
    (
        Key::SystemRenderHardware,
        "Grafikkarte, Direct3D 11 auf Ebene {level}",
    ),
    (
        Key::SystemRenderWarp,
        "Software-Rasterizer (WARP), langsamer",
    ),
    (Key::SystemLabelEncoder, "Video-Encoder"),
    (Key::SystemEncoderSoftware, "Software-Encoder"),
    (
        Key::SystemEncoderWindows,
        "H.264-Encoder von Windows, wenn möglich auf der Grafikkarte",
    ),
    (Key::SystemEncoderOnOutput, "Steht auf der Seite „Ausgabe“"),
    (Key::SystemLabelSurfaces, "Fensterflächen"),
    (
        Key::SystemSurfacesGlass,
        "Glas, wie unter „Aussehen“ eingestellt",
    ),
    (
        Key::SystemSurfacesOpaque,
        "Deckend empfohlen: Das System kann kein Glas darstellen",
    ),
    (
        Key::SystemNoticeUnsupportedWindows,
        "Diese Windows-Version wird nicht unterstützt. Open Record braucht Windows 10 oder \
         neuer.",
    ),
    (
        Key::SystemNoticeUnknownOs,
        "Die Systemversion konnte nicht gelesen werden.",
    ),
    (
        Key::SystemNoticeNoVirtualCamera,
        "Die virtuelle Kamera braucht Windows 11.",
    ),
    (
        Key::SystemNoticeCaptureByDuplication,
        "Windows.Graphics.Capture ist nicht verfügbar. Bildschirme werden daher mit \
         Desktop Duplication aufgenommen, Fenster lassen sich nicht aufnehmen.",
    ),
    (
        Key::SystemNoticeNoScreenCapture,
        "Es wurde kein Weg gefunden, einen Bildschirm aufzunehmen.",
    ),
    (
        Key::SystemNoticeSoftwareRendering,
        "Keine Grafikkarte kann mit Direct3D 11 zeichnen, daher übernimmt das der \
         Software-Rasterizer. Vorschau und Ausgaben werden langsam sein.",
    ),
    (
        Key::SystemNoticeSoftwareAdapter,
        "Die Standard-Grafikkarte ist eine reine Softwarelösung. Mit installiertem \
         Grafiktreiber geht das Zeichnen schneller.",
    ),
    (
        Key::SystemNoticeNoDirect3d11,
        "Direct3D 11 ist nicht verfügbar, daher kann nichts gezeichnet werden.",
    ),
    (
        Key::SystemNoticeNvencDriverTooOld,
        "Der NVIDIA-Treiber ist zu alt für den NVIDIA-Encoder. Mit einem neueren Treiber \
         wird der Encoder verfügbar.",
    ),
    (
        Key::SystemNoticeSoftwareEncoding,
        "Videos werden per Software encodiert, das braucht mehr CPU.",
    ),
    (
        Key::SystemNoticeOpaqueWindows,
        "Das System kann keine durchscheinenden Fenster darstellen. Deckende Flächen unter \
         „Aussehen“ sehen hier richtig aus.",
    ),
    (Key::AppearanceThemeTitle, "Design"),
    (Key::AppearanceDarkGlass, "Dunkles Glas"),
    (Key::AppearanceLightGlass, "Helles Glas"),
    (Key::AppearanceGlassTitle, "Glas"),
    (
        Key::AppearanceHighContrast,
        "In den Einstellungen dieses Computers ist hoher Kontrast an. Open Record zeichnet \
         daher deckende, kontrastreiche Farben ohne Lichter, und die Glaseinstellungen \
         unten haben keine Wirkung. Sie gelten wieder, sobald Sie ihn ausschalten.",
    ),
    (
        Key::AppearanceNoTransparency,
        "In den Einstellungen dieses Computers sind Transparenzeffekte aus. Open Record \
         zeichnet daher deckende Flächen, und Deckkraft und Unschärfe unten haben keine \
         Wirkung. Sie gelten wieder, sobald Sie die Effekte einschalten.",
    ),
    (Key::AppearanceOpacity, "Deckkraft des Fensters"),
    (
        Key::AppearanceOpacityCaption,
        "Wie viel vom Desktop durchscheint.",
    ),
    (Key::AppearanceBlur, "Hintergrundunschärfe"),
    (
        Key::AppearanceBlurCaption,
        "Zeichnet weich, was hinter dem Fenster liegt.",
    ),
    (Key::AppearanceLight, "Umgebungslicht"),
    (
        Key::AppearanceLightCaption,
        "Farbiges Licht und Reflexe an den Kanten.",
    ),
    (Key::AppearanceGlow, "Leuchten"),
    (
        Key::AppearanceGlowCaption,
        "Lichtschein um aktive Bedienelemente.",
    ),
    (Key::AppearanceMaterialTitle, "Art der Unschärfe"),
    (
        Key::AppearanceMaterialCaption,
        "Acryl zeichnet Fenster weich; Mica nimmt die Farbe des Hintergrundbilds an.",
    ),
    (Key::AppearanceAcrylic, "Acryl"),
    (Key::AppearanceMica, "Mica"),
    (Key::AppearanceOpaque, "Deckend"),
    (Key::AppearanceOpaqueCaption, "Volle Flächen statt Glas."),
    (Key::AppearanceOpaqueCanvases, "Deckende Leinwände"),
    (
        Key::AppearanceOpaqueCanvasesCaption,
        "Die Vorschau zeigt nie den Desktop.",
    ),
    (Key::AppearancePointerLight, "Zeigerlicht"),
    (
        Key::AppearancePointerLightCaption,
        "Das Glas fängt Licht vom Mauszeiger ein.",
    ),
    (Key::AppearanceDisplayTitle, "Anzeige"),
    (Key::AppearanceScaleTitle, "Größe der Oberfläche"),
    (
        Key::AppearanceScaleCaption,
        "Passt Text und Bedienelemente an, soweit das Fenster Platz hat.",
    ),
    (Key::AppearanceMotionTitle, "Animationen"),
    (
        Key::AppearanceMotionCaption,
        "„System“ folgt der Animationseinstellung dieses Computers.",
    ),
    (
        Key::AppearanceMotionCaptionUnread,
        "Die Animationseinstellung dieses Computers wird hier nicht gelesen.",
    ),
    (Key::AppearanceMotionSystem, "System"),
    (Key::AppearanceMotionFull, "Alle"),
    (Key::AppearanceMotionReduced, "Reduziert"),
    (Key::AppearancePreviewQualityTitle, "Qualität der Vorschau"),
    (
        Key::AppearancePreviewQualityCaption,
        "Niedriger zeichnet weniger Pixel der Vorschau.",
    ),
    (Key::PreviewQualityFull, "Voll"),
    (Key::PreviewQualityBalanced, "Ausgewogen"),
    (Key::PreviewQualityLow, "Niedrig"),
    (Key::AppearanceLayoutTitle, "Anordnung"),
    (
        Key::AppearanceLayoutCaption,
        "Ordnet den Tab „Produktion“ sofort an.",
    ),
    (Key::AppearanceLayoutDefault, "Standard"),
    (Key::AppearanceLayoutPreview, "Vorschau im Fokus"),
    (Key::AppearanceLayoutMixer, "Großer Mixer"),
    (
        Key::DisplayReadFailed,
        "Die Anzeigeeinstellungen konnten nicht gelesen werden, daher gelten die \
         Standardwerte: {error}.",
    ),
    (
        Key::DisplaySaveFailed,
        "Die Anzeigeeinstellungen konnten nicht gespeichert werden: {error}.",
    ),
    (Key::MenuUnavailable, "Nicht verfügbar: {reason}"),
    (Key::SelectionTitle, "Leinwände und Spuren"),
    (
        Key::SelectionHelp,
        "„Beide“ nimmt zwei Dateien auf, eine pro Leinwand.",
    ),
    (
        Key::SelectionReading,
        "Es wird gelesen, was aufgenommen wird…",
    ),
    (Key::SelectionCanvas, "Leinwand"),
    (Key::SelectionPc, "PC"),
    (Key::SelectionMobile, "Mobil"),
    (Key::SelectionBoth, "Beide"),
    (Key::SelectionEveryTrack, "Alle Spuren"),
    (
        Key::SelectionEveryTrackHelp,
        "Jede Spur, die das Audio-Routing aufnimmt, kommt in die Dateien, auch später \
         hinzugefügte.",
    ),
    (
        Key::SelectionNoTrack,
        "Keine Spur ist gewählt: Die Dateien haben keinen Ton.",
    ),
    (
        Key::SelectionNoRouting,
        "Das Audio-Routing wurde nicht geladen: Alle Spuren werden aufgenommen.",
    ),
    (
        Key::SelectionPcOnly,
        "Auf diesem Computer nutzt „Aufnehmen“ den Software-Encoder, der nur die \
         PC-Leinwand aufnimmt: „Beide“ nimmt nur PC auf, und „Mobil“ startet nicht.",
    ),
    (
        Key::SelectionSaved,
        "Gespeichert. Gilt ab der nächsten Aufnahme.",
    ),
    (
        Key::SelectionNotSaved,
        "Was aufgenommen wird, konnte nicht gespeichert werden: {reason}.",
    ),
    (Key::TextInputShow, "Anzeigen"),
    (Key::TextInputHide, "Ausblenden"),
    (Key::TextInputShowNamed, "{name} anzeigen"),
    (Key::TextInputHideNamed, "{name} ausblenden"),
    (
        Key::AudioDevicesRefusedTitle,
        "Was Sie hier nicht mithören können",
    ),
    (Key::AudioDevicesMeansOpening, "Wird geöffnet…"),
    (Key::AudioDevicesBufferLabel, "Puffer"),
    (Key::AudioDevicesBufferName, "Puffer von {name}"),
    (
        Key::AudioDevicesMeansReconnecting,
        "Neuverbindung: Der Ton ist weg.",
    ),
    (
        Key::AudioDevicesMeansGone,
        "Nicht verbunden. Sie hören das Gerät wieder, sobald es zurück ist.",
    ),
    (
        Key::AudioDevicesMeansClosed,
        "Diese Anwendung ist nicht geöffnet. Sie hören sie wieder, sobald sie läuft.",
    ),
    (
        Key::AudioDevicesBufferShared,
        "Läuft mit {size}: Ein anderer Eingang von Open Record hat dieses Gerät schon mit \
         {other} geöffnet.",
    ),
    (
        Key::AudioDevicesBufferRefused,
        "Es lässt sich keine Puffergröße wählen: {reason}.",
    ),
    (Key::AudioDevicesInputNotOpen, "noch nicht geöffnet"),
    (
        Key::AudioDevicesProcessingWithEffects,
        "{processing}, davon {effects} für Effekte",
    ),
    (
        Key::AudioDevicesLatency,
        "Sie hören es {total} später: Eingang {input}, Verarbeitung {processing}, Ausgang \
         {output}.",
    ),
    (
        Key::AudioDevicesLatencyAtLeast,
        "Sie hören es mindestens {total} später: Eingang {input}, Verarbeitung \
         {processing}; das Gerät, auf dem Sie mithören, meldet seinen Puffer nicht.",
    ),
    (
        Key::AudioDevicesInputLate,
        "Der Puffer ist länger als die Latenz der Audio-Engine, daher ist nur Stille zu \
         hören.",
    ),
    (
        Key::AudioDevicesFeedbackLoopback,
        "es nimmt das Gerät auf, auf dem Sie mithören, Sie würden es also immer wieder \
         hören",
    ),
    (
        Key::AudioDevicesFeedbackSameDevice,
        "das Mikrofon gehört zum Gerät, auf dem Sie mithören, es gäbe also eine \
         Rückkopplung",
    ),
    (Key::AudioDevicesAnotherInput, "ein anderer Eingang"),
    (
        Key::AudioDevicesKeptOff,
        "Sie hören {name} nicht: {reason}.",
    ),
    (
        Key::AudioDevicesSharesOne,
        "{names} liegt im selben Mix, daher ist auch das über diesen Mix nicht zu hören.",
    ),
    (
        Key::AudioDevicesSharesMany,
        "{names} liegen im selben Mix, daher sind auch sie über diesen Mix nicht zu hören.",
    ),
    (
        Key::AudioDevicesMonitorBuffer,
        "Spielt mit einem Puffer von {size}.",
    ),
    (
        Key::AudioDevicesMonitorNoBuffer,
        "Dieses Gerät meldet seine Puffergröße nicht.",
    ),
    (
        Key::AudioDevicesMonitorUnusable,
        "Das Gerät zum Mithören ist nicht nutzbar: {reason}.",
    ),
    (
        Key::AudioDevicesReadFailed,
        "Die Audiogeräte sind nicht lesbar: {error}.",
    ),
    (
        Key::AudioDevicesBufferNotChanged,
        "Die Puffergröße wurde nicht geändert: {error}.",
    ),
    (Key::ShellTabProduction, "Produktion"),
    (Key::ShellTabLibrary, "Mediathek"),
    (Key::ShellTabSettings, "Einstellungen"),
    (Key::ShellTabMarketplace, "Marketplace"),
    (Key::ShellTabs, "Bereiche"),
    (
        Key::ShellAppearanceNotSaved,
        "Die Einstellungen zum Aussehen konnten nicht gespeichert werden: {error}.",
    ),
    (
        Key::WorkspaceNotSaved,
        "Die Anordnung des Tabs „Produktion“ konnte nicht gespeichert werden und gilt, bis \
         Open Record geschlossen wird: {reason}.",
    ),
];

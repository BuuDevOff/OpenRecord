//! The Spanish texts of `english_browser.rs`.

use super::Key;

/// The keys of the browser sources with their Spanish text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::SourceKindBrowser, "Navegador"),
    (Key::BrowserNoPage, "Ninguna página elegida."),
    (Key::BrowserAddress, "Dirección web…"),
    (Key::BrowserFile, "Elegir una página local…"),
    (Key::BrowserSize, "Tamaño…"),
    (Key::BrowserFps, "Fotogramas por segundo"),
    (Key::BrowserCss, "Hoja de estilos personalizada…"),
    (
        Key::BrowserMuted,
        "La página está en silencio: su sonido no se graba, ni se transmite, ni se oye.",
    ),
    (Key::BrowserReload, "Recargar la página"),
    (Key::BrowserSwitch, "Todas las fuentes de navegador"),
    (Key::BrowserAddressField, "Dirección web, http o https"),
    (
        Key::BrowserSizeField,
        "Ancho y alto en píxeles, por ejemplo 1920×1080",
    ),
    (
        Key::BrowserCssField,
        "Hoja de estilos, \\n para una línea nueva",
    ),
    (Key::BrowserNotChanged, "Ajuste sin cambiar. {reason}"),
    (
        Key::BrowserRefusedScheme,
        "Solo se pueden abrir direcciones http y https. Para un archivo, elige una página local.",
    ),
    (
        Key::BrowserRefusedAddress,
        "Esto no es una dirección web: comprueba el nombre del sitio, sin espacios ni nombres de \
         usuario.",
    ),
    (
        Key::BrowserRefusedLong,
        "La dirección supera los 2048 bytes.",
    ),
    (
        Key::BrowserRefusedFile,
        "No se puede usar la ruta de este archivo.",
    ),
    (
        Key::BrowserRefusedSize,
        "Escribe dos lados de entre 16 y 4096 píxeles, por ejemplo 1920×1080.",
    ),
    (
        Key::BrowserRefusedFps,
        "Elige entre 1 y 60 fotogramas por segundo.",
    ),
    (
        Key::BrowserRefusedCss,
        "La hoja de estilos supera los 8192 bytes o contiene un carácter de control.",
    ),
    (Key::PageNoPage, "Elige una página web o un archivo local."),
    (
        Key::PageNotInThisBuild,
        "Esta versión no puede mostrar páginas web.",
    ),
    (
        Key::PageTurnedOff,
        "Las fuentes de navegador están desactivadas.",
    ),
    (
        Key::PageRuntimeMissing,
        "Microsoft Edge WebView2 Runtime no está instalado o es demasiado antiguo. Open Record no \
         lo instala.",
    ),
    (
        Key::PageBrowserMissing,
        "No se encontró ningún navegador capaz de mostrar páginas web. Instala Chromium, Google \
         Chrome, Microsoft Edge, Brave o Vivaldi y luego recarga la página.",
    ),
    (
        Key::PageNotLoaded,
        "No se pudo cargar la página. Se vuelve a intentar de vez en cuando.",
    ),
    (
        Key::PageFileMissing,
        "No se encontró el archivo de la página. Se vuelve a buscar de vez en cuando.",
    ),
    (
        Key::PageStopped,
        "La página se detuvo; se está abriendo de nuevo.",
    ),
    (
        Key::PageStoppedTooOften,
        "La página se detuvo varias veces. Recárgala para volver a intentarlo.",
    ),
    (
        Key::PageTooMuchMemory,
        "La página usó más memoria de la permitida y se cerró. Recárgala para volver a intentarlo.",
    ),
    (
        Key::PageNotOpened,
        "No se pudo abrir la página. Recárgala para volver a intentarlo.",
    ),
];

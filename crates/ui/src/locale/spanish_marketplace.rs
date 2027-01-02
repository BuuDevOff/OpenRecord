//! The Spanish texts of `english_marketplace.rs`.

use super::Key;

/// The keys of the registry's list with their Spanish text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::MarketplaceBrowseTitle, "Plugins del registro"),
    (Key::MarketplaceSearch, "Buscar plugins"),
    (Key::MarketplaceCategory, "Categoría"),
    (Key::MarketplaceAll, "Todos"),
    (Key::MarketplaceRead, "Leer la lista"),
    (Key::MarketplaceRefresh, "Actualizar la lista"),
    (Key::MarketplaceReading, "Leyendo la lista del registro…"),
    (
        Key::MarketplaceNeverRead,
        "La lista aún no se ha leído. Open Record solo se conecta al registro cuando pulsas el \
         botón.",
    ),
    (
        Key::MarketplaceExpired,
        "Esta lista está caducada. Actualízala antes de instalar un plugin desde ella.",
    ),
    (
        Key::MarketplaceEmpty,
        "El registro no ofrece ningún plugin.",
    ),
    (
        Key::MarketplaceNothingFound,
        "Ningún plugin coincide con esta búsqueda y esta categoría.",
    ),
    (
        Key::MarketplaceMore,
        "Hay {count} {count:plugin más que coincide|plugins más que coinciden}. Afina la búsqueda \
         para ver más.",
    ),
    (Key::MarketplaceAsks, "Permisos: {list}"),
    (Key::MarketplaceAskStorage, "Guardar sus propios datos"),
    (
        Key::MarketplaceAskUnknown,
        "{word} (desconocido para esta versión)",
    ),
    (Key::MarketplaceAdded, "Añadidos por ti"),
    (
        Key::MarketplaceAddedBody,
        "Añadiste estos plugins con el comando «or plugin add». El registro no los ha comprobado. \
         Para quitar uno de esta lista, usa «or plugin delete».",
    ),
    (
        Key::MarketplaceAddedFailed,
        "No se pudo leer el paquete de {name} en el lugar desde el que lo añadiste, o ya no es el \
         mismo archivo. Añádelo de nuevo con «or plugin add».",
    ),
    (Key::MarketplaceInstall, "Instalar…"),
    (Key::MarketplaceInstallName, "Instalar {name} {version}"),
    (Key::MarketplaceUpdate, "Actualizar a {version}…"),
    (
        Key::MarketplaceUpdateName,
        "Actualizar {name} de {from} a {version}",
    ),
    (Key::MarketplaceInstalled, "Instalado"),
    (Key::MarketplaceDownloading, "Descargando {name}…"),
    (
        Key::MarketplaceWhyOffline,
        "No se puede acceder al registro. Comprueba tu conexión y vuelve a intentarlo.",
    ),
    (
        Key::MarketplaceWhyNotSetUp,
        "Hay que leer la lista antes de poder instalar un plugin desde ella.",
    ),
    (
        Key::MarketplaceWhyUntrusted,
        "La lista del registro no está firmada con la clave en la que confía Open Record, así que \
         se rechazó.",
    ),
    (
        Key::MarketplaceWhyUnreadable,
        "No se puede leer la respuesta del registro. No se cambió nada.",
    ),
    (
        Key::MarketplaceWhyNewer,
        "La lista del registro necesita una versión más reciente de Open Record.",
    ),
    (
        Key::MarketplaceWhyOutOfDate,
        "La lista del registro está caducada, así que se rechazó.",
    ),
    (
        Key::MarketplaceWhyNotOffered,
        "El registro ya no ofrece esta versión. Actualiza la lista.",
    ),
    (
        Key::MarketplaceWhyStorage,
        "No se pudieron escribir los archivos del registro en este equipo.",
    ),
    (Key::MarketplaceManage, "En este equipo"),
    (
        Key::MarketplaceManageBody,
        "Ajustes > Plugins muestra los plugins instalados y lo que puede hacer cada uno, los \
         actualiza, los devuelve a su versión anterior y los desinstala, e instala un plugin que \
         tengas en archivos. Para añadir un plugin a esta página desde GitHub o desde una carpeta, \
         usa el comando «or plugin add» en la línea de comandos.",
    ),
    (Key::MarketplaceDiscover, "Descubrir"),
    (Key::MarketplaceMine, "Mis plugins"),
    (Key::MarketplaceTrending, "Tendencias"),
    (Key::MarketplaceFresh, "Novedades"),
    (Key::MarketplaceUpdated, "Actualizados hace poco"),
    (Key::MarketplaceFeatured, "Destacados"),
    (Key::MarketplaceAllPlugins, "Todos los plugins"),
    (Key::MarketplaceResults, "Resultados"),
    (Key::MarketplaceDetails, "Detalles"),
    (Key::MarketplaceDetailsName, "Detalles de {name}"),
    (Key::MarketplaceBack, "Volver"),
    (Key::MarketplaceDownloads, "{count} descargas"),
    (Key::MarketplaceDownloadOne, "1 descarga"),
    (Key::MarketplaceVersion, "Versión {version}"),
    (Key::MarketplacePermissions, "Permisos"),
    (Key::MarketplacePictures, "Imágenes"),
    (Key::MarketplaceBefore, "Anteriores en {row}"),
    (Key::MarketplaceAfter, "Siguientes en {row}"),
    (
        Key::MarketplaceStart,
        "Encuentra plugins para tus escenas y tus transmisiones",
    ),
    (
        Key::MarketplaceNoneMine,
        "Aún no hay ningún plugin instalado en este equipo.",
    ),
    (
        Key::MarketplaceUnchecked,
        "El registro no ha comprobado este plugin.",
    ),
];

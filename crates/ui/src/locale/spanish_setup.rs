//! The Spanish texts of `english_setup.rs`.

use super::Key;

/// The keys of the installer with their text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::SetupInstall, "Instalar Open Record"),
    (Key::SetupUpdate, "Actualizar Open Record"),
    (Key::SetupReinstall, "Reinstalar Open Record"),
    (Key::SetupVersion, "Versión {version}"),
    (Key::SetupVersionReplaces, "Versión {version}, en lugar de {installed}"),
    (Key::SetupCamera, "Cámara virtual"),
    (
        Key::SetupCameraHelp,
        "Muestra tu escena como una cámara web en tus llamadas y otras aplicaciones.",
    ),
    (Key::SetupCameraNeeds, "Necesita Windows 11."),
    (Key::SetupDesktop, "Acceso directo en el escritorio"),
    (
        Key::SetupPermission,
        "Windows pedirá tu permiso una vez. Tus ajustes y grabaciones se conservan.",
    ),
    (Key::SetupInstalling, "Instalando Open Record…"),
    (Key::SetupUninstalling, "Desinstalando Open Record…"),
    (Key::SetupInstalled, "Open Record está instalado"),
    (Key::SetupInstalledHelp, "Lo encontrarás en el menú Inicio."),
    (
        Key::SetupInstalledNoCamera,
        "No se pudo instalar la cámara virtual. Podrás activarla más tarde en Open Record.",
    ),
    (Key::SetupUninstall, "Desinstalar Open Record"),
    (
        Key::SetupUninstallHelp,
        "Se quitarán la aplicación, sus accesos directos y su cámara virtual. Tus ajustes y \
         grabaciones se conservan.",
    ),
    (Key::SetupUninstalled, "Open Record está desinstalado"),
    (Key::SetupUninstalledHelp, "Tus ajustes y grabaciones siguen en este equipo."),
    (Key::SetupUninstalledCamera, "No se pudo quitar la cámara virtual."),
    (Key::SetupNotInstalled, "Open Record no se instaló"),
    (Key::SetupNotUninstalled, "Open Record no se desinstaló"),
    (Key::SetupRunning, "Open Record está abierto. Ciérralo y vuelve a intentarlo."),
    (
        Key::SetupCameraInUse,
        "Otra aplicación está usando la cámara virtual. Ciérrala y vuelve a intentarlo.",
    ),
    (
        Key::SetupNoSpace,
        "No hay suficiente espacio en el disco. Libera espacio y vuelve a intentarlo.",
    ),
    (Key::SetupDeclined, "Windows no recibió tu permiso, así que no se cambió nada."),
    (Key::SetupFailed, "Windows rechazó un cambio. Reinicia el equipo y vuelve a intentarlo."),
    (Key::SetupStepTerms, "Condiciones"),
    (Key::SetupTerms, "Condiciones de uso"),
    (Key::SetupTermsTestTitle, "Una versión de prueba"),
    (
        Key::SetupTermsAlpha,
        "Esta es una alfa, en fase de pruebas: algunas funciones pueden faltar, cambiar o fallar.",
    ),
    (
        Key::SetupTermsBeta,
        "Esta es una beta, en fase de pruebas: algunas funciones aún pueden cambiar o fallar.",
    ),
    (Key::SetupTermsAsIsTitle, "Se ofrece tal cual"),
    (
        Key::SetupTermsAsIs,
        "Open Record es gratis, con licencia MIT y sin ninguna garantía. Dentro de lo que permite \
         la ley, sus autores no responden de una pérdida, como la de una grabación.",
    ),
    (Key::SetupTermsUseTitle, "Lo que grabas"),
    (
        Key::SetupTermsUse,
        "Tú respondes de lo que grabas y transmites: el consentimiento de las personas, los \
         derechos de autor y las reglas de las plataformas.",
    ),
    (Key::SetupTermsSentTitle, "Informes y estadísticas"),
    (
        Key::SetupTermsSent,
        "Al abrirse por primera vez, Open Record pregunta si puede enviar informes de cierres \
         inesperados y estadísticas. No se envía nada sin tu sí.",
    ),
    (
        Key::SetupTermsSentTest,
        "Esta versión de prueba necesita tus informes de cierres inesperados y tus estadísticas. \
         Lo pregunta al abrirse por primera vez: sin tu sí, no se envía nada y permanece cerrada.",
    ),
    (Key::SetupTermsDataTitle, "Tus datos"),
    (
        Key::SetupTermsData,
        "Nunca tu nombre, tus claves, tus archivos ni lo que grabas. Tu dirección IP no se guarda. \
         Los informes se eliminan después de 90 días; las estadísticas, después de 25 meses.",
    ),
    (Key::SetupTermsMore, "Ver todo lo que se envía"),
    (Key::SetupTermsAccept, "Aceptar y continuar"),
    (Key::SetupUpdating, "Actualizando Open Record…"),
    (
        Key::SetupUpdatingHelp,
        "Open Record vuelve a abrirse solo. Di que sí cuando Windows pregunte.",
    ),
    (Key::SetupActionInstall, "Instalar"),
    (Key::SetupActionUninstall, "Desinstalar"),
    (Key::SetupActionOpen, "Abrir la aplicación"),
    (Key::SetupActionRetry, "Reintentar"),
    (Key::SetupActionCancel, "Cancelar"),
    (Key::SetupActionClose, "Cerrar"),
    (Key::SetupTagline, "Graba, transmite y guarda clips desde un solo estudio."),
    (Key::SetupStepChoose, "Tus opciones"),
    (Key::SetupStepInstall, "Instalación"),
    (Key::SetupStepReady, "Listo"),
    (Key::SetupWorkingHelp, "Tarda unos segundos. Di que sí cuando Windows pregunte."),
    (Key::SetupNext, "Al abrirse por primera vez, Open Record te ayuda a:"),
    (Key::SetupNextTheme, "Elegir un tema"),
    (Key::SetupNextTour, "Orientarte en el estudio"),
    (Key::SetupNextChannels, "Añadir tus canales"),
    (Key::SetupPlace, "Instalar en"),
    (Key::SetupPlaceHint, "Una carpeta, por ejemplo D:\\Apps"),
    (Key::SetupPlaceBrowse, "Examinar…"),
    (Key::SetupPlaceChoose, "Elegir"),
    (Key::SetupPlaceFinal, "Open Record estará en {folder}"),
    (Key::SetupPlaceRoom, "Ocupa {needs}. Hay {free} libres en {disk}"),
    (Key::SetupPlaceNeeds, "Ocupa {needs}."),
    (
        Key::SetupPlaceShort,
        "No hay suficiente espacio en {disk}: Open Record ocupa {needs} y hay {free} libres.",
    ),
    (
        Key::SetupPlaceNoWindow,
        "Windows no abrió su ventana de carpetas. Escribe la carpeta en el campo.",
    ),
    (
        Key::SetupPlaceWritten,
        "Escribe una carpeta completa en un disco de este equipo, por ejemplo D:\\Apps.",
    ),
    (
        Key::SetupPlaceTooLong,
        "Esta ruta es demasiado larga. Elige una carpeta más cerca de la raíz del disco.",
    ),
    (
        Key::SetupPlaceDisk,
        "Este no es un disco fijo de este equipo. No se admiten unidades de red, extraíbles ni \
         sustituidas.",
    ),
    (
        Key::SetupPlaceFileSystem,
        "Este disco no guarda quién puede cambiar un archivo. Elige un disco en NTFS.",
    ),
    (
        Key::SetupPlaceProtected,
        "No se instala nada en la carpeta de Windows ni en las carpetas de las cuentas. Elige otra \
         carpeta.",
    ),
    (
        Key::SetupPlaceLink,
        "Esta ruta pasa por un enlace o un nombre abreviado. Escribe la ruta real de la carpeta.",
    ),
    (
        Key::SetupPlaceOpen,
        "Programas sin derechos de administrador pueden cambiar esta carpeta u otra por encima. \
         Elige la raíz de un disco, por ejemplo D:\\, o una carpeta que solo puedan cambiar los \
         administradores.",
    ),
    (
        Key::SetupPlaceTaken,
        "Esta carpeta contiene otra cosa. Elige una carpeta vacía o una que aún no exista.",
    ),
    (Key::SetupActionChoose, "Elegir otra carpeta"),
];

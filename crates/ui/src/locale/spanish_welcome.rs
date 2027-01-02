//! The Spanish texts of `english_welcome.rs`.

use super::Key;

/// The keys of the first steps with their text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::WelcomeName, "Primeros pasos"),
    (Key::WelcomeStepTheme, "Tema"),
    (Key::WelcomeStepTour, "Recorrido"),
    (Key::WelcomeStepChannels, "Canales"),
    (Key::WelcomeTheme, "Elige tu tema"),
    (
        Key::WelcomeThemeHelp,
        "Cambia al momento. El cristal, su luz y su desenfoque están en Ajustes, en la página \
         Apariencia.",
    ),
    (Key::WelcomeDark, "Oscuro"),
    (Key::WelcomeLight, "Claro"),
    (Key::WelcomePlace, "{at} de {count}"),
    (Key::WelcomeScenes, "Crea una escena"),
    (
        Key::WelcomeScenesHelp,
        "Una escena es lo que verá la gente. Pulsa Añadir en Fuentes para poner en ella un juego, \
         una pantalla, una cámara web o una imagen.",
    ),
    (Key::WelcomeSound, "Comprueba tu sonido"),
    (
        Key::WelcomeSoundHelp,
        "Cada sonido tiene una tira en el mezclador. Habla: el nivel de tu micrófono debe moverse. \
         Si no se mueve, abre Dispositivos allí mismo.",
    ),
    (Key::WelcomeRecord, "Graba, o guarda un clip"),
    (
        Key::WelcomeRecordHelp,
        "Grabar guarda todo en este equipo. Con los clips activados, en Ajustes, una tecla guarda \
         lo que acaba de pasar.",
    ),
    (Key::WelcomeLive, "Transmite en vivo en todas partes"),
    (
        Key::WelcomeLiveHelp,
        "Activa los canales que quieras y pulsa Transmitir en vivo. Todos reciben la transmisión \
         al mismo tiempo.",
    ),
    (Key::WelcomeChannels, "Añade tus canales"),
    (
        Key::WelcomeChannelsHelp,
        "Inicia sesión y el canal está listo, o pega su clave de transmisión. Tus claves se quedan \
         en este equipo.",
    ),
    (
        Key::WelcomeKeysHelp,
        "Pega la clave de transmisión que te da cada plataforma. Tus claves se quedan en este \
         equipo.",
    ),
    (Key::WelcomeAsk, "¿Enviar informes de cierres inesperados y estadísticas?"),
    (
        Key::WelcomeAskHelp,
        "Nos ayudan a corregir problemas y a mejorar la aplicación. No se envía nada sin tu sí.",
    ),
    (
        Key::WelcomeAskReports,
        "El fallo y dónde ocurrió en el programa, las últimas líneas del registro, y las versiones \
         de la aplicación y del sistema.",
    ),
    (
        Key::WelcomeAskStatistics,
        "Cómo fue cada grabación o transmisión: los componentes de tu equipo, los ajustes de \
         video, los tipos de fuentes y plataformas, y lo que se perdió.",
    ),
    (
        Key::WelcomeAskUsage,
        "Con qué frecuencia y cuánto tiempo usas la aplicación, a medida que la usas, con su \
         idioma y su tema.",
    ),
    (
        Key::WelcomeAskChange,
        "Puedes elegir cada uno, y cambiar de opinión, en Ajustes > Privacidad.",
    ),
    (
        Key::WelcomeAskNeeded,
        "Esta beta los necesita: sin tu sí, no se envía nada y la aplicación permanece cerrada.",
    ),
    (
        Key::WelcomeAskNeededChange,
        "Puedes dejar de enviarlos en Ajustes > Privacidad. Esta beta se cierra entonces hasta que \
         los vuelvas a activar.",
    ),
    (Key::ClosedTitle, "Esta versión de prueba necesita tus informes"),
    (
        Key::ClosedHelp,
        "Ahora no se envía nada. Para usar esta beta, permite los informes de cierres inesperados \
         y las estadísticas.",
    ),
    (Key::ClosedStable, "Las versiones estables te dejarán elegir."),
    (Key::ClosedQuit, "Salir"),
    (Key::PrivacySending, "Informes y estadísticas"),
    (Key::PrivacyMore, "Más en el sitio web"),
    (Key::WelcomeAskYes, "Sí, enviarlos"),
    (Key::WelcomeAskNo, "No, no enviar nada"),
    (Key::WelcomeSkip, "Omitir"),
    (Key::WelcomePassTour, "Omitir el recorrido"),
    (Key::WelcomeBack, "Atrás"),
    (Key::WelcomeNext, "Continuar"),
    (Key::WelcomeFinish, "Abrir el estudio"),
    (Key::WelcomeAgain, "Volver a verlos"),
    (Key::WelcomeAgainHelp, "El tema, un breve recorrido por el estudio y tus canales."),
];

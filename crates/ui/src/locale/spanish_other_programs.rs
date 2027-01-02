//! The Spanish texts of `english_other_programs.rs`.

use super::Key;

/// The keys with their Spanish text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::OtherTitle, "Desde otro programa"),
    (
        Key::OtherIntro,
        "Open Record solo lee los archivos de los otros programas. Las claves de transmisión nunca \
         se leen.",
    ),
    (Key::OtherLooking, "Buscando los archivos de otros programas…"),
    (
        Key::OtherNothing,
        "No se encontró ninguna colección de escenas ni ningún perfil de OBS Studio en este \
         equipo.",
    ),
    (
        Key::OtherMore,
        "Hay {count} más que no aparecen aquí. Importar colección, en el panel Escenas, abre \
         cualquier archivo.",
    ),
    (
        Key::OtherCollectionAbout,
        "Colección de escenas de {program}. Se añade como una colección nueva.",
    ),
    (Key::OtherCollectionAdded, "La colección se añadió y ahora está abierta."),
    (Key::OtherNoLibrary, "Las colecciones de escenas no están disponibles en esta sesión."),
    (
        Key::OtherProfileAbout,
        "Ajustes de grabación y de video de un perfil de OBS Studio. Primero ves los cambios.",
    ),
    (Key::OtherImport, "Importar"),
    (Key::OtherImporting, "Importando…"),
    (Key::OtherSee, "Ver cambios"),
    (Key::OtherReading, "Leyendo…"),
    (Key::OtherChange, "{setting}: {before} → {after}"),
    (Key::OtherContainer, "Formato de grabación"),
    (Key::OtherBitrate, "Tasa de bits de video"),
    (Key::OtherSize, "Tamaño del lienzo PC"),
    (Key::OtherRate, "Fotogramas por segundo del lienzo PC"),
    (Key::OtherClips, "Duración de los clips"),
    (Key::OtherDelay, "Retraso instantáneo"),
    (Key::OtherKbps, "{count}\u{a0}kbit/s"),
    (Key::OtherFps, "{rate}\u{a0}fps"),
    (Key::OtherSeconds, "{count}\u{a0}s"),
    (Key::OtherProfileQuestion, "¿Cambiar estos ajustes por los del perfil «{name}»?"),
    (Key::OtherApply, "Cambiar ajustes"),
    (Key::OtherCancel, "Cancelar"),
    (Key::OtherProfileDone, "Los ajustes se cambiaron."),
    (
        Key::OtherProfileSame,
        "Nada que cambiar: los ajustes de este perfil que Open Record también tiene son los mismos \
         aquí, o el perfil no los indica.",
    ),
    (Key::OtherProfileFailed, "No se cambiaron todos los ajustes ({saved} de {count}): {reason}"),
    (Key::OtherLeftOut, "No importado: {names}."),
    (Key::OtherLeftContainer, "formato de grabación"),
    (Key::OtherLeftQuality, "calidad de grabación"),
    (Key::OtherLeftBitrate, "tasa de bits de video"),
    (Key::OtherLeftSize, "tamaño de la imagen"),
    (Key::OtherLeftRate, "fotogramas por segundo"),
    (Key::OtherLeftClips, "duración de la repetición"),
    (Key::OtherLeftDelay, "retraso de la transmisión"),
    (Key::OtherLeftSound, "tasa de bits de audio"),
    (Key::OtherLeftSplit, "división en archivos"),
    (Key::OtherLeftReconnect, "reconexión"),
    (Key::OtherWhyProfileUnreadable, "No se pudieron leer los ajustes de este perfil."),
    (Key::OtherWhyProfileLarge, "El archivo de ajustes de este perfil es demasiado grande."),
    (Key::OtherWhyProfileNone, "Este archivo no contiene los ajustes de un perfil."),
    (Key::OtherMedal, "Clips de Medal"),
    (
        Key::OtherMedalFound,
        "Se encontró la carpeta de Medal en este equipo. Los clips se copian, nunca se mueven.",
    ),
    (
        Key::OtherMedalChoose,
        "Elige la carpeta donde Medal guarda sus clips. Se copian, nunca se mueven.",
    ),
    (Key::OtherMedalLook, "Buscar clips"),
    (Key::OtherMedalPick, "Elegir carpeta"),
    (Key::OtherMedalQuestionOne, "¿Copiar 1 clip ({size}) a tu carpeta de grabaciones?"),
    (Key::OtherMedalQuestion, "¿Copiar {count} clips ({size}) a tu carpeta de grabaciones?"),
    (Key::OtherMedalAlready, "Ya copiados: {count}."),
    (
        Key::OtherMedalMore,
        "Esta carpeta contiene más clips de los que admite una importación. Importa de nuevo para \
         traer los demás.",
    ),
    (Key::OtherMedalCopy, "Copiar clips"),
    (Key::OtherMedalCopying, "Copiando clips: {percent}\u{a0}%"),
    (Key::OtherMedalNone, "No hay ningún clip en esta carpeta."),
    (Key::OtherMedalNoNew, "Todos los clips de esta carpeta ya se habían copiado."),
    (Key::OtherMedalDone, "Clips copiados: {count}. Están en la Biblioteca, en Clips."),
    (
        Key::OtherMedalFailed,
        "Clips que no se pudieron copiar: {count}. Importa de nuevo para reintentarlo.",
    ),
    (Key::OtherNoDialog, "No se pudo abrir el cuadro de diálogo de archivos."),
    (Key::OtherWhyFolder, "No se pudo leer esta carpeta."),
    (
        Key::OtherWhyOwnFolder,
        "Open Record guarda sus propios clips en esta carpeta o dentro de ella. Elige la de Medal.",
    ),
    (
        Key::OtherWhyNoRecordings,
        "No se puede usar la carpeta de grabaciones. Revísala en Ajustes, Grabación.",
    ),
    (
        Key::OtherWhyNoSpace,
        "No hay suficiente espacio libre en el disco de la carpeta de grabaciones.",
    ),
    (Key::OtherWhyCancelled, "Se canceló la copia."),
    (Key::OtherWhyClip, "No se pudo leer un clip."),
    (Key::OtherWhyWrite, "No se pudo escribir una copia."),
];

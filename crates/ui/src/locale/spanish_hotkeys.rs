//! The Spanish texts of `english_hotkeys.rs`.

use super::Key;

/// The keys of the Hotkeys page and the shortcuts it lists with their Spanish text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::HotkeysProduction, "Producción"),
    (Key::HotkeysProductionScope, "En cualquier parte de la pestaña Producción"),
    (Key::HotkeysScenes, "Escenas y fuentes"),
    (Key::HotkeysScenesScope, "Cuando el panel de escenas tiene el foco"),
    (Key::HotkeysPreview, "Vista previa"),
    (Key::HotkeysPreviewScope, "Después de hacer clic en el lienzo de la vista previa"),
    (Key::HotkeysChat, "Abrir o cerrar el chat"),
    (Key::HotkeysPerformance, "Abrir o cerrar el panel de rendimiento"),
    (Key::HotkeysMixer, "Contraer o expandir el mezclador"),
    (Key::HotkeysClose, "Cerrar el panel abierto o salir de la vista previa sola"),
    (Key::HotkeysPreviewOnly, "Mostrar solo la vista previa o toda la pestaña"),
    (Key::HotkeysRecord, "Iniciar la grabación o detenerla"),
    (Key::HotkeysStudioMode, "Activar o desactivar el modo estudio"),
    (Key::HotkeysTransition, "Enviar la vista previa al programa en el modo estudio"),
    (Key::HotkeysSwap, "Intercambiar la vista previa y el programa en el modo estudio"),
    (
        Key::HotkeysCanvas,
        "Elegir los lienzos sobre los que actúa una transición: ambos, PC o Móvil",
    ),
    (Key::HotkeysSaveClip1, "Guardar un clip de la primera duración corta"),
    (Key::HotkeysSaveClip2, "Guardar un clip de la segunda duración corta"),
    (Key::HotkeysSaveClip3, "Guardar un clip de la tercera duración corta"),
    (Key::HotkeysSaveClip, "Guardar un clip de los últimos momentos"),
    (Key::HotkeysLibrary, "Abrir o cerrar la biblioteca de grabaciones"),
    (Key::HotkeysDelayOn, "Activar el último Retraso instantáneo usado"),
    (Key::HotkeysDelayOff, "Desactivar el Retraso instantáneo"),
    (Key::HotkeysDelayIncrease, "Subir el retraso al siguiente preajuste integrado"),
    (Key::HotkeysDelayDecrease, "Bajar el retraso al siguiente preajuste integrado"),
    (Key::HotkeysDelayPreset, "Aplicar el siguiente de tus preajustes de retraso"),
    (
        Key::HotkeysDelayEmergency,
        "Protección de emergencia: retener lo que se capture a partir de ahora",
    ),
    (Key::HotkeysDelayReturn, "Volver al vivo desde el Retraso instantáneo"),
    (Key::HotkeysScene1, "Mostrar la escena 1 de la lista"),
    (Key::HotkeysScene2, "Mostrar la escena 2 de la lista"),
    (Key::HotkeysScene3, "Mostrar la escena 3 de la lista"),
    (Key::HotkeysScene4, "Mostrar la escena 4 de la lista"),
    (Key::HotkeysScene5, "Mostrar la escena 5 de la lista"),
    (Key::HotkeysScene6, "Mostrar la escena 6 de la lista"),
    (Key::HotkeysScene7, "Mostrar la escena 7 de la lista"),
    (Key::HotkeysScene8, "Mostrar la escena 8 de la lista"),
    (Key::HotkeysScene9, "Mostrar la escena 9 de la lista"),
    (Key::HotkeysUndo, "Deshacer el último cambio de las escenas"),
    (Key::HotkeysRedo, "Rehacer el último cambio deshecho"),
    (Key::HotkeysRename, "Cambiar el nombre de la escena o la fuente con el foco"),
    (
        Key::HotkeysRemove,
        "Quitar la escena con el foco o las fuentes seleccionadas, tras una pregunta",
    ),
    (Key::HotkeysDuplicate, "Duplicar la escena o la fuente con el foco"),
    (Key::HotkeysRowMenu, "Abrir el menú de la fila con el foco"),
    (Key::HotkeysMoveUp, "Subir una fila la escena o la fuente con el foco"),
    (Key::HotkeysMoveDown, "Bajar una fila la escena o la fuente con el foco"),
    (Key::HotkeysCancel, "Cerrar el menú, el campo del nombre o la pregunta antes de quitar"),
    (Key::HotkeysVisibility, "Mostrar u ocultar la fuente con el foco"),
    (Key::HotkeysLock, "Bloquear o desbloquear la fuente con el foco"),
    (Key::HotkeysFit, "Ajustar al lienzo la fuente con el foco"),
    (
        Key::HotkeysResetTransform,
        "Restablecer la posición, el tamaño, la rotación y el recorte de la fuente con el foco",
    ),
    (Key::HotkeysStopDrag, "Detener un arrastre y deshacerlo"),
    (Key::HotkeysItemMenu, "Abrir el menú del elemento seleccionado o del lienzo"),
    (Key::HotkeysItemVisibility, "Mostrar u ocultar el elemento seleccionado"),
    (Key::HotkeysItemLock, "Bloquear o desbloquear el elemento seleccionado"),
    (Key::HotkeysItemFit, "Ajustar el elemento seleccionado al lienzo"),
    (
        Key::HotkeysItemReset,
        "Restablecer la posición, el tamaño, la rotación y el recorte del elemento seleccionado",
    ),
    (Key::HotkeysItemRemove, "Quitar de su lienzo los elementos seleccionados"),
    (
        Key::HotkeysEditTransform,
        "Abrir o cerrar el editor de transformación, en cualquier parte de la pestaña",
    ),
    (
        Key::HotkeysInspect,
        "Abrir el inspector en la fuente seleccionada, en cualquier parte de la pestaña",
    ),
    (Key::HotkeysNudgeLeft, "Mover el elemento seleccionado un píxel a la izquierda"),
    (Key::HotkeysNudgeRight, "Mover el elemento seleccionado un píxel a la derecha"),
    (Key::HotkeysNudgeUp, "Mover el elemento seleccionado un píxel hacia arriba"),
    (Key::HotkeysNudgeDown, "Mover el elemento seleccionado un píxel hacia abajo"),
    (Key::HotkeysNudgeLeftFar, "Mover el elemento seleccionado diez píxeles a la izquierda"),
    (Key::HotkeysNudgeRightFar, "Mover el elemento seleccionado diez píxeles a la derecha"),
    (Key::HotkeysNudgeUpFar, "Mover el elemento seleccionado diez píxeles hacia arriba"),
    (Key::HotkeysNudgeDownFar, "Mover el elemento seleccionado diez píxeles hacia abajo"),
    (Key::HotkeysNoKeys, "sin teclas"),
    (Key::HotkeysSavedNone, "«{action}» vuelve a estar sin teclas."),
    (Key::HotkeysFixedScenes, "Esta tecla no se puede cambiar."),
    (
        Key::HotkeysFixedPreview,
        "Escape no se puede cambiar; las demás teclas de abajo se cambian en la lista de escenas y \
         fuentes.",
    ),
    (Key::HotkeysMovesInLists, "{keys} recorre las listas. Mantén pulsado también Ctrl o Alt."),
    (
        Key::HotkeysMovesInListsMac,
        "{keys} recorre las listas. Mantén pulsado también Cmd, Control u Opción.",
    ),
    (
        Key::HotkeysMixerKeys,
        "El mezclador, el panel de conexiones y la matriz de enrutamiento conservan sus propias \
         teclas.",
    ),
    (
        Key::HotkeysHeldByMixer,
        "{keys} queda para el mezclador, el panel de conexiones y la matriz de enrutamiento. Elige \
         otras teclas.",
    ),
    (Key::HotkeysUnreadable, "{keys} no se puede guardar como atajo. Prueba con otras teclas."),
    (
        Key::HotkeysControlKey,
        "{keys} queda para los controles: Tab, Entrar, Espacio, Escape, las flechas y las teclas \
         de edición no se dan a los atajos.",
    ),
    (
        Key::HotkeysNeedsModifier,
        "{keys} interferiría al escribir. Mantén pulsado también Ctrl o Alt, o usa una tecla de \
         función.",
    ),
    (
        Key::HotkeysNeedsModifierMac,
        "{keys} interferiría al escribir. Mantén pulsado también Cmd o Control, o usa una tecla de \
         función.",
    ),
    (Key::HotkeysSystemKey, "{keys} pertenece al sistema. Usa mejor Ctrl o Alt."),
    (
        Key::HotkeysTextEditing,
        "{keys} selecciona, copia, corta o pega en los campos de texto. Prueba con otras teclas.",
    ),
    (
        Key::HotkeysTaken,
        "{keys} ya se usa en «{action}». Elige otras teclas o cambia antes ese atajo.",
    ),
    (
        Key::HotkeysTakenByPreset,
        "{keys} aplica tu preajuste de retraso «{name}». Elige otras teclas o cámbialo antes en la \
         página Retraso instantáneo.",
    ),
    (Key::HotkeysRegistering, "Registrándolo en el sistema…"),
    (
        Key::HotkeysUnfit,
        "{keys} no puede funcionar en segundo plano, así que solo funciona cuando Open Record está \
         delante. Una letra, un número o de F1 a F24 con Ctrl o Alt sí pueden.",
    ),
    (
        Key::HotkeysWindowsKey,
        "{keys} incluye la tecla {key}, que el sistema se reserva, así que solo funciona cuando \
         Open Record está delante.",
    ),
    (
        Key::HotkeysF12,
        "Windows reserva F12 para su depurador, así que solo funciona cuando Open Record está \
         delante. Elige otras teclas.",
    ),
    (
        Key::HotkeysHeldByOther,
        "Otro programa usa {keys}, así que Open Record no recibe estas teclas, ni delante ni \
         detrás, mientras ese programa esté abierto. Elige otras teclas o cierra ese programa.",
    ),
    (
        Key::HotkeysRefused,
        "El sistema rechazó {keys}, así que solo funciona cuando Open Record está delante.",
    ),
    (
        Key::HotkeysUnavailable,
        "Los atajos globales no están disponibles aquí. Solo funciona cuando Open Record está \
         delante.",
    ),
    (
        Key::HotkeysNeedsPermission,
        "Los atajos globales necesitan un permiso. Solo funciona cuando Open Record está delante.",
    ),
    (
        Key::HotkeysBusy,
        "Los atajos globales ya están registrados. Solo funciona cuando Open Record está delante.",
    ),
    (
        Key::HotkeysNotRegistered,
        "No se pudieron registrar los atajos globales. Solo funciona cuando Open Record está \
         delante.",
    ),
    (Key::HotkeysSwitchNotSaved, "No se pudo guardar la opción: {error}. No cambió nada."),
    (Key::HotkeysOr, "o"),
    (Key::HotkeysSpoken, "{keys}: {action}"),
    (Key::HotkeysInBackground, "En segundo plano"),
    (Key::HotkeysPageHint, "{scope}. Pulsa Cambiar y luego las teclas nuevas."),
    (Key::HotkeysResetAll, "Restablecer todo"),
    (
        Key::HotkeysResetAllName,
        "Devolver a cada atajo de la pestaña Producción sus teclas predeterminadas",
    ),
    (Key::HotkeysCancelRecording, "Cancelar"),
    (Key::HotkeysChange, "Cambiar"),
    (Key::HotkeysStopRecording, "Dejar de registrar teclas para «{action}»"),
    (Key::HotkeysChangeName, "Cambiar el atajo de «{action}», ahora {keys}"),
    (Key::HotkeysReset, "Restablecer"),
    (Key::HotkeysResetName, "Devolver a «{action}» sus teclas predeterminadas, {keys}"),
    (Key::HotkeysBackgroundName, "«{action}» funciona cuando Open Record está en segundo plano"),
    (Key::HotkeysPressName, "Pulsa las teclas nuevas para «{action}». Escape cancela."),
    (Key::HotkeysPress, "Pulsa las teclas nuevas"),
    (Key::HotkeysSaved, "«{action}» es ahora {keys}."),
    (Key::HotkeysSavedDefault, "«{action}» vuelve a ser {keys}."),
    (Key::HotkeysAllDefault, "Todos los atajos recuperaron sus teclas predeterminadas."),
    (Key::HotkeysNotSaved, "No se pudieron guardar los atajos: {error}. No cambió nada."),
];

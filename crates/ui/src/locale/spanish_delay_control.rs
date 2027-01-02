//! The Spanish texts of `english_delay_control.rs`.

use super::Key;

/// The keys of the quick control with their Spanish text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::DelayQuickOff, "Sin retraso"),
    (Key::DelayQuickReady, "Retraso, {delay}"),
    (Key::DelayQuickBuilding, "Formándose, faltan {left}"),
    (Key::DelayQuickBuildingUntimed, "Formándose"),
    (Key::DelayQuickProtected, "Protegido, {delay}"),
    (Key::DelayQuickProtectedTo, "Protegido, {delay} → {target}"),
    (Key::DelayQuickPartly, "Protegido en parte, {delay}"),
    (Key::DelayQuickLowering, "Bajando a {delay}"),
    (Key::DelayQuickReturning, "Volviendo al vivo"),
    (Key::DelayQuickReconnecting, "Reconectando"),
    (Key::DelayQuickStopping, "Deteniendo"),
    (
        Key::DelayQuickCatchingUp,
        "Bajando a {delay}, faltan unos {left}",
    ),
    (Key::DelayQuickFinishing, "Terminando, faltan {left}"),
    (Key::DelayQuickDegraded, "Degradado"),
    (
        Key::DelayQuickSuspended,
        "Suspendido: no queda nada que mostrar",
    ),
    (Key::DelayQuickStorageLost, "Degradado: sin almacenamiento"),
    (Key::DelayQuickNotProtected, "Sin protección"),
    (Key::DelayQuickProtectionOff, "Protección desactivada"),
    (
        Key::DelayQuickProtectionRequested,
        "Protección aún no activa",
    ),
    (Key::DelayQuickProtectionActive, "Protección activa"),
    (
        Key::DelayQuickProtectionPartly,
        "Protección activa solo en los canales con retraso",
    ),
    (
        Key::DelayQuickProtectionViolated,
        "Protección rota: el control de fugas retuvo un paquete",
    ),
    (
        Key::DelayQuickDetail,
        "Retraso actual {current}, objetivo {target}",
    ),
    (
        Key::DelayQuickSentence,
        "{name}: {state}. {detail}. {protection}.",
    ),
    (Key::DelayQuickEach, "Retraso por canal"),
    (Key::DelayQuickMinutes, "{minutes}\u{a0}min"),
    (
        Key::DelayQuickMinutesSeconds,
        "{minutes}\u{a0}min {seconds}\u{a0}s",
    ),
    (Key::DelayPanelClose, "Cerrar el Retraso instantáneo"),
    (Key::DelayPanelField, "Retraso en segundos"),
    (Key::DelayPanelSeconds, "segundos"),
    (Key::DelayPanelSlider, "Retraso"),
    (Key::DelayPanelCommon, "Retrasos habituales"),
    (Key::DelayPanelApplyTo, "Aplicar a"),
    (Key::DelayPanelAll, "Todos los canales"),
    (Key::DelayPanelOne, "Un canal cada vez"),
    (Key::DelayPanelNoDelay, "sin retraso"),
    (Key::DelayPanelChannelOff, "desactivado"),
    (
        Key::DelayPanelRelay,
        "Todos los canales: el relé les da el mismo retraso.",
    ),
    (
        Key::DelayPanelNoChannel,
        "Aún no hay canales. El retraso se aplicará a los que añadas.",
    ),
    (
        Key::DelayPanelAllDelay,
        "Todos los canales salen con {delay} de retraso.",
    ),
    (
        Key::DelayPanelAllLive,
        "Todos los canales salen sin retraso.",
    ),
    (
        Key::DelayPanelEach,
        "Cada canal tiene su propio retraso. El que elijas aquí será para todos.",
    ),
    (
        Key::DelayPanelOneDelay,
        "{name} sale con {delay} de retraso.",
    ),
    (Key::DelayPanelOneLive, "{name} sale sin retraso."),
    (Key::DelayPanelPlays, "{name} lleva {delay} de retraso."),
    (
        Key::DelayPanelGoing,
        "{name} lleva {current} de retraso y va hacia {delay}.",
    ),
    (Key::DelayPanelLiveNow, "{name} está en vivo sin retraso."),
    (
        Key::DelayPanelSuspended,
        "{name} está suspendido hasta que termine la transmisión.",
    ),
    (
        Key::DelayPanelNotInStream,
        "{name} no está en esta transmisión: su retraso no puede cambiar ahora.",
    ),
    (
        Key::DelayPanelRaised,
        "La Protección competitiva mantiene al menos {delay}.",
    ),
    (
        Key::DelayPanelBelow,
        "Esto está por debajo del mínimo de la Protección competitiva, {delay}.",
    ),
    (Key::DelayPanelEnter, "Pulsa Entrar para aplicar {delay}."),
    (Key::DelayPanelRelease, "Suelta para aplicar."),
    (Key::DelayPanelSending, "Aplicando el retraso…"),
    (
        Key::DelayPanelQuestion,
        "¿Bajar el retraso de {name} a {delay}? Es una gran bajada de la protección.",
    ),
    (Key::DelayPanelMore, "Más"),
    (Key::DelayQuickPresetOff, "Desactivado"),
    (Key::DelayQuickLowerSection, "Cuando el retraso baja"),
    (Key::DelayQuickGradual, "Poco a poco"),
    (Key::DelayQuickSaveSkipped, "Guardar lo que se omite"),
    (Key::DelayQuickStopSection, "Detener la transmisión"),
    (Key::DelayQuickFinish, "Reproducir lo que espera y detener"),
    (
        Key::DelayQuickSaveAndStop,
        "Detener ya y guardar lo que espera",
    ),
    (
        Key::DelayQuickFinishChannel,
        "{name}: reproducir lo que espera y detener",
    ),
    (
        Key::DelayQuickSaveChannel,
        "{name}: detener ya y guardar lo que espera",
    ),
    (Key::DelayQuickReturnToLive, "Volver al vivo"),
    (Key::DelayQuickEmergency, "Protección de emergencia"),
    (
        Key::DelayQuickQuestion,
        "¿Bajar el retraso a {delay}? Es una gran bajada de la protección.",
    ),
    (Key::DelayQuickKeep, "Mantener el retraso"),
    (Key::DelayQuickLower, "Bajarlo"),
    (
        Key::DelayQuickUnavailable,
        "El Retraso instantáneo no funciona en esta versión.",
    ),
    (Key::DelayQuickRefused, "No aplicado: {reason}"),
    (
        Key::DelayQuickNoDelay,
        "Elige primero un retraso: aún no se usó ninguno.",
    ),
    (Key::DelayQuickHeldBack, "Emergencia: todo retenido"),
    (
        Key::DelayQuickLiveChannels,
        "Canales que transmiten en vivo, sin retraso: {count}.",
    ),
    (
        Key::DelayQuickBelowMinimum,
        "Canales públicos por debajo del mínimo de la Protección competitiva: {count}.",
    ),
    (
        Key::DelayQuickChannelsSuspended,
        "Canales suspendidos para no enviar nada antes de tiempo: {count}. Termina la transmisión \
         y vuelve a transmitir en vivo para recuperarlos.",
    ),
];

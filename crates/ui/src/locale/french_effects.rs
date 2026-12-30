//! The French table of the mixer's effect editor and its presets (ADR-0294).

use super::Key;

/// The keys whose French text is the English one.
#[cfg(test)]
pub(super) const SAME_AS_ENGLISH: &[Key] = &[
    Key::FxEq,
    Key::FxQ,
    Key::FxGain,
    Key::FxRatio,
    Key::FxRms,
    Key::FxMode,
];

/// The keys of the mixer's effect editor and its presets with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // The effects.
    (Key::FxEq, "EQ"),
    (Key::FxCompressor, "Compresseur"),
    (Key::FxLimiter, "Limiteur"),
    (Key::FxGate, "Noise gate"),
    (Key::FxExpander, "Expanseur"),
    (Key::FxDelay, "Délai"),
    (Key::FxReverb, "Réverbération"),
    (Key::FxDenoise, "Suppression du bruit"),
    (
        Key::FxPluginRunning,
        "Produit par une extension. Il retarde le son de 20\u{a0}ms.",
    ),
    (
        Key::FxPluginStarting,
        "L’extension démarre. D’ici là, le son reste tel quel.",
    ),
    (
        Key::FxPluginOff,
        "L’extension est désactivée\u{a0}: le son reste tel quel. Activez-la dans Paramètres > Extensions.",
    ),
    (
        Key::FxPluginStopped,
        "L’extension s’est arrêtée de façon inattendue\u{a0}: le son reste tel quel. Paramètres > Extensions indique si elle redémarre.",
    ),
    (
        Key::FxPluginMissing,
        "L’extension n’est pas installée\u{a0}: le son reste tel quel.",
    ),
    (
        Key::FxPluginLate,
        "Morceaux revenus trop tard depuis le démarrage d’Open Record, entendus sans l’effet\u{a0}: {count}.",
    ),
    // Their settings.
    (Key::FxFrequency, "Fréquence"),
    (Key::FxQ, "Q"),
    (Key::FxGain, "Gain"),
    (Key::FxThreshold, "Seuil"),
    (Key::FxRatio, "Ratio"),
    (Key::FxKnee, "Coude"),
    (Key::FxAttack, "Attaque"),
    (Key::FxRelease, "Relâchement"),
    (Key::FxMakeup, "Compensation"),
    (Key::FxLookahead, "Anticipation"),
    (Key::FxCeiling, "Plafond"),
    (Key::FxHysteresis, "Hystérésis"),
    (Key::FxRange, "Plage"),
    (Key::FxHold, "Maintien"),
    (Key::FxLongestTime, "Durée maximale"),
    (Key::FxTime, "Durée"),
    (Key::FxFeedback, "Réinjection"),
    (Key::FxMix, "Mélange"),
    (Key::FxRoomSize, "Taille de la pièce"),
    (Key::FxDamping, "Amortissement"),
    (Key::FxReduction, "Réduction"),
    (Key::FxSensitivity, "Sensibilité"),
    (Key::FxBandName, "Bande {band}, {name}"),
    (Key::FxBandSpoken, "{effect}, bande {band}, {name}"),
    (Key::FxSpoken, "{effect}, {name}"),
    (Key::FxBypassName, "Contourner {effect}"),
    (
        Key::FxMixName,
        "Mélange du son traité et du son direct de {effect}",
    ),
    (Key::FxEarlierName, "Avancer {effect} dans la chaîne"),
    (Key::FxLaterName, "Reculer {effect} dans la chaîne"),
    (Key::FxRemoveName, "Retirer {effect}"),
    (Key::FxLowPass, "Passe-bas"),
    (Key::FxHighPass, "Passe-haut"),
    (Key::FxLowShelf, "Plateau grave"),
    (Key::FxHighShelf, "Plateau aigu"),
    (Key::FxBell, "Cloche"),
    (Key::FxBandResponse, "{effect}, réponse de la bande {band}"),
    (Key::FxOff, "Non"),
    (Key::FxOption, "{group}\u{a0}: {option}"),
    (Key::FxBand, "Bande {band}"),
    (Key::FxDetector, "Détecteur"),
    (Key::FxDetectorOf, "Détecteur de {effect}"),
    (Key::FxPeak, "Crête"),
    (Key::FxRms, "RMS"),
    (Key::FxMode, "Mode"),
    (Key::FxModeOf, "Mode de {effect}"),
    // The effect presets.
    (Key::FxApplyPreset, "Appliquer le préréglage {name}"),
    (Key::FxRenamePreset, "Renommer le préréglage {name}"),
    (
        Key::FxExportPreset,
        "Exporter le préréglage {name} dans un fichier",
    ),
    (Key::FxDeletePreset, "Supprimer le préréglage {name}"),
    (
        Key::FxDeletePresetAgain,
        "Appuyez de nouveau pour supprimer le préréglage {name}",
    ),
    (
        Key::FxApplyFactory,
        "Appliquer le préréglage intégré {name}",
    ),
    (Key::FxVoice, "Voix"),
    (Key::FxVoiceNoisy, "Voix dans une pièce bruyante"),
    (Key::FxEvenLevels, "Niveaux homogènes"),
    (Key::FxNoClipping, "Sans écrêtage"),
    (
        Key::FxNoPresets,
        "Aucun préréglage enregistré. Enregistrez les effets d’une tranche pour les appliquer \
         à une autre.",
    ),
    (
        Key::FxBadName,
        "Nommez le préréglage avec 1 à 64\u{a0}caractères.",
    ),
    (Key::FxHeading, "Effets de {name}"),
    (
        Key::FxNone,
        "{name} n’a aucun effet. Ajoutez-en un pour traiter son signal.",
    ),
    (Key::FxPresetName, "Effets de {name}"),
    // The editor's buttons.
    (Key::FxBypass, "Contourner"),
    (Key::FxUp, "Monter"),
    (Key::FxDown, "Descendre"),
    (Key::FxRemove, "Retirer"),
    (Key::FxWetDry, "Traité/direct"),
    (
        Key::FxAddFull,
        "Ajouter un effet\u{a0}: la chaîne est pleine",
    ),
    (Key::FxAddName, "Ajouter un effet"),
    (Key::FxAdd, "Ajouter un effet"),
    (Key::FxPresetsName, "Préréglages d’effets"),
    (Key::FxPresets, "Préréglages"),
    (Key::FxCloseName, "Fermer les effets"),
    (Key::FxClose, "Fermer"),
    (
        Key::FxSaveFirst,
        "Enregistrer comme préréglage\u{a0}: ajoutez d’abord un effet",
    ),
    (Key::FxSaveName, "Enregistrer ces effets comme préréglage"),
    (Key::FxSaveAs, "Enregistrer comme préréglage"),
    (
        Key::FxImportName,
        "Importer un préréglage d’effets depuis un fichier",
    ),
    (Key::FxImport, "Importer…"),
    (Key::FxRenameField, "Renommer le préréglage"),
    (Key::FxSaveField, "Enregistrer le préréglage"),
    (Key::FxRename, "Renommer"),
    (Key::FxSave, "Enregistrer"),
    (Key::FxKeepName, "Garder le nom du préréglage"),
    (Key::FxCancelNew, "Annuler le nouveau préréglage"),
    (Key::FxCancel, "Annuler"),
    (Key::FxApply, "Appliquer"),
    (Key::FxExport, "Exporter…"),
    (Key::FxConfirmDelete, "Confirmer"),
    (Key::FxDelete, "Supprimer"),
    (Key::FxReading, "Lecture des préréglages…"),
    (Key::FxBuiltIn, "Intégrés"),
    (
        Key::FxNotApplied,
        "La modification de l’effet n’a pas été appliquée\u{a0}: {error}",
    ),
    (
        Key::FxPresetNotApplied,
        "Le préréglage n’a pas été appliqué\u{a0}: {error}",
    ),
    (
        Key::FxPresetNotSaved,
        "Le préréglage n’a pas été enregistré\u{a0}: {error}",
    ),
    (
        Key::FxPresetNotDeleted,
        "Le préréglage n’a pas été supprimé\u{a0}: {error}",
    ),
    (
        Key::FxPresetNotRenamed,
        "Le préréglage n’a pas été renommé\u{a0}: {error}",
    ),
    (
        Key::FxPresetNotImported,
        "Le préréglage n’a pas été importé\u{a0}: {error}",
    ),
    (Key::FxPresetField, "Nom du préréglage"),
    (Key::FxFileName, "Préréglage d’effets.json"),
    (Key::FxImportPrompt, "Importer"),
    (
        Key::FxNoDialog,
        "La boîte de dialogue des fichiers n’a pas pu être ouverte.",
    ),
    (
        Key::FxFileNotImported,
        "Le préréglage n’a pas été importé\u{a0}: {error}.",
    ),
    (
        Key::FxFileNotExported,
        "Le préréglage n’a pas été exporté\u{a0}: {error}.",
    ),
];

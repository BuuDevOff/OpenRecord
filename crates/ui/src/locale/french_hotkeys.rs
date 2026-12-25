//! The French table of the Hotkeys page and the shortcuts it lists (ADR-0294).

use super::Key;

/// The keys whose French text is the English one.
#[cfg(test)]
pub(super) const SAME_AS_ENGLISH: &[Key] = &[Key::HotkeysProduction];

/// The keys of the Hotkeys page and the shortcuts it lists with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // The parts of Production and when their keys work.
    (Key::HotkeysProduction, "Production"),
    (
        Key::HotkeysProductionScope,
        "Partout dans l’onglet Production",
    ),
    (Key::HotkeysScenes, "Scènes et sources"),
    (
        Key::HotkeysScenesScope,
        "Quand le panneau des scènes a le focus",
    ),
    (Key::HotkeysPreview, "Aperçu"),
    (
        Key::HotkeysPreviewScope,
        "Après un clic sur le canevas d’aperçu",
    ),
    // What each shortcut does.
    (Key::HotkeysChat, "Ouvrir ou fermer le chat"),
    (
        Key::HotkeysPerformance,
        "Ouvrir ou fermer le panneau des performances",
    ),
    (Key::HotkeysMixer, "Replier ou déplier la table de mixage"),
    (
        Key::HotkeysClose,
        "Fermer le panneau ouvert, ou quitter l’aperçu seul",
    ),
    (
        Key::HotkeysPreviewOnly,
        "Afficher l’aperçu seul, ou l’onglet entier",
    ),
    (
        Key::HotkeysRecord,
        "Démarrer l’enregistrement, ou l’arrêter",
    ),
    (
        Key::HotkeysStudioMode,
        "Activer ou désactiver le mode studio",
    ),
    (
        Key::HotkeysTransition,
        "Envoyer l’aperçu au programme en mode studio",
    ),
    (
        Key::HotkeysSwap,
        "Échanger l’aperçu et le programme en mode studio",
    ),
    (
        Key::HotkeysCanvas,
        "Choisir les canevas sur lesquels agit une transition\u{a0}: les deux, PC ou Mobile",
    ),
    (
        Key::HotkeysSaveClip1,
        "Enregistrer un clip de la première durée courte",
    ),
    (
        Key::HotkeysSaveClip2,
        "Enregistrer un clip de la deuxième durée courte",
    ),
    (
        Key::HotkeysSaveClip3,
        "Enregistrer un clip de la troisième durée courte",
    ),
    (
        Key::HotkeysSaveClip,
        "Enregistrer un clip des derniers instants",
    ),
    (
        Key::HotkeysLibrary,
        "Ouvrir ou fermer la bibliothèque des enregistrements",
    ),
    (
        Key::HotkeysDelayOn,
        "Activer le dernier délai instantané utilisé",
    ),
    (Key::HotkeysDelayOff, "Désactiver le délai instantané"),
    (
        Key::HotkeysDelayIncrease,
        "Augmenter le délai jusqu’au préréglage intégré suivant",
    ),
    (
        Key::HotkeysDelayDecrease,
        "Réduire le délai jusqu’au préréglage intégré suivant",
    ),
    (
        Key::HotkeysDelayPreset,
        "Appliquer le suivant de vos préréglages de délai",
    ),
    (
        Key::HotkeysDelayEmergency,
        "Protection d’urgence\u{a0}: retenir ce qui est capturé à partir de maintenant",
    ),
    (
        Key::HotkeysDelayReturn,
        "Quitter le délai instantané et revenir au direct",
    ),
    (Key::HotkeysScene1, "Afficher la scène 1 de la liste"),
    (Key::HotkeysScene2, "Afficher la scène 2 de la liste"),
    (Key::HotkeysScene3, "Afficher la scène 3 de la liste"),
    (Key::HotkeysScene4, "Afficher la scène 4 de la liste"),
    (Key::HotkeysScene5, "Afficher la scène 5 de la liste"),
    (Key::HotkeysScene6, "Afficher la scène 6 de la liste"),
    (Key::HotkeysScene7, "Afficher la scène 7 de la liste"),
    (Key::HotkeysScene8, "Afficher la scène 8 de la liste"),
    (Key::HotkeysScene9, "Afficher la scène 9 de la liste"),
    (
        Key::HotkeysUndo,
        "Annuler la dernière modification des scènes",
    ),
    (
        Key::HotkeysRedo,
        "Rétablir la dernière modification annulée",
    ),
    (
        Key::HotkeysRename,
        "Renommer la scène ou la source qui a le focus",
    ),
    (
        Key::HotkeysRemove,
        "Supprimer la scène qui a le focus ou les sources sélectionnées, après confirmation",
    ),
    (
        Key::HotkeysDuplicate,
        "Dupliquer la scène ou la source qui a le focus",
    ),
    (
        Key::HotkeysRowMenu,
        "Ouvrir le menu de la ligne qui a le focus",
    ),
    (
        Key::HotkeysMoveUp,
        "Monter d’une ligne la scène ou la source qui a le focus",
    ),
    (
        Key::HotkeysMoveDown,
        "Descendre d’une ligne la scène ou la source qui a le focus",
    ),
    (
        Key::HotkeysCancel,
        "Fermer le menu, le champ du nom ou la question de suppression",
    ),
    (
        Key::HotkeysVisibility,
        "Afficher ou masquer la source qui a le focus",
    ),
    (
        Key::HotkeysLock,
        "Verrouiller ou déverrouiller la source qui a le focus",
    ),
    (
        Key::HotkeysFit,
        "Ajuster au canevas la source qui a le focus",
    ),
    (
        Key::HotkeysResetTransform,
        "Réinitialiser la position, la taille, la rotation et le rognage de la source qui a le \
         focus",
    ),
    (Key::HotkeysStopDrag, "Arrêter un glissement et l’annuler"),
    (
        Key::HotkeysItemMenu,
        "Ouvrir le menu de l’élément sélectionné, ou du canevas",
    ),
    (
        Key::HotkeysItemVisibility,
        "Afficher ou masquer l’élément sélectionné",
    ),
    (
        Key::HotkeysItemLock,
        "Verrouiller ou déverrouiller l’élément sélectionné",
    ),
    (
        Key::HotkeysItemFit,
        "Ajuster l’élément sélectionné au canevas",
    ),
    (
        Key::HotkeysItemReset,
        "Réinitialiser la position, la taille, la rotation et le rognage de l’élément sélectionné",
    ),
    (Key::HotkeysEditTransform, "Ouvrir ou fermer l’éditeur de transformation, partout dans l’onglet"),
    (Key::HotkeysInspect, "Ouvrir l’inspecteur sur la source sélectionnée, partout dans l’onglet"),
    (Key::HotkeysNudgeLeft, "Déplacer l’élément sélectionné d’un pixel vers la gauche"),
    (Key::HotkeysNudgeRight, "Déplacer l’élément sélectionné d’un pixel vers la droite"),
    (Key::HotkeysNudgeUp, "Déplacer l’élément sélectionné d’un pixel vers le haut"),
    (Key::HotkeysNudgeDown, "Déplacer l’élément sélectionné d’un pixel vers le bas"),
    (Key::HotkeysNudgeLeftFar, "Déplacer l’élément sélectionné de dix pixels vers la gauche"),
    (Key::HotkeysNudgeRightFar, "Déplacer l’élément sélectionné de dix pixels vers la droite"),
    (Key::HotkeysNudgeUpFar, "Déplacer l’élément sélectionné de dix pixels vers le haut"),
    (Key::HotkeysNudgeDownFar, "Déplacer l’élément sélectionné de dix pixels vers le bas"),
    (Key::HotkeysNoKeys, "aucune touche"),
    (Key::HotkeysSavedNone, "«\u{a0}{action}\u{a0}» n’a de nouveau aucune touche."),
    (Key::HotkeysFixedScenes, "Cette touche ne se change pas."),
    (Key::HotkeysFixedPreview, "Échap ne se change pas\u{a0}; les autres touches ci-dessous se changent dans la liste des scènes et des sources."),
    (Key::HotkeysMovesInLists, "{keys} parcourt les listes. Ajoutez Ctrl ou Alt."),
    (Key::HotkeysMovesInListsMac, "{keys} parcourt les listes. Ajoutez Cmd, Contrôle ou Option."),
    (Key::HotkeysMixerKeys, "La table de mixage, la baie de brassage et la matrice de routage gardent leurs propres touches."),
    // Why keys were refused.
    (
        Key::HotkeysUnreadable,
        "{keys} ne peut pas servir de raccourci. Essayez d’autres touches.",
    ),
    (
        Key::HotkeysControlKey,
        "{keys} reste aux commandes\u{a0}: Tab, Entrée, Espace, Échap, les flèches et les \
         touches d’édition ne sont pas données aux raccourcis.",
    ),
    (
        Key::HotkeysNeedsModifier,
        "{keys} intercepterait la saisie. Ajoutez Ctrl ou Alt, ou utilisez une touche de \
         fonction.",
    ),
    (
        Key::HotkeysNeedsModifierMac,
        "{keys} intercepterait la saisie. Ajoutez Cmd ou Contrôle, ou utilisez une touche de \
         fonction.",
    ),
    (
        Key::HotkeysSystemKey,
        "{keys} appartient au système. Utilisez plutôt Ctrl ou Alt.",
    ),
    (
        Key::HotkeysTextEditing,
        "{keys} sélectionne, copie, coupe ou colle dans les champs de texte. Essayez d’autres \
         touches.",
    ),
    (
        Key::HotkeysTaken,
        "{keys} est pris par «\u{a0}{action}\u{a0}». Choisissez d’autres touches, ou changez \
         d’abord ce raccourci.",
    ),
    (
        Key::HotkeysTakenByPreset,
        "{keys} applique votre préréglage de délai «\u{a0}{name}\u{a0}». Choisissez d’autres \
         touches, ou changez-le d’abord sur la page Délai instantané.",
    ),
    // Shortcuts that work in the background.
    (Key::HotkeysRegistering, "Déclaration auprès du système…"),
    (
        Key::HotkeysUnfit,
        "{keys} ne peut pas fonctionner en arrière-plan\u{a0}: le raccourci n’agit que quand \
         Open Record est au premier plan. Une lettre, un chiffre ou F1 à F24 avec Ctrl ou Alt \
         le peut.",
    ),
    (
        Key::HotkeysWindowsKey,
        "{keys} contient la touche {key}, que le système se réserve\u{a0}: le raccourci n’agit \
         que quand Open Record est au premier plan.",
    ),
    (
        Key::HotkeysF12,
        "Windows réserve F12 à son débogueur\u{a0}: le raccourci n’agit que quand Open Record \
         est au premier plan. Choisissez d’autres touches.",
    ),
    (
        Key::HotkeysHeldByOther,
        "Un autre programme utilise {keys}\u{a0}: tant qu’il tourne, Open Record ne reçoit pas \
         ces touches, ni au premier plan ni derrière. Choisissez d’autres touches, ou fermez \
         ce programme.",
    ),
    (
        Key::HotkeysRefused,
        "Le système a refusé {keys}\u{a0}: le raccourci n’agit que quand Open Record est au \
         premier plan.",
    ),
    (
        Key::HotkeysUnavailable,
        "Les raccourcis globaux ne sont pas disponibles ici. Le raccourci n’agit que quand \
         Open Record est au premier plan.",
    ),
    (
        Key::HotkeysNeedsPermission,
        "Les raccourcis globaux demandent une autorisation. Le raccourci n’agit que quand Open \
         Record est au premier plan.",
    ),
    (
        Key::HotkeysBusy,
        "Les raccourcis globaux sont déjà déclarés. Le raccourci n’agit que quand Open Record \
         est au premier plan.",
    ),
    (
        Key::HotkeysNotRegistered,
        "Les raccourcis globaux n’ont pas pu être déclarés. Le raccourci n’agit que quand Open \
         Record est au premier plan.",
    ),
    (
        Key::HotkeysSwitchNotSaved,
        "Impossible d’enregistrer ce choix\u{a0}: {error}. Rien n’a changé.",
    ),
    // The page.
    (
        Key::HotkeysControls,
        "Champs de texte, curseurs et paramètres",
    ),
    (
        Key::HotkeysStreamKeys,
        "Les clés de stream ne sont jamais copiées ni coupées.",
    ),
    (
        Key::HotkeysTextKeys,
        "Champs de texte\u{a0}: Ctrl+flèches déplacent d’un mot\u{a0}; Ctrl+A, C, X et V \
         sélectionnent, copient, coupent et collent\u{a0}; Entrée valide, Échap annule.",
    ),
    (
        Key::HotkeysTextKeysMac,
        "Champs de texte\u{a0}: Option+flèches déplacent d’un mot\u{a0}; Commande+A, C, X et V \
         sélectionnent, copient, coupent et collent\u{a0}; Retour valide, Échap annule.",
    ),
    (
        Key::HotkeysSliderKeys,
        "Curseurs\u{a0}: les flèches déplacent de 1\u{a0}%, Page précédente et Page suivante \
         de 10\u{a0}%, Début et Fin vont aux extrémités.",
    ),
    (
        Key::HotkeysSettingsKeys,
        "Paramètres\u{a0}: Ctrl+F cherche dans les paramètres, Haut et Bas choisissent un \
         résultat et Entrée l’ouvre\u{a0}; Haut et Bas changent de page dans la liste\u{a0}; \
         Tab et Maj+Tab passent d’une commande à l’autre.",
    ),
    (
        Key::HotkeysSettingsKeysMac,
        "Paramètres\u{a0}: Commande+F cherche dans les paramètres, Haut et Bas choisissent un \
         résultat et Retour l’ouvre\u{a0}; Haut et Bas changent de page dans la liste\u{a0}; \
         Tab et Maj+Tab passent d’une commande à l’autre.",
    ),
    (Key::HotkeysOr, "ou"),
    (Key::HotkeysSpoken, "{keys}\u{a0}: {action}"),
    (Key::HotkeysInBackground, "En arrière-plan"),
    (
        Key::HotkeysPageHint,
        "{scope}. Appuyez sur Changer, puis sur les nouvelles touches.",
    ),
    (Key::HotkeysResetAll, "Tout réinitialiser"),
    (
        Key::HotkeysResetAllName,
        "Rendre à chaque raccourci de l’onglet Production ses touches par défaut",
    ),
    (Key::HotkeysCancelRecording, "Annuler"),
    (Key::HotkeysChange, "Changer"),
    (
        Key::HotkeysStopRecording,
        "Ne plus attendre de touches pour «\u{a0}{action}\u{a0}»",
    ),
    (
        Key::HotkeysChangeName,
        "Changer le raccourci de «\u{a0}{action}\u{a0}», actuellement {keys}",
    ),
    (Key::HotkeysReset, "Réinitialiser"),
    (
        Key::HotkeysResetName,
        "Rendre à «\u{a0}{action}\u{a0}» ses touches par défaut, {keys}",
    ),
    (
        Key::HotkeysBackgroundName,
        "«\u{a0}{action}\u{a0}» agit quand Open Record est en arrière-plan",
    ),
    (
        Key::HotkeysPressName,
        "Appuyez sur les nouvelles touches pour «\u{a0}{action}\u{a0}». Échap annule.",
    ),
    (Key::HotkeysPress, "Appuyez sur les touches"),
    (
        Key::HotkeysSaved,
        "«\u{a0}{action}\u{a0}» est maintenant {keys}.",
    ),
    (
        Key::HotkeysSavedDefault,
        "«\u{a0}{action}\u{a0}» est revenu à {keys}.",
    ),
    (
        Key::HotkeysAllDefault,
        "Chaque raccourci a retrouvé ses touches par défaut.",
    ),
    (
        Key::HotkeysNotSaved,
        "Impossible d’enregistrer les raccourcis\u{a0}: {error}. Rien n’a changé.",
    ),
];

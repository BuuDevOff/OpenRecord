//! The French table of the recovery notice and report (ADR-0207).

use super::Key;

/// The keys of the recovery notice and report with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // The notice.
    (Key::RecoveryRefused, "Rien n’a été fait\u{a0}: {error}."),
    (
        Key::RecoveryScanFailed,
        "Impossible de vérifier les enregistrements précédents\u{a0}: {reason}.",
    ),
    (
        Key::RecoveryDoneCopies,
        "La récupération est terminée. Les copies réparées sont conservées.",
    ),
    (
        Key::RecoveryDoneKept,
        "La récupération est terminée. Les enregistrements sont conservés tels quels.",
    ),
    (
        Key::RecoveryDoneDismissed,
        "La récupération est terminée. Les enregistrements écartés ne sont plus listés.",
    ),
    (
        Key::RecoveryNeedsOne,
        "{count}\u{a0}enregistrement précédent demande votre attention.",
    ),
    (
        Key::RecoveryNeedsMany,
        "{count}\u{a0}enregistrements précédents demandent votre attention.",
    ),
    (Key::RecoveryReview, "Examiner"),
    (
        Key::RecoveryReviewName,
        "Examiner les enregistrements précédents",
    ),
    (Key::RecoveryChecking, "Vérification…"),
    (Key::RecoveryCheckAgain, "Vérifier à nouveau"),
    (
        Key::RecoveryRescanName,
        "Vérifier à nouveau le dossier des enregistrements",
    ),
    (Key::RecoveryHide, "Masquer"),
    (
        Key::RecoveryHideName,
        "Masquer jusqu’au prochain démarrage d’Open Record",
    ),
    // The report.
    (Key::RecoveryTitle, "Enregistrements précédents"),
    (Key::RecoveryNothingLeft, "Plus rien à faire"),
    (Key::RecoveryToReview, "{count} à examiner"),
    (
        Key::RecoveryExplain,
        "Une réparation écrit une nouvelle copie, à côté de l’enregistrement ou dans le \
         dossier choisi dans les paramètres, et la vérifie. \
         L’original reste jusqu’à ce que vous le supprimiez. Un enregistrement complet peut \
         aussi être conservé tel quel, et celui dont rien ne peut être récupéré peut être \
         écarté\u{a0}: il reste sur le disque, hors de la liste.",
    ),
    (
        Key::RecoveryOneStep,
        "Une étape à la fois\u{a0}: les autres boutons attendent que celle-ci se termine.",
    ),
    // A recording's state.
    (
        Key::RecoveryFoundWhole,
        "Complet, mais il n’a pas été arrêté proprement.",
    ),
    (
        Key::RecoveryFoundRecoverable,
        "Interrompu. Sa partie complète peut être copiée dans un nouveau fichier.",
    ),
    (
        Key::RecoveryFoundUnrecoverable,
        "Rien ne peut être récupéré\u{a0}: {reason}.",
    ),
    (
        Key::RecoveryFoundUnreadable,
        "Il n’a pas pu être lu\u{a0}: ce qu’il contient n’est pas encore connu. Fermez les \
         programmes qui l’ont ouvert, puis vérifiez à nouveau.",
    ),
    (
        Key::RecoveryFoundNewer,
        "Enregistré par une version plus récente d’Open Record, il n’est donc pas modifié.",
    ),
    (
        Key::RecoveryRepairingConfirmed,
        "Copie de la partie confirmée sur le disque dans un nouveau fichier, puis \
         vérification…",
    ),
    (
        Key::RecoveryRepairingComplete,
        "Copie de la partie complète dans un nouveau fichier, puis vérification…",
    ),
    (
        Key::RecoveryRepairFailed,
        "Impossible de le réparer\u{a0}: {reason}. L’original est conservé.",
    ),
    (Key::RecoveryRemovingOriginal, "Suppression de l’original…"),
    (
        Key::RecoveryRemoveFailed,
        "Impossible de supprimer l’original\u{a0}: {reason}. Sa copie «\u{a0}{copy}\u{a0}» \
         est conservée.",
    ),
    (
        Key::RecoveryRemoved,
        "L’original a été supprimé. Sa copie «\u{a0}{copy}\u{a0}» est conservée.",
    ),
    (
        Key::RecoveryKeepingCheck,
        "Vérification qu’il est complet, puis conservation tel quel…",
    ),
    (
        Key::RecoveryKeepFailed,
        "Impossible de le conserver tel quel\u{a0}: {reason}. Rien n’a été modifié.",
    ),
    (
        Key::RecoveryKept,
        "Conservé tel quel. C’est désormais un enregistrement terminé.",
    ),
    (Key::RecoveryDismissingNote, "Mise à l’écart en cours…"),
    (
        Key::RecoveryDismissFailed,
        "Impossible de l’écarter\u{a0}: {reason}. Il est toujours listé.",
    ),
    (
        Key::RecoveryDismissed,
        "Écarté. Il reste sur le disque tel quel et n’est plus listé.",
    ),
    (
        Key::RecoveryRepairedWhole,
        "Réparé. Sa copie «\u{a0}{copy}\u{a0}» le contient en entier\u{a0}: {kept}.",
    ),
    (
        Key::RecoveryRepairedPartial,
        "Réparé. Sa copie «\u{a0}{copy}\u{a0}» est partielle, plus courte que \
         l’enregistrement\u{a0}: elle garde {kept}, et il manque {missing}.",
    ),
    (Key::RecoveryCutEnd, "la fin coupée"),
    (Key::RecoveryAtLeastEnd, "au moins {duration} à la fin"),
    // A recording's buttons.
    (Key::RecoveryRepair, "Réparer dans une copie"),
    (Key::RecoveryTryAgain, "Réessayer"),
    (Key::RecoveryRepairing, "Réparation…"),
    (Key::RecoveryRemoving, "Suppression…"),
    (Key::RecoveryKeeping, "Conservation…"),
    (Key::RecoveryDismissing, "Mise à l’écart…"),
    (Key::RecoveryActionName, "{action}\u{a0}: {name}"),
    (Key::RecoveryRemoveOriginalAsk, "Supprimer l’original…"),
    (
        Key::RecoveryRemoveOriginalName,
        "Supprimer l’original {name}",
    ),
    (Key::RecoveryKeepAsIs, "Conserver tel quel"),
    (Key::RecoveryKeepAsIsName, "Conserver {name} tel quel"),
    (Key::RecoveryCopyConfirmed, "Copier la partie confirmée"),
    (
        Key::RecoveryCopyConfirmedName,
        "Copier seulement la partie de {name} confirmée sur le disque",
    ),
    (Key::RecoveryDismissAsk, "Écarter…"),
    (Key::RecoveryDismissName, "Écarter {name}"),
    // The questions.
    (
        Key::RecoveryRemoveQuestionWhole,
        "Supprimer l’original «\u{a0}{name}\u{a0}»\u{a0}? Sa copie «\u{a0}{copy}\u{a0}» le \
         contient en entier. Cette action est irréversible.",
    ),
    (
        Key::RecoveryRemoveQuestionPartial,
        "Supprimer l’original «\u{a0}{name}\u{a0}»\u{a0}? Sa copie «\u{a0}{copy}\u{a0}» est \
         partielle, plus courte que l’enregistrement\u{a0}: elle garde {kept}, et \
         {missing} disparaît avec l’original. Cette action est irréversible.",
    ),
    (
        Key::RecoveryDismissQuestion,
        "Écarter «\u{a0}{name}\u{a0}»\u{a0}? Rien ne peut en être récupéré. Rien n’est \
         supprimé\u{a0}: il reste sur le disque tel quel et ne sera plus listé, sauf s’il \
         change.",
    ),
    (
        Key::RecoveryDismissUnreadQuestion,
        "Écarter «\u{a0}{name}\u{a0}»\u{a0}? Il n’a pas pu être lu\u{a0}: il contient \
         peut-être encore un enregistrement. Rien n’est supprimé\u{a0}: il reste sur le disque \
         tel quel et sera de nouveau listé dès qu’il pourra être lu.",
    ),
    (Key::RecoveryKeep, "Conserver"),
    (Key::RecoveryKeepListed, "Garder dans la liste"),
    (Key::RecoveryRemoveOriginal, "Supprimer l’original"),
    (Key::RecoveryDismiss, "Écarter"),
];

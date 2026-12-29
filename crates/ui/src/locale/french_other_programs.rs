//! The French table of what is brought from other programs (ADR-0428).

use super::Key;

/// The keys whose French is the English one.
#[cfg(test)]
pub(super) const SAME_AS_ENGLISH: &[Key] = &[Key::OtherKbps, Key::OtherSeconds];

/// The keys with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::OtherTitle, "Depuis un autre logiciel"),
    (
        Key::OtherIntro,
        "Open Record ne fait que lire les fichiers des autres logiciels. Les clés de stream ne \
         sont jamais lues.",
    ),
    (
        Key::OtherLooking,
        "Recherche des fichiers des autres logiciels…",
    ),
    (
        Key::OtherNothing,
        "Aucune collection de scènes ni aucun profil OBS Studio n’a été trouvé sur cet \
         ordinateur.",
    ),
    (
        Key::OtherMore,
        "{count} de plus ne sont pas affichées ici. Importer une collection, dans le panneau \
         Scènes, ouvre n’importe quel fichier.",
    ),
    (
        Key::OtherCollectionAbout,
        "Collection de scènes de {program}. Elle est ajoutée comme nouvelle collection.",
    ),
    (
        Key::OtherCollectionAdded,
        "La collection a été ajoutée et est maintenant ouverte.",
    ),
    (
        Key::OtherNoLibrary,
        "Les collections de scènes ne sont pas disponibles dans cette session.",
    ),
    (
        Key::OtherProfileAbout,
        "Réglages d’enregistrement et de vidéo d’un profil OBS Studio. Vous voyez d’abord les \
         changements.",
    ),
    (Key::OtherImport, "Importer"),
    (Key::OtherImporting, "Importation…"),
    (Key::OtherSee, "Voir les changements"),
    (Key::OtherReading, "Lecture…"),
    (Key::OtherChange, "{setting}\u{a0}: {before} → {after}"),
    (Key::OtherContainer, "Format d’enregistrement"),
    (Key::OtherBitrate, "Débit vidéo"),
    (Key::OtherSize, "Taille du canevas PC"),
    (Key::OtherRate, "Images par seconde du canevas PC"),
    (Key::OtherClips, "Durée des clips"),
    (Key::OtherDelay, "Délai instantané"),
    (Key::OtherKbps, "{count} kbit/s"),
    (Key::OtherFps, "{rate} i/s"),
    (Key::OtherSeconds, "{count} s"),
    (
        Key::OtherProfileQuestion,
        "Remplacer ces réglages par ceux du profil «\u{a0}{name}\u{a0}»\u{a0}?",
    ),
    (Key::OtherApply, "Changer les réglages"),
    (Key::OtherCancel, "Annuler"),
    (Key::OtherProfileDone, "Les réglages ont été changés."),
    (
        Key::OtherProfileSame,
        "Rien à changer\u{a0}: les réglages de ce profil qu’Open Record a aussi sont les mêmes \
         ici, ou le profil ne les donne pas.",
    ),
    (
        Key::OtherProfileFailed,
        "Tous les réglages n’ont pas été changés ({saved} sur {count})\u{a0}: {reason}",
    ),
    (Key::OtherLeftOut, "Non importés\u{a0}: {names}."),
    (Key::OtherLeftContainer, "format d’enregistrement"),
    (Key::OtherLeftQuality, "qualité d’enregistrement"),
    (Key::OtherLeftBitrate, "débit vidéo"),
    (Key::OtherLeftSize, "taille de l’image"),
    (Key::OtherLeftRate, "images par seconde"),
    (Key::OtherLeftClips, "durée des replays"),
    (Key::OtherLeftDelay, "délai du stream"),
    (Key::OtherLeftSound, "débit audio"),
    (Key::OtherLeftSplit, "découpage des fichiers"),
    (Key::OtherLeftReconnect, "reconnexion"),
    (
        Key::OtherWhyProfileUnreadable,
        "Les réglages de ce profil n’ont pas pu être lus.",
    ),
    (
        Key::OtherWhyProfileLarge,
        "Le fichier de réglages de ce profil est trop gros.",
    ),
    (
        Key::OtherWhyProfileNone,
        "Ce fichier ne contient pas les réglages d’un profil.",
    ),
    (Key::OtherMedal, "Clips de Medal"),
    (
        Key::OtherMedalFound,
        "Le dossier de Medal a été trouvé sur cet ordinateur. Les clips sont copiés, jamais \
         déplacés.",
    ),
    (
        Key::OtherMedalChoose,
        "Choisissez le dossier où Medal garde ses clips. Ils sont copiés, jamais déplacés.",
    ),
    (Key::OtherMedalLook, "Chercher les clips"),
    (Key::OtherMedalPick, "Choisir le dossier"),
    (
        Key::OtherMedalQuestionOne,
        "Copier 1 clip ({size}) dans votre dossier d’enregistrements\u{a0}?",
    ),
    (
        Key::OtherMedalQuestion,
        "Copier {count} clips ({size}) dans votre dossier d’enregistrements\u{a0}?",
    ),
    (Key::OtherMedalAlready, "Déjà copiés\u{a0}: {count}."),
    (
        Key::OtherMedalMore,
        "Ce dossier contient plus de clips qu’une importation n’en prend. Relancez \
         l’importation pour avoir les autres.",
    ),
    (Key::OtherMedalCopy, "Copier les clips"),
    (
        Key::OtherMedalCopying,
        "Copie des clips\u{a0}: {percent}\u{a0}%",
    ),
    (Key::OtherMedalNone, "Il n’y a aucun clip dans ce dossier."),
    (
        Key::OtherMedalNoNew,
        "Tous les clips de ce dossier ont déjà été copiés.",
    ),
    (
        Key::OtherMedalDone,
        "Clips copiés\u{a0}: {count}. Ils sont dans la Bibliothèque, sous Clips.",
    ),
    (
        Key::OtherMedalFailed,
        "Clips qui n’ont pas pu être copiés\u{a0}: {count}. Relancez l’importation pour \
         réessayer.",
    ),
    (
        Key::OtherNoDialog,
        "La boîte de dialogue des fichiers n’a pas pu être ouverte.",
    ),
    (Key::OtherWhyFolder, "Ce dossier n’a pas pu être lu."),
    (
        Key::OtherWhyOwnFolder,
        "Open Record garde ses propres clips dans ce dossier, ou à l’intérieur. Choisissez \
         celui de Medal.",
    ),
    (
        Key::OtherWhyNoRecordings,
        "Le dossier d’enregistrements ne peut pas être utilisé. Vérifiez-le dans Paramètres, \
         Enregistrement.",
    ),
    (
        Key::OtherWhyNoSpace,
        "Il n’y a pas assez d’espace libre sur le disque du dossier d’enregistrements.",
    ),
    (Key::OtherWhyCancelled, "La copie a été annulée."),
    (Key::OtherWhyClip, "Un clip n’a pas pu être lu."),
    (Key::OtherWhyWrite, "Une copie n’a pas pu être écrite."),
];

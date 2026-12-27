//! The French table of the safe mode notice and of the crash logs and
//! telemetry consent on the Privacy page (ADR-0219, ADR-0265).

use super::Key;

/// The keys of safe mode and of the telemetry consent with their French
/// text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::SafeModeTitle, "Mode sans échec"),
    (
        Key::SafeModeAsked,
        "Open Record a été lancé avec --safe-mode.",
    ),
    (
        Key::SafeModeFailedStarts,
        "Open Record a démarré en mode sans échec, car les {count} derniers démarrages ne \
         sont pas allés à leur terme.",
    ),
    (
        Key::SafeModeClosed,
        "Les scènes enregistrées et leurs sources, la disposition enregistrée, le routage \
         audio et les extensions ne sont pas ouverts, et rien n’est enregistré à leur place.",
    ),
    (
        Key::SafeModeLeaveAsked,
        "Pour quitter le mode sans échec, fermez Open Record et relancez-le sans \
         --safe-mode.",
    ),
    (
        Key::SafeModeLeaveAgain,
        "Pour quitter le mode sans échec, fermez Open Record et relancez-le.",
    ),
    (Key::SafeModeAlreadyOpen, "Open Record est déjà ouvert"),
    (
        Key::SafeModeAlreadyOpenBody,
        "Pour le démarrer en mode sans échec, fermez-le d’abord, puis relancez-le avec \
         --safe-mode.",
    ),
    (
        Key::PrivacyCrashLogs,
        "Quand Open Record plante, il écrit un journal de plantage dans le dossier \
         crash-logs de votre dossier de réglages, sans clés, chemins ni noms entre \
         guillemets. Les dix derniers sont gardés. Ils ne sont envoyés que si vous \
         l’autorisez ci-dessous.",
    ),
    (Key::PrivacyTelemetry, "Rapports de plantage et d’erreur"),
    (
        Key::PrivacyTelemetryConsent,
        "Envoyer les rapports de plantage et d’erreur",
    ),
    (
        Key::PrivacyTelemetryHelp,
        "Désactivé sauf si vous l’activez. Un rapport dit ce qui a échoué, vos versions d’Open \
         Record et de Windows, et les dernières lignes du journal, sans clés, chemins ni votre \
         nom. Il va à api.openrecord.studio, qui le garde 90 jours sans votre adresse ni \
         aucun identifiant. Seul ce qui arrive à partir de maintenant est envoyé.",
    ),
    (
        Key::PrivacyTelemetryNotSaved,
        "Votre réponse sur les rapports n’a pas pu être enregistrée. {reason}",
    ),
    (Key::PrivacyStatistics, "Statistiques de performances"),
    (
        Key::PrivacyStatisticsConsent,
        "Envoyer les statistiques de performances",
    ),
    (
        Key::PrivacyStatisticsHelp,
        "Désactivé sauf si vous l’activez. Après chaque enregistrement ou live de plus de \
         30 secondes, un résumé dit comment il s’est passé : processeur, carte graphique, \
         pilote, mémoire, versions d’Open Record et de Windows, encodeur, taille, images \
         par seconde, débit, nombre de destinations, durée, part de l’ordinateur et de la \
         connexion utilisée, temps pris par chaque image, images et son perdus. Rien ne dit \
         ce que vous avez enregistré, où vous avez diffusé ni qui vous êtes. Vous pouvez \
         lire ici le dernier résumé. Il va à api.openrecord.studio, qui n’en garde que le jour, sans votre adresse, pendant 25 \
         mois, pour comparer les ordinateurs et les encodeurs.",
    ),
    (
        Key::PrivacyStatisticsNotSaved,
        "Votre réponse sur les statistiques n’a pas pu être enregistrée. {reason}",
    ),
    (Key::PrivacyLevel, "Que mesurer"),
    (Key::PrivacyLevelStandard, "Standard"),
    (Key::PrivacyLevelAdvanced, "Avancé"),
    (Key::PrivacyLevelDiagnostic, "Diagnostic"),
    (Key::PrivacyLevelStandardHelp, "Un résumé par enregistrement ou live."),
    (Key::PrivacyLevelAdvancedHelp, "Le même résumé, avec les moyennes de chaque minute."),
    (Key::PrivacyLevelDiagnosticHelp, "Mesure chaque seconde pour trouver un problème. Revient à Standard après 24 heures."),
    (Key::PrivacySummaryShow, "Voir le dernier résumé"),
    (Key::PrivacySummaryHide, "Masquer le résumé"),
    (Key::PrivacySummaryCopy, "Copier le résumé"),
    (Key::PrivacySummaryFields, "Que veut dire chaque champ"),
    (Key::PrivacySummaryNone, "Pas encore de résumé. Il s’en écrit un après un enregistrement ou un live de plus de 30 secondes."),
    (Key::PrivacyUsage, "Statistiques d’utilisation"),
    (Key::PrivacyUsageConsent, "Envoyer les statistiques d’utilisation"),
    (Key::PrivacyUsageHelp, "Désactivé sauf si vous l’activez. Open Record compte sur cet ordinateur combien de fois il démarre, enregistre, diffuse et garde un clip, pendant combien de temps, et s’il s’est bien fermé. Les totaux partent une fois par semaine, avec votre langue et votre thème, vos versions d’Open Record et de Windows, et rien qui dise qui vous êtes. Désactiver efface ce qui a été compté."),
    (Key::PrivacyFirstStart, "Rien n’est envoyé à votre sujet"),
    (Key::PrivacyFirstStartHelp, "Open Record n’envoie ni rapport ni statistique sans votre accord. Vous pouvez choisir dans Paramètres > Confidentialité."),
];

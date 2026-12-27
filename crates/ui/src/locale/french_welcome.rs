//! The French table of the first steps (ADR-0373).

use super::Key;

/// The keys of the first steps with their text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::WelcomeName, "Premiers pas"),
    (Key::WelcomeStepTheme, "Thème"),
    (Key::WelcomeStepTour, "Visite"),
    (Key::WelcomeStepChannels, "Chaînes"),
    (Key::WelcomeTheme, "Choisissez votre thème"),
    (Key::WelcomeThemeHelp, "Il change tout de suite. Le verre, sa lumière et son flou se règlent dans Paramètres, page Apparence."),
    (Key::WelcomeDark, "Sombre"),
    (Key::WelcomeLight, "Clair"),
    (Key::WelcomePlace, "{at} sur {count}"),
    (Key::WelcomeScenes, "Composez une scène"),
    (Key::WelcomeScenesHelp, "Une scène est ce que l’on verra. Dans Sources, appuyez sur Ajouter pour y mettre un jeu, un écran, une webcam ou une image."),
    (Key::WelcomeSound, "Vérifiez votre son"),
    (Key::WelcomeSoundHelp, "Chaque son a sa tranche dans la table de mixage. Parlez\u{a0}: le niveau de votre micro doit bouger. Sinon, ouvrez Périphériques au même endroit."),
    (Key::WelcomeRecord, "Enregistrez, ou gardez un clip"),
    (Key::WelcomeRecordHelp, "Enregistrer garde tout sur cet ordinateur. Avec les clips, à activer dans Paramètres, une touche garde ce qui vient de se passer."),
    (Key::WelcomeLive, "Lancez le direct partout"),
    (Key::WelcomeLiveHelp, "Activez les chaînes voulues, puis appuyez sur Lancer le direct. Toutes reçoivent la diffusion en même temps."),
    (Key::WelcomeChannels, "Ajoutez vos chaînes"),
    (Key::WelcomeChannelsHelp, "Connectez-vous et la chaîne est prête, ou collez sa clé de stream. Vos clés restent sur cet ordinateur."),
    (Key::WelcomeKeysHelp, "Collez la clé de stream que donne chaque plateforme. Vos clés restent sur cet ordinateur."),
    (Key::WelcomeSentAlways, "Les versions alpha et bêta envoient toujours les plantages et des statistiques d’utilisation. Jamais vos vidéos, vos clés ni votre nom."),
    (Key::WelcomeSentDefault, "Open Record envoie les plantages et des statistiques d’utilisation, jamais vos vidéos, vos clés ni votre nom. Désactivable dans Paramètres > Confidentialité."),
    (Key::WelcomeSentMore, "Ce qui est envoyé"),
    (Key::WelcomeSkip, "Passer"),
    (Key::WelcomePassTour, "Passer la visite"),
    (Key::WelcomeBack, "Retour"),
    (Key::WelcomeNext, "Continuer"),
    (Key::WelcomeFinish, "Ouvrir le studio"),
    (Key::WelcomeAgain, "Les revoir"),
    (Key::WelcomeAgainHelp, "Le thème, une courte visite du studio et vos chaînes."),
];

//! The English table of the first steps (ADR-0373).

use super::Key;

/// The keys of the first steps with their text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::WelcomeName, "First steps"),
    (Key::WelcomeStepTheme, "Theme"),
    (Key::WelcomeStepTour, "Tour"),
    (Key::WelcomeStepChannels, "Channels"),
    (Key::WelcomeTheme, "Pick your theme"),
    (Key::WelcomeThemeHelp, "It changes at once. The glass, its light and its blur are in Settings, on the Appearance page."),
    (Key::WelcomeDark, "Dark"),
    (Key::WelcomeLight, "Light"),
    (Key::WelcomePlace, "{at} of {count}"),
    (Key::WelcomeScenes, "Build a scene"),
    (Key::WelcomeScenesHelp, "A scene is what people see. Press Add under Sources to put a game, a screen, a webcam or an image in it."),
    (Key::WelcomeSound, "Check your sound"),
    (Key::WelcomeSoundHelp, "Each sound has a strip in the mixer. Speak: the level of your microphone must move. If it does not, open Devices there."),
    (Key::WelcomeRecord, "Record, or keep a clip"),
    (Key::WelcomeRecordHelp, "Record keeps everything on this computer. With clips on, in Settings, one key keeps what just happened."),
    (Key::WelcomeLive, "Go live everywhere"),
    (Key::WelcomeLiveHelp, "Switch on the channels you want, then press Go Live. They all get the stream at the same time."),
    (Key::WelcomeChannels, "Add your channels"),
    (Key::WelcomeChannelsHelp, "Sign in and the channel is ready, or paste its stream key. Your keys stay on this computer."),
    (Key::WelcomeKeysHelp, "Paste the stream key each platform gives you. Your keys stay on this computer."),
    (Key::WelcomeSentAlways, "Alpha and beta versions always send crash reports and usage statistics. Never your videos, your keys or your name."),
    (Key::WelcomeSentDefault, "Open Record sends crash reports and usage statistics, never your videos, your keys or your name. Settings > Privacy turns them off."),
    (Key::WelcomeSentMore, "What is sent"),
    (Key::WelcomeSkip, "Skip"),
    (Key::WelcomePassTour, "Skip the tour"),
    (Key::WelcomeBack, "Back"),
    (Key::WelcomeNext, "Continue"),
    (Key::WelcomeFinish, "Open the studio"),
    (Key::WelcomeAgain, "Show them again"),
    (Key::WelcomeAgainHelp, "The theme, a short tour of the studio and your channels."),
];

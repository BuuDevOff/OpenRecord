//! Which game is played (`TASK.md` 18.3, ADR-0389): from the program in
//! full screen, a guess the user can correct.
//!
//! [`GameWatch::look`], once a second while clips are kept ready, asks which
//! program fills a display. One never seen is remembered in the
//! [`ClipBook`], with a guess: a game, unless it is one of the programs
//! known to be something else ([`NOT_GAMES`]), named after its file. What
//! the user corrects in Settings is never guessed again.
//!
//! Everything stays on the computer. The program's name reaches the screen
//! and the names of the clips, never the logs.

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use tracing::warn;

use crate::ports::clip_book::{ClipBook, KnownProgram, MAX_NAME};
use crate::ports::front_program::{FrontProgram, FrontPrograms};

/// Programs often seen in full screen that are no games, without their
/// extension, in lower case and in order.
const NOT_GAMES: [&str; 60] = [
    "acrobat",
    "acrord32",
    "applicationframehost",
    "arc",
    "brave",
    "chrome",
    "chromium",
    "code",
    "devenv",
    "discord",
    "dwm",
    "epicgameslauncher",
    "explorer",
    "firefox",
    "foxitpdfreader",
    "gamebar",
    "iexplore",
    "kodi",
    "librewolf",
    "lockapp",
    "logonui",
    "microsoft.media.player",
    "microsoft.photos",
    "mpc-be64",
    "mpc-hc",
    "mpc-hc64",
    "mpv",
    "ms-teams",
    "msedge",
    "msedgewebview2",
    "mstsc",
    "netflix",
    "obs64",
    "opera",
    "photos",
    "playnite.fullscreenapp",
    "plex",
    "potplayermini64",
    "powerpnt",
    "screenclippinghost",
    "searchhost",
    "shellexperiencehost",
    "slack",
    "snippingtool",
    "soffice.bin",
    "spotify",
    "startmenuexperiencehost",
    "steam",
    "steamwebhelper",
    "teams",
    "textinputhost",
    "video.ui",
    "virtualboxvm",
    "vivaldi",
    "vlc",
    "vmconnect",
    "vmware",
    "windowsterminal",
    "wmplayer",
    "zoom",
];

/// Games whose program says little of their name, in lower case and in
/// order.
const NAMES: [(&str, &str); 19] = [
    ("bg3", "Baldur's Gate 3"),
    ("bg3_dx11", "Baldur's Gate 3"),
    ("cod", "Call of Duty"),
    ("cs2", "Counter-Strike 2"),
    ("destiny2", "Destiny 2"),
    ("dota2", "Dota 2"),
    ("eldenring", "Elden Ring"),
    ("fortniteclient-win64-shipping", "Fortnite"),
    ("gta5", "Grand Theft Auto V"),
    ("helldivers2", "Helldivers 2"),
    ("javaw", "Minecraft"),
    ("minecraft.windows", "Minecraft"),
    ("r5apex", "Apex Legends"),
    ("r5apex_dx12", "Apex Legends"),
    ("rainbowsix", "Rainbow Six Siege"),
    ("robloxplayerbeta", "Roblox"),
    ("rocketleague", "Rocket League"),
    ("tslgame", "PUBG"),
    ("valorant-win64-shipping", "VALORANT"),
];

/// What the ends of programs' names say of how they were built, not of the
/// game.
const BUILDS: [&str; 10] = [
    "-win64-shipping",
    "-wingdk-shipping",
    "-win32-shipping",
    "_dx11",
    "_dx12",
    "_vulkan",
    "_x64",
    "-x64",
    ".x64",
    "_win64",
];

/// `program` without its extension.
fn stem(program: &str) -> &str {
    program
        .rsplit_once('.')
        .filter(|(stem, _)| !stem.is_empty())
        .map_or(program, |(stem, _)| stem)
}

/// What is thought of `program`, never seen before: whether it is a game,
/// and its name.
#[must_use]
pub fn guess(program: &str) -> KnownProgram {
    let stem = stem(program);
    let low = stem.to_lowercase();
    let saver = program.to_lowercase().ends_with(".scr");
    let name = NAMES
        .binary_search_by_key(&low.as_str(), |(program, _)| program)
        .map_or_else(|_| words(stem), |at| NAMES[at].1.to_owned());
    KnownProgram {
        program: program.to_owned(),
        name,
        game: !saver && NOT_GAMES.binary_search(&low.as_str()).is_err(),
        corrected: false,
    }
}

/// `stem` as a name: without how it was built, its underscores as spaces.
fn words(stem: &str) -> String {
    let mut kept = stem;
    // Lower case of ASCII ends only: the lengths stay the same.
    while let Some(end) = BUILDS.iter().find(|end| {
        kept.len() > end.len()
            && kept.is_char_boundary(kept.len() - end.len())
            && kept[kept.len() - end.len()..].eq_ignore_ascii_case(end)
    }) {
        kept = &kept[..kept.len() - end.len()];
    }
    let mut name: String = kept.replace('_', " ").chars().take(MAX_NAME).collect();
    if let Some(first) = name.chars().next().filter(char::is_ascii_lowercase) {
        name.replace_range(..1, &first.to_ascii_uppercase().to_string());
    }
    name.trim().to_owned()
}

/// `name` as part of a file's name and as a folder's: without what a file
/// system refuses. `None` when nothing is left.
#[must_use]
pub fn file_words(name: &str) -> Option<String> {
    let kept: String = name
        .chars()
        .map(|each| if each.is_control() { ' ' } else { each })
        .filter(|each| !matches!(each, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'))
        .collect();
    let kept = kept.split_whitespace().collect::<Vec<_>>().join(" ");
    let kept: String = kept.chars().take(MAX_NAME).collect();
    let kept = kept.trim_end_matches(['.', ' ']);
    if kept.is_empty() {
        return None;
    }
    // Names Windows keeps for devices, whatever follows their first dot.
    let device = kept.split('.').next().unwrap_or(kept).trim_end();
    let numbered = |prefix: &str| {
        device.len() == 4
            && device
                .get(..3)
                .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
            && device.ends_with(|last: char| last.is_ascii_digit())
    };
    let reserved = ["con", "prn", "aux", "nul"]
        .iter()
        .any(|name| device.eq_ignore_ascii_case(name))
        || numbered("com")
        || numbered("lpt");
    Some(if reserved {
        format!("{kept} game")
    } else {
        kept.to_owned()
    })
}

/// The last game seen.
#[derive(Default)]
struct Seen {
    /// The game, while its window is open.
    playing: Option<FrontProgram>,
    /// The last one in front, by its program, and when.
    last: Option<(String, Instant)>,
    /// The game the user wants no clips of, until it closes.
    skipped: Option<FrontProgram>,
}

/// Follows the game that is played.
pub struct GameWatch {
    front: Arc<dyn FrontPrograms>,
    book: Arc<dyn ClipBook>,
    seen: Mutex<Seen>,
}

impl fmt::Debug for GameWatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GameWatch").finish_non_exhaustive()
    }
}

impl GameWatch {
    /// Follow the programs `front` tells, known by `book`. Asks nothing
    /// before the first look.
    #[must_use]
    pub fn new(front: Arc<dyn FrontPrograms>, book: Arc<dyn ClipBook>) -> Self {
        Self {
            front,
            book,
            seen: Mutex::default(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Seen> {
        self.seen.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What is known of `program`.
    fn known(&self, program: &str) -> Option<KnownProgram> {
        self.book
            .programs()
            .into_iter()
            .find(|known| known.program.eq_ignore_ascii_case(program))
    }

    /// What is known of `program`, remembered with a guess the first time.
    fn meet(&self, program: &str) -> KnownProgram {
        self.known(program).unwrap_or_else(|| {
            let guessed = guess(program);
            if let Err(error) = self.book.remember(guessed.clone()) {
                warn!(%error, "a program seen in full screen could not be remembered");
            }
            guessed
        })
    }

    /// Look at what is in front now.
    pub fn look(&self) {
        let front = self
            .front
            .front()
            .filter(|front| self.meet(&front.program).game);
        let mut seen = self.lock();
        if seen
            .skipped
            .as_ref()
            .is_some_and(|game| !self.front.is_open(game))
        {
            seen.skipped = None;
        }
        if let Some(game) = front {
            seen.last = Some((game.program.clone(), Instant::now()));
            seen.playing = Some(game);
            return;
        }
        // Left for the desktop, closed, or no game after all.
        let over = seen.playing.as_ref().is_some_and(|game| {
            !self.front.is_open(game) || !self.known(&game.program).is_some_and(|known| known.game)
        });
        if over {
            seen.playing = None;
        }
    }

    /// Whether a game is open, as last looked at, that the user did not
    /// [skip](Self::skip).
    #[must_use]
    pub fn is_playing(&self) -> bool {
        let seen = self.lock();
        seen.playing.is_some() && seen.playing != seen.skipped
    }

    /// Keep no clips of the game that is open by itself, until it closes.
    pub fn skip(&self) {
        let mut seen = self.lock();
        let playing = seen.playing.clone();
        seen.skipped = playing;
    }

    /// The name of the game a clip of the last `back` shows: the one in
    /// front now, else the last one seen in front meanwhile.
    #[must_use]
    pub fn game_within(&self, back: Duration) -> Option<String> {
        self.look();
        let program = self
            .lock()
            .last
            .as_ref()
            .filter(|(_, at)| at.elapsed() <= back)
            .map(|(program, _)| program.clone())?;
        self.known(&program)
            .filter(|known| known.game)
            .map(|known| known.name)
    }
}

#[cfg(test)]
#[path = "clip_games_tests.rs"]
mod tests;

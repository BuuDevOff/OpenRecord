# ADR-0389: Games, favourites and the space of clips

- **Status:** Proposed
- **Date:** 2026-12-28
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 18.3a, 18.3b, 18.3c, 18.4a and 18.4d; ADR-0132 (no
  code in a game's process), ADR-0228 (the recycle bin), ADR-0322 (the
  library's index), ADR-0354 (the Library tab), ADR-0364 (clips).
- **Code:** `ports/clip_book.rs`, `ports/front_program.rs`,
  `services/clip_games.rs`, `services/clip_space.rs` and
  `services/clip_keeper.rs` in `crates/application`;
  `crates/storage/src/clip_book.rs`;
  `crates/capture/src/windows/front_program.rs`;
  `apps/desktop/src/clip_shelf.rs`.

## Context

Clips pile up quickly, and a player looks for one by its game. Nothing said
which game a clip was of, no clip could be protected, and nothing kept them
from filling a disk. Some players also want clips only while they play.

What fills the screen is private. A window title can hold a name or a
message, and a path the name of the user.

## Decision

1. **The game is a program.** The front-most window that fills a display, the
   one the game source shows, is told by the file name of its program. The
   title and the folder are not part of the answer of the port, and the name
   goes into no log.
2. **A guess the user corrects.** A program never seen is taken for a game,
   unless it is in a short list of browsers, players and launchers, and named
   after its file. A few games whose program says little have their name in a
   table. The user renames a program, says it is no game, or has it forgotten;
   what they corrected is not guessed again. At most 200 programs are kept.
3. **Asked for only.** The program in front is looked at once a second while
   clips run or may start with a game, and when a clip is saved. Otherwise
   nothing looks.
4. **The name of the file says the game:** `Replay <date> <time>[-N] <game>`.
   The number comes before the game, which may end in one. The Library reads
   the game back from there, so a copied or restored folder keeps it. A
   folder per game is a choice, off at first; a folder that cannot be made
   costs no clip.
5. **Clips that start with a game** are off at first. They stop when the
   window of the game closes, not when it is left for the desktop. The switch
   in Production shows them as on, and turning it off holds until that game
   closes: a switch that says off never captures.
6. **A clip book**, `clips.json` in the data directory, keeps the programs,
   the favourites, and the size and date of each clip saved. It is not in a
   settings archive. When it cannot be written, a mark is refused and said.
7. **A space limit**, off at first, applied as a clip is saved. Only clips the
   book knows and whose size is still the one saved can go, oldest first, to
   the recycle bin. Favourites neither go nor count. The clip just saved
   stays. Nothing goes before a warning, given from nine tenths of the limit
   by an earlier save, and given again for a new limit or once room was made.
   Without a recycle bin the limit is not offered.

## Alternatives considered

- **The window's title as the name:** often better, but it can hold a player's
  name or a server's, and it changes during a game.
- **A downloaded list of games:** a request that says what the user runs, or a
  file to keep up to date.
- **The game in the library's index:** lost with the index, and with a copy.
- **A limit on every clip of the folder:** it would remove files saved before
  the user knew of a limit, or put there by hand.
- **Deleting for good:** frees the disk at once, but a clip cannot be made
  again.

## Consequences

- The preferences go to version 35: three fields in `clips`.
- The recycle bin still takes disk space until the user empties it. The
  setting says so.
- A clip renamed outside Open Record loses its mark, and is never removed.
- A player in a window with a title bar is not seen: clips carry no game then.
- Known on Windows only. Elsewhere there is no game in a name and the parts
  about games are not shown.
- Not tried with a real game, nor with an elevated one, whose program Windows
  may not name.

## Compliance and license notes

No dependency. The names of games in the table are used to name the user's
own files.

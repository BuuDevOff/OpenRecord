# ADR-0363: Ask to update at startup

- **Status:** Accepted
- **Date:** 2026-12-25
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 11.7f and 14.8b; ADR-0036 (the update check, the
  download and the installer), ADR-0035 (releases).
- **Code:** `crates/ui/src/views/update_question.rs`,
  `crates/ui/src/views/update.rs`.
- **Supersedes / superseded by:** changes how ADR-0036 tells the user of an
  update found at startup; the rest of it stands.

## Context

ADR-0036 told of a newer version in a notice above the tab, which is easy
to miss. The owner asked that Open Record propose the latest release when
it starts: Yes installs it and opens the new program, No keeps the version
that is running.

## Decision

- An update found by the check at startup opens a dialog over the tab with
  What's new, No and Yes. Yes does what the notice's Update button does:
  download, SHA-256 check, installer, and the new program opened by it. The
  notice then says how it goes, or why it failed.
- No, or Escape, closes it. Nothing more is said until the next start,
  which asks again. Settings > Updates still offers the update.
- The dialog opens with the focus on itself, not on Yes: a key pressed as
  the window opens installs nothing. A press beside it answers nothing.
- The notice is kept where a dialog would be in the way: when a recording
  or a stream already runs as the check ends, and for Check now. It also
  says that the last update ended without installing, so a failing update
  is not asked about in a loop.
- A copy the setup did not install cannot be replaced by it (ADR-0036):
  the dialog says so, and Yes opens the release page.
- The switch of the check at startup turns the question off with it.

## Consequences

- An update is one press away, and nothing is ever installed without it.
- Version 0.1.0-alpha.1 has the notice only: the question first appears
  in 0.1.0-alpha.2, for the version after it.
- The release workflow now runs the installer with the app's own arguments
  over an older version and checks that the new program is opened. The
  press on Yes itself is tested with a fake installer.

## Alternatives considered

- **Install without asking:** the owner wants the choice, and an update
  closes the program.
- **"Skip this version":** not asked for; can be added if the question at
  every start annoys.

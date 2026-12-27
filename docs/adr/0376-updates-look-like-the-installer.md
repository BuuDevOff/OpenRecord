# ADR-0376: Updates look like the installer

- **Status:** Proposed
- **Date:** 2026-12-27
- **Authors:** BuuDevOff
- **Related:** ADR-0036 (updates), ADR-0363 (the question at startup),
  ADR-0371 (the installer), ADR-0373 (first steps), ADR-0370 (signing in).
- **Code:** `crates/ui/src/views/update_question.rs`,
  `crates/ui/src/views/update.rs`, `crates/ui/src/views/setup.rs`,
  `crates/ui/src/components/progress.rs`, `crates/updates/src/installer.rs`,
  `crates/updates/src/oauth/pages.rs`.
- **Supersedes / superseded by:** changes how ADR-0363 shows the update after
  Yes; the rest of it stands.

## Context

After Yes, only a line above the tab said that a download was running, not how
far it was. The installer then opened a small window that looked like none of
the others. The owner asked for updates in the look of the installer.

## Decision

- **One dialog from the question to the end of the download.** It has the
  studio in small on its left, as the installer has, when the window is at
  least 760 px wide. The question names both versions.
- **A real percentage.** The download tells the bytes received and the size the
  server gives. Without a size a light sweeps the bar: no number is made up.
- **It can be put aside.** Hide, or Escape, leaves the download running, and the
  notice above the tab follows it with the same bar.
- **A failure is said in the dialog**, with Try again and Close. An update that a
  recording or a stream refuses is said in the notice, never over the tab.
- **The installer's update window is the installer's own window**, at the step
  after the download. It still asks nothing and closes by itself. Its arguments
  and exit codes are the same.
- **What is sent is told once in the installer and once in the app's settings.**
  The first steps keep their sentence, for those who updated and never saw the
  installer's terms, without a button.
- **The page the browser shows after a sign-in has the look of the website.** It
  is one file that loads nothing, and its words are fixed. The browser's language
  only chooses between French and English. Its content policy allows its own
  styles and nothing else.

## Consequences

- An update takes the same path as before; only what is shown changed.
- The first update that shows this dialog is the one after 0.1.0-alpha.3.

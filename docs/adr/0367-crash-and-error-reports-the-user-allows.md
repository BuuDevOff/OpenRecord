# ADR-0367: Crash and error reports the user allows

- **Status:** Accepted
- **Date:** 2026-12-26
- **Authors:** BuuDevOff
- **Related:** `TASK.md` sections 11 and 13; ADR-0265 (crash logs in the
  app), ADR-0036 (the HTTPS client).
- **Code:** `apps/desktop/src/reports.rs`,
  `crates/application/src/ports/fault_reports.rs`,
  `crates/telemetry/src/recent_log.rs`,
  `crates/updates/src/fault_reports.rs`.
- **Supersedes / superseded by:** the part of ADR-0219 that says no endpoint
  exists and nothing is sent. The rest of it stands.

## Context

A crash on a tester's computer is known only if they write about it. ADR-0219
put the consent in place and left the sending for a record of its own. The
owner now has a server that takes such reports, and asked for the app to
send them.

## Decision

1. **Off by default.** Settings > Privacy has "Send crash and error
   reports". Nothing connects to the server while it is off, and turning it
   off stops the next report.
2. **An old yes does not count.** The consent of ADR-0219 was given to a
   text that said nothing is sent. `on` in `telemetry-consent.txt` is now
   read as off; the new answer is written `reports`.
3. **Only what comes after.** Turning it on writes the moment in
   `reports-sent.txt`. A crash log older than that is never sent.
4. **What a report holds:** crash or error; the version of Open Record;
   Windows 10, 11 or other; the part of the app; the message; the backtrace
   of a crash, or the module of an error; the last lines of the log. The
   texts go through the redaction of the crash logs first. No identifier of
   the user, the computer or the run.
5. **When:** crash logs at the next start, errors as they are logged. The
   same error once a run, twenty at most.
6. **Where:** `https://api.openrecord.studio/telemetry`, HTTPS only, no
   redirect followed, no cookie. The server cleans the texts again and
   keeps them 90 days without the address they came from.
7. **Never in a development build.** A report that cannot be sent is not
   logged as an error, since that would be another report.

## Consequences

- The project learns of crashes nobody writes about.
- The redaction does not catch a name written as plain words, nor the names
  the user typed and the log holds, such as an audio input's. The setting is
  off by default for this reason too.
- The server sees the network address of the connection, as any server does.
- Usage counts (starts, recordings) are still not sent. They would need
  words of their own on the Privacy page.

## Alternatives considered

- **Ask at the first crash:** more reports, and one more question at a bad
  moment. Can be added later.
- **Send crashes only:** a failed stream or encoder rarely crashes the app.
- **A hosted crash service:** a third party would hold the users' texts.

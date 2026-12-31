# ADR-0470: Every end of a run leaves a trace

- **Status:** Proposed
- **Date:** 2026-12-31
- **Authors:** BuuDevOff
- **Related:** ADR-0219 and ADR-0265 (crash logs, safe mode), ADR-0367 (the
  reports the user allows), ADR-0377 and ADR-0380 (the consents), ADR-0417
  (only errors are reported), ADR-0344 (the files Open Record wrote for
  itself).
- **Code:** `crates/application/src/services/breadcrumbs.rs`,
  `crates/telemetry/src/{native_crash,run_file,last_runs,hang_watch}.rs`,
  `crates/telemetry/src/native_crash/{windows,unix}.rs`,
  `crates/telemetry/src/last_runs/event_log.rs`,
  `apps/desktop/src/lifecycle/run_trace.rs`, `apps/desktop/src/reports.rs`,
  `crates/ui/src/native/pulse.rs`.
- **Tests:** `crates/telemetry/tests/native_crash.rs`, the tests of the
  modules above, `apps/desktop/src/reports_tests.rs`.
- **Supersedes / superseded by:** none.

## Context

A user of the beta added the sound of an application. Open Record ended
with a heap corruption (0xC0000374), ended again at each start, then
started in safe mode. Nothing reached the project.

Crash logs were written by the Rust panic hook only (ADR-0219). A panic is
one way to end among many. An exception of Windows, a fatal signal, a
fail fast, a kill, a power cut and a hang wrote nothing. The reports were
also started last, after the saved sources were opened: a run that ended
there never sent the crash log of the run before.

## Decision

1. **Breadcrumbs.** The program says what it does at coarse steps:
   starting, opening saved sources, ready, adding a source, adding an audio
   input, opening an encoder, starting a recording, starting a stream,
   exiting. A breadcrumb is a step and a kind, both from fixed lists in the
   code (`adding-audio-input application-sound`). It never holds a name, a
   title or a path. The last one is kept in one atomic, which a handler may
   read in any state of the process, with the time it was left. A
   breadcrumb says what began last, not what goes on: every trace says how
   many seconds before the end it began, and a crash more than 60 s after
   it is not counted in that step's part of the app. The module is in the application
   layer, as the services leave them; it is a note for diagnosis, like a
   log line, and changes no behaviour.
2. **Native crashes.** A handler writes a crash log in the folder and the
   layout of the panic logs, with `kind: native`.
   - Windows: the filter of unhandled exceptions, and a vectored handler
     for the heap corruption alone, which Windows does not give to the
     filter. The vectored handler sees every exception of the process,
     handled or not, so it takes that one code and nothing else. The
     thread that crashed writes nothing: it may have no stack left or hold
     the lock of the heap. It hands the exception to a thread that waits
     for this since the start, waits five seconds at most, and returns what
     Windows would have got: the process ends with the same code and
     Windows writes its own record.
   - Linux and macOS: `sigaction` for SIGSEGV, SIGBUS, SIGILL, SIGFPE and
     SIGABRT, on the alternate stack. Then the handler that was there
     before is put back and the signal comes again.
   - The log holds the exception's code and name or the signal, the file
     name and offset of the faulting module (never a path), the thread's
     name, the version, the system and the breadcrumb. On Windows x86-64 it
     also holds the callers, 32 frames at most, walked with the tables the
     system keeps for its own exceptions.
   - Everything is prepared while the process is sound: the path with room
     for the time, the first lines, the list of loaded modules (read again
     by the watch after a new breadcrumb). The handler formats into a
     buffer of its own and calls the system to write: no allocation, no
     lock of ours. What needs the loader or the heap (a module the list
     does not have, the thread's name on Windows) comes last, after the
     file was written whole without it.
   - The telemetry crate allowed no `unsafe`. It now denies it everywhere
     except in these handlers and in the reading of the event log.
3. **Runs that end without closing.** A run that the reports are allowed
   for at its start writes `runs/run-<start>-<pid>.txt`: version, start,
   process number, breadcrumb and when it began, last sign of life (every
   30 seconds). Who did not allow the reports gets no run file and no log
   on the disk. The breadcrumb is rewritten in place, one small
   write a step. Beside it `run-<start>-<pid>.log` holds the last lines of
   the log, redacted as they were logged, 96 KiB at most. Both are
   removed when the application quits in order: the interface says so
   before the process ends, since Windows at the end of a session, and
   macOS at any quit, do not come back to `main`. The next start finds what is left:
   - a run whose process wrote a crash log is known; its native crash log
     gets the lines of the log, which the handler did not copy;
   - a run without one becomes a crash log with `kind: unclosed`: "the run
     ended without closing", what it was doing, how long after its start
     it last gave a sign of life, and the lines of its log.
   On Windows, and only while the reports are allowed, the start also
   reads this program's own "Application Error" (1000) and "Application
   Hang" (1002) records of that process in the Application log, which any
   user may read. It keeps the exception's code, the faulting module's file
   name and the offset. A record is taken only when the program's file
   name and the process number are ours; nothing of another program is
   kept.
4. **Hangs.** The interface calls a function from a timer of its own
   thread once a second: one atomic add. A thread looks once a second. When
   the count did not move for 10 s, and for 60 s, it logs an error, "the
   interface did not answer for N s", with the breadcrumb, once a run for
   each length. It ends nothing. A look that comes five seconds late (the
   computer slept) tells nothing, nor does a closed window. The same thread
   writes the sign of life and reads the modules again.
5. **Safe mode.** A safe start is reported, with its reason: asked for, or
   N starts that did not finish.
6. **What is sent.** Nothing new is asked: all of it is within the consent
   of ADR-0367, checked before each report, and limited to what happened
   after the yes. The crash logs of 2 and 3 are sent as `crash`, the hang
   and the safe start as `error`, with the fields the server has today.
   The crash log of a native crash is written whatever the consent, as
   the one of a panic always was (ADR-0219), and stays on the computer.
   The run file and the log beside it are written only while the reports
   are allowed, and the record of Windows is read only then.
7. **The reports start first.** They start before the saved sources are
   opened. When a run before this one ended without closing, the start
   waits up to three seconds for the crash logs to leave: the next step may
   be the one that ends the program again.

## What the admin of the site can tell apart

All through today's fields:

| End | `event` | `part` | `message` starts with |
|---|---|---|---|
| Panic | `crash` | by the backtrace, else by the breadcrumb | the panic's words |
| Native crash | `crash` | by the breadcrumb | `native crash: ` |
| Run ended without closing | `crash` | by the breadcrumb | `the run ended without closing: ` |
| Hang | `error` | `interface` | `the interface did not answer for ` |
| Safe start | `error` | `other` | `started in safe mode: ` |

The trace of a crash ends with the line `doing: <step>, begun N s before`.
A field `cause` (`panic`, `native`, `unclosed`, `hang`, `safe-mode`) and a
field `doing` would let the server count without reading messages. The
offsets are those of the release's files: its symbols must be kept to name
the functions.

## Limits

- A fail fast calls no handler on Windows: `abort`, a failed allocation of
  Rust, a check of the C runtime, a stack buffer overrun. So do a kill and a
  power cut. They are told of by the run file, and by the record of Windows
  when there is one.
- A run ended by the task manager is told of the same way: the report
  cannot say that the user did it. So is a session that ends on Linux,
  where the process gets a signal and no question. On Windows the end of
  a session closes the run when the system leaves it the time to.
- A run whose reports were allowed after its start has no run file: its
  end without closing is not told of.
- The record of Windows is read once, at the next start. A start that
  comes before Windows wrote it gets the run file's facts alone.
- A stack overflow on a thread that neither the standard library nor
  `main` started may leave the handler no stack. The run file tells of it.
- The lines of the log are not flushed one by one: a power cut may lose the
  last ones.
- Linux and macOS name the faulting address only, not the callers. On
  macOS nothing was run: the code is compiled and checked for that system,
  not tested.
- A hang is seen by a timer of the interface's thread, and was tested
  with a clock of the tests, never against the real loop of the window.
  A file dialog of the system or a title bar held down may stop the
  timers and be told of as a hang; this is to check on a real run.
- A report that the server was never reached for waits for the next start,
  as before.

## Alternatives

- **Minidumps** (`MiniDumpWriteDump`, Crashpad, a second process): the full
  picture, and megabytes that hold the user's memory. The reports promise
  no content of the user's.
- **Symbols resolved in the handler** (`dbghelp`): allocates and locks in a
  broken process.
- **The run file alone**: enough to count ends, not to find the fault. The
  incident needed the module and the callers.
- **Killing a hung run**: a recording or a stream may still run behind a
  frozen window.

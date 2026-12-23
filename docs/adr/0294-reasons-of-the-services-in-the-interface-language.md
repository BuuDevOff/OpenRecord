# ADR-0294: The reasons of the services in the language of the interface

- **Status:** accepted (2026-12-23, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** ADR-0118 (the localization catalog), ADR-0158 (text made
  off the draw path), ADR-0207 (coverage by default), ADR-0249 (the kept
  language), ADR-0160 (shortcuts the user may change); `TASK.md` 3.5.
- **Code:** `crates/application/src/error_cause.rs` (`ErrorCause`),
  `crates/ui/src/locale/service.rs`, `locale/reason.rs` (`Reason`),
  `locale/sentence.rs` (`Sentence`), `locale/key_names.rs`,
  `locale/catalog.rs` (`fill`), the tables of the areas added with it.

## Context

Two things kept a French interface partly English. Some views wrote their
words in place, which the coverage test listed as not covered. And many
ports carry why something failed, or what a build lacks, as an English
sentence (`RecorderStatus::Unavailable { reason }`, the preview's
problems, a source's status), or as an error whose `Display` the views put
after their own words: "Impossible d'enregistrer la langue : cannot access
preferences.json".

The log needs the English and its detail. The interface needs words it can
look up. Several of those ports are frozen, so their `String` stays.

A sentence kept by a view was also made once, in the language of that
moment, and stayed in it after a change of language.

## Decision

1. Every view speaks through the catalog. `NOT_COVERED` holds only files
   whose text is never drawn, or whose English the catalog translates where
   it is shown; a test refuses a file listed for being in English.
2. A failed read or save (`ApplicationError`) has a cause with a stable
   identifier, `ErrorCause`, given by `ApplicationError::cause`. An
   adapter's failure is text, so the cause is read from the number the
   system writes ("os error 5", the same in every language of the system)
   and from the fixed words of our adapters. A text not known is `other`,
   never a wrong cause. The interface maps each cause to a key
   `reason.<identifier>`. The same cause is read from the text of an
   `ApplicationError` a port carries (`ErrorCause::of_failure`), so such a
   failure never stands in English inside a French sentence, `other`
   included.
3. An error with variants is mapped by its variant where the interface
   adds something to it (destinations, stream profiles, the settings
   archive, shortcuts, refused scene edits).
4. The other sentences of the services are keys `service.*`, whose English
   text is the service's own sentence, with a slot where it writes a name
   or a number. `locale/service.rs` finds the key a sentence was made from
   and fills the translation with the same values, which are translated in
   turn when they are sentences themselves. A sentence it does not have
   stays in English. A test reads the sources of the crates that make them
   and fails on a sentence without a French one, constant or formatted, and
   on a message of the errors a page repeats (`#[error("…")]`).
5. `fill` does this for the slots that hold what a service said (`error`,
   `reason`, `problem`, `cause`, `setup`, `issue`), so a view that already puts a
   reason in a slot needs nothing more.
6. A view keeps a `Sentence` or a `Reason`, not a `String`, and words it
   when it draws. `TextInput::named` takes keys and words its placeholder
   and its name again when the language changes.
7. Keys are named as keyboards of the language name them (`Ctrl+Maj+Z`,
   `Échap`, `Suppr`). `aria-keyshortcuts` keeps the names of the standard.

## Alternatives considered

- **An identifier in each port instead of the sentence.** Clearer, but it
  changes frozen ports and every adapter and test that builds one, for the
  same words on screen. A new port should give an enum.
- **Translating in the services.** The application would depend on the
  interface's language, and the log would be written in it.
- **Showing the English detail after a French sentence.** That is what the
  task reports as a defect.

## Consequences

- In French an adapter's failure is said by its cause and loses its
  detail; English shows the error's own words without the name of the
  layer they came through. The log has them only where the service writes
  them there, so the French of `other` does not send the user to it.
- A service that rewords a constant sentence must change the catalog too;
  the test says so. A file whose sentences the interface says by a variant
  is listed there with that reason.
- The names the app gives to what it creates (a scene, a source, a track)
  are the user's data and are not translated afterwards. A saved layout is
  named in the language of the moment.
- Notifications already posted stay in the language they were posted in:
  they tell what was said then.
- Not verified: a native speaker's review of the French, and the longest
  recovery diagnostics (a damaged fragment inside a file), which stay in
  English.

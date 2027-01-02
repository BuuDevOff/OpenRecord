# ADR-0490: A text chooses its own plural, and a language its numbers

- **Status:** proposed
- **Date:** 2027-01-02
- **Authors:** BuuDevOff
- **Related:** ADR-0118 (the catalog, its slots and its languages), ADR-0294
  (what the services say).
- **Code:** `crates/ui/src/locale/plural.rs` (`PluralRule`, `worded`),
  `crates/ui/src/locale/catalog.rs` (`fill`), `crates/ui/src/locale/mod.rs`
  (`Language::plural_rule`, `Language::decimal_mark`, `Language::number`).

## Context

The interface spoke two languages that count alike, or nearly: a sentence
with a number had a key for one thing and a key for several, chosen by the
view with `count == 1`, and many sentences had the plural only. Russian has
three forms (1 кадр, 2 кадра, 5 кадров, and 11 as 5), which no choice
between two keys can give. The decimals were the same: each view asked
whether the language was French to write a comma, and a third language fell
to the English point where the question was `== French`.

## Decision

1. A text of the catalog may hold a **plural group**,
   `{count:one|few|many}`: a slot of the same sentence, then the forms of the
   language. `fill` writes the form that goes with the value of the slot,
   before it fills the slots. The number stays a slot of its own.
2. How a language counts is one rule, `Language::plural_rule`: two forms
   with one for exactly 1; two with one below 2, as French; or three, as
   Russian. A view never chooses a form and needs no new key.
3. The pairs of keys that exist stay. The first is said for exactly one; the
   second, where a language needs it, holds a group.
4. The mark before the decimals is `Language::decimal_mark`, and a number
   that Rust wrote goes through `Language::number` (or `measured`, in the
   language of the moment). The gains, the effects and the filters, which
   kept a point in every language, go through it too.
5. Both are matches on `Language` without a default arm, so that a language
   added later does not build until it says how it counts.

## Consequences

- A text without a group is filled as before: looking for one reads the text
  once and copies nothing.
- A test refuses a group with a missing form, or whose slot the English
  sentence does not have.
- A group is read by `fill` alone: a text asked for with `text` must not hold
  one. Only sentences with a number do, and those are filled.
- French now writes "-6,0 dB" in the mixer, where it wrote "-6.0 dB".

## Alternatives considered

- **A key per form.** Russian would add a key to some hundred sentences, and
  each view would choose among three.
- **Fluent or ICU messages.** Both need a dependency and a parser at run time
  for what one short function does.

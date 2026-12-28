# Who owns what, and whether contributions need an agreement

The review `TASK.md` section 1 asks for before restrictive terms are
adopted: who holds the copyright, what in this repository belongs to
others, whether contributors should sign an agreement, and whether the
dependencies' licences allow the terms of `LICENSE` 0.2-DRAFT.

- **Decided by the owner on 2026-12-25:** `LICENSE` is the MIT License
  (ADR-0362); for one day it was the same text plus a ban on resale.
  Everyone who wrote a part
  owns that part and licenses it under the same terms; no CLA and no DCO.
  So the project cannot change the terms of someone else's part without
  their agreement. The copyright line names the account `BuuDevOff` and the
  contributors; no lawyer has read the licence. What follows was written
  before, about the draft 0.2, and explains the choices there were.
- **Not legal advice.** An analysis for the owner and for counsel. It
  changes no licence, and the owner signs what is decided at the end.
- **State:** 2026-12-22, `main` at `b757f0d5`.

## Copyright holder

- Every commit up to `b757f0d5` carries one author, the project owner
  `BuuDevOff` (`git shortlog -sne`: one entry), and GitHub lists one
  contributor. No pull request of anyone else was merged. So nobody else
  has contributed code, and no one else's consent is needed to choose or
  change the licence today.
- `LICENSE`, `NOTICE` and `AUTHORS` name that account as the holder.
  An account name is not a person: a licence is granted, and enforced, by
  a natural or legal person. `LICENSE` says the holder "will be
  confirmed". **Only the owner can state it**: their full legal name, or
  the company that holds the rights, with its country. It goes on the
  copyright line of `LICENSE` and `NOTICE`, in `AUTHORS`, in
  `apps/desktop/build.rs` (the program's version information) and in
  `tools/release/release.py` (`NSHumanReadableCopyright`).
- If the owner is employed, or this was written with an employer's time or
  equipment, the employer may hold rights: that is for the owner to rule
  out before signing.

## What belongs to others

Open Record claims no right in any of these; `LICENSE` 1.1 and 3.9 leave
them under their own terms.

| What | Whose, and under which terms | Where it is said |
|---|---|---|
| Rust crates in the program | their authors; MIT, Apache-2.0, BSD, ISC, Zlib, Unicode-3.0, one MPL-2.0 | [the matrix](dependency-license-matrix.md), and `THIRD-PARTY-NOTICES.html` in each package |
| NVENC structure layouts in `crates/nvenc/src/sys.rs` | transcribed from the crate `nvenc` 0.1.0, copyright 2025 AlsoSylv, MIT | the notice in that file, and `NOTICE` |
| NVDEC structure layouts in `crates/capture/src/system_files/nvdec/sys.rs` | transcribed from the crate `nvidia-video-codec-sdk` 0.4.0, copyright 2023 Viliam Vadocz, MIT | the notice in that file, and `NOTICE` |
| The AppImage runtime in the Linux package | its authors, MIT, with libfuse under LGPL-2.1 | ADR-0035 |
| Platform marks in `crates/ui/assets/platforms` | drawings from Simple Icons 16.40.0, CC0-1.0; the marks themselves are each platform's trademark, used only to name it | [their README](../../crates/ui/assets/platforms/README.md); the owner checks each platform's brand rules before a public release |
| OBS Studio, FFmpeg, Zed | GPL or LGPL; behaviour studied, no code copied | `NOTICE`, `CONTRIBUTING.md` ground rule 3 |

No other third-party source or media is in the repository. The media
files under `tests/fixtures` and `crates/muxing/tests/fixtures` were made
by the tests themselves.

## Dependencies against the licence draft

- The terms at stake are `LICENSE` 3.1 to 3.3 (notices kept, source of
  modifications offered, no sale) and 3.6 (no competing product). They
  bind Open Record's own code only: 3.9 puts each component's licence
  first for that component.
- **None of the linked licences forbids that.** MIT, BSD, ISC, Zlib,
  Unicode-3.0 and Apache-2.0 allow their code inside a program under other
  terms, on condition that their notices are kept; the release workflow
  writes them and fails on a licence it does not know. MPL-2.0
  (`option-ext`) covers its own files only and asks for a pointer to their
  source.
- **GPL and AGPL code cannot be combined** with this draft: it adds the
  restrictions 3.3 and 3.6, which the GPL does not allow. No such crate is
  linked, and `deny.toml` lets in only the licences reviewed, so one
  would fail CI. The reasoning is in
  [the codec review](codec-patents-and-redistribution.md#gpl-incompatibilities).
- **Checked again for this page** on `b757f0d5` with `cargo tree` for the
  six targets of `deny.toml`: 489 crates are linked on at least one
  target. Four were not in the matrix of 2026-12-13, all
  `MIT OR Apache-2.0`: `ureq` 3.6.0, `ureq-proto` 0.7.2, `httparse` 1.10.1
  and `utf8-zero` 0.8.1. No version of the others changed. `cargo deny
  --offline check licenses bans sources advisories`: ok.

## Should contributors sign something?

Three choices. `LICENSE` 4.1 to 4.3 and `CONTRIBUTING.md` already hold
the third.

| | What a contributor does | What the project can do later | Cost |
|---|---|---|---|
| **Contributor licence agreement (CLA)** | signs once, and grants the holder the right to relicense | change the licence, sell a separate licence, or open the source later, without asking anyone again | a text from counsel, a signature service or bot, and contributors who will not sign |
| **Developer certificate of origin (DCO)** | adds `Signed-off-by` to each commit: "I may submit this" | proves where the code came from; gives **no** right to relicense | a check in CI; almost no friction |
| **Terms accepted by the pull request** (today) | nothing beyond opening it | relicensing rests on a sentence in `CONTRIBUTING.md` that nobody signed: weak if contested | none |

**Recommendation.** The draft keeps the right to relicense (4.3), and may
convert to open source with time. Both need a right that the DCO does not
give. So: a CLA before the first contribution of someone else is merged,
based on a text counsel approves (the Apache individual agreement is the
usual start), with its signature recorded by a bot; until then, no pull
request with code from others is merged. If the owner gives up
relicensing, the DCO is enough and simpler.

There is no urgency while the repository has one author, and none of
this can be repaired cheaply afterwards.

## What the owner decides

1. The holder's legal name (or company) and country.
2. CLA, DCO, or the terms of today.
3. With counsel, the open points of `LICENSE`: the governing law (8.1),
   the reach of 3.6, a conversion to open source with time, and the
   trademark policy. The draft's own checklist lists them.

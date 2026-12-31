# ADR-0472: A copy for the Microsoft Store

- **Status:** Proposed
- **Date:** 2026-12-31
- **Authors:** BuuDevOff
- **Related:** ADR-0434 (signing), ADR-0033 (the virtual camera installs
  itself), ADR-0036 (updates), ADR-0247 (toasts), ADR-0380 (a beta needs its
  reports), ADR-0391 (start with Windows), ADR-0448 (`or`).
- **Code:** `crates/platform/src/package.rs`,
  `crates/platform/src/system_start/task.rs`, `tools/release/windows/store/`.

## Context

SignPath Foundation did not accept the project, and no other free certificate is
one Windows trusts. The Microsoft Store signs the MSIX packages it distributes,
for free. It refuses an app that asks for an administrator, and a package can
neither write in `HKEY_LOCAL_MACHINE` nor have its component loaded by the
Windows camera service.

## Decision

1. **The same program is in every download.** It asks Windows whether it runs
   from a package, and only then behaves as the Store's copy.
2. **No virtual camera there.** Its component stays out of the package, and the
   panel says where to get the version that has it.
3. **The Store updates it.** This copy never looks for a release.
4. **Its reports and statistics are the user's choice**, in a beta too.
5. **The start with Windows is the package's own task**, off until asked for;
   `or` is an alias the package declares; toasts use the package's identity.
6. **`pack.py` makes the package**, by hand for now. Partner Center gives the
   identity. Its display name is OpenRecord, the name reserved there.
7. **It comes beside the releases on GitHub**, which do not change.

## Consequences

- Files installed from GitHub stay unsigned.
- Windows may keep the settings of this copy apart from those of an installed
  one.
- Whether the Store accepts plugins downloaded from GitHub is not known.

## Options considered

- **The installer in the Store:** it must be signed by a certificate Windows
  trusts, which is what is missing.
- **A second build with a feature:** two programs to test, for nothing more.

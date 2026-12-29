# ADR-0434: Windows files are signed through SignPath

- **Status:** Proposed
- **Date:** 2026-12-29
- **Authors:** BuuDevOff
- **Related:** ADR-0035 (the release workflow), ADR-0325 (what a release
  proves), ADR-0371 (the installer), ADR-0380 (an alpha needs its reports).
- **Code:** `.github/workflows/release.yml`,
  `tools/release/windows/check-signatures.ps1`,
  `tools/release/windows/signpath/`, `crates/virtual-camera-source/build.rs`.
- **Supersedes / superseded by:** replaces point 7 of ADR-0325.

## Context

The Microsoft Store takes an installer only if it and every program in it are
signed by a certificate Windows trusts, and SmartScreen warns about ours.
ADR-0325 signed with a `.pfx` file kept as a secret. The keys of public
certificates must now stay in secure hardware, so no authority gives one.

The owner wants signing that is free, runs in the release workflow and leaves
the project its code (2026-12-29).

## Decision

1. **SignPath Foundation signs.** It is free for open source and its terms ask
   for no right over the code. Windows shows SignPath Foundation as the
   publisher.
2. **Two requests for each release**: the program, the camera component and the
   uninstaller, then the installer made from them. A person approves each, as
   the terms ask. The workflow waits two hours for each, then fails without
   publishing.
3. **Signed or said not to be.** Without `SIGNPATH_ORGANIZATION_ID` nothing is
   signed and the notes say so. With it, a release is published only if every
   signature verifies and is SignPath Foundation's.
4. **A run by hand can use the test certificate**, to try all of it without
   publishing. Its files are never called signed.
5. **Every signed file carries the product's name and version**, which SignPath
   compares. The camera component had neither.
6. `sign.ps1` and the `WINDOWS_CERTIFICATE` secrets are gone.

## Consequences

- SignPath must accept the project first. Two of its terms are open: the
  project is young, and it asks that what sends data can be turned off, while
  an alpha closes without its reports (ADR-0380).
- SignPath can stop the service. Releases then go back to unsigned files.
- Nothing here ran against SignPath yet.

## Options considered

- **Certum's open source certificate:** a yearly price, the owner's own name on
  it, and a code from a phone, which a workflow cannot give.
- **Azure Artifact Signing:** a person must live in the United States or Canada.
- **MSIX, signed by the Store:** free, but only for the copies of the Store. The
  virtual camera was not tried in that format.

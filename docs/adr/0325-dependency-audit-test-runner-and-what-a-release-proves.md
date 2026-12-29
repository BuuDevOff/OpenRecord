# ADR-0325: Dependency audit, test runner and what a release proves

- **Status:** accepted (2026-12-23, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 14.1b (cargo-audit, cargo-nextest), 14.6
  (packaging: permissions and dependencies), 14.7 (signing) and 14.8b
  (SBOM, upgrade and rollback); ADR-0035 (the release workflow), ADR-0036
  (updates in the app), `docs/security/threat-model.md` 5.8 and 7.
- **Code:** `xtask/src/sbom.rs`, `xtask/src/program.rs`,
  `tools/release/windows/check-installer.ps1`,
  `tools/release/release.py`,
  `.github/workflows/release.yml`, `.github/workflows/ci.yml`.

## Context

`TASK.md` section 14 names two tools CI did not run, cargo-audit and
cargo-nextest, and asks a release for a bill of materials, signatures
where credentials exist, checked permissions and dependencies, and an
upgrade and a rollback that were tried. The release workflow made and
checked an installer once, on a clean runner, and nothing else.

Two facts were not known before this change: the released `openrecord.exe`
was linked to the Visual C++ runtime (`VCRUNTIME140.dll`), which a clean
Windows does not have, and nothing read the rights its manifest asks for.

## Decision

1. **cargo-audit runs beside cargo-deny**, on every push to `main` and
   every pull request (`deny.yml`). `cargo deny check` stays the strict
   one: it reads the crates of the targets we ship, fails on any advisory
   not listed with its reason in `deny.toml`, unmaintained crates
   included, and checks licences, bans and sources. `cargo audit` reads
   the whole `Cargo.lock` against the same RustSec database and fails on
   a vulnerability; an unmaintained crate is only a warning there, so it
   needs no list of exceptions of its own. An earlier draft of this
   record left it out for that list.
2. **`cargo test` stays the test runner.** In the last green CI run before
   this decision (`dc825184`), the 2 661 tests of the Windows job ran in 367 s
   of an 8 min 38 s step, and one test target took 135 s of them.
   cargo-nextest runs targets side by side, so it could save about three
   minutes, but it starts a process for each test: every WARP device,
   Media Foundation and GPUI start would be paid once per test, tests
   that share one device or one lock in their process would no longer
   take turns, and the documentation tests would need a second command.
   It becomes suitable when running the tests, not building them, takes
   more than 15 minutes on a runner; splitting the slowest target comes
   first.
3. **The lock file is binding in CI**: `cargo check --locked` fails when
   `Cargo.lock` does not match the manifests, instead of updating it.
4. **The bill of materials is made by `xtask`**, not by a new tool:
   `cargo run -p xtask -- sbom <target> <file>` writes a CycloneDX 1.6
   JSON document from `cargo metadata --locked` and the checksums of
   `Cargo.lock`, one per platform. It lists every crate reached over
   normal dependencies from the programs of that platform, with version,
   licence, package URL, SHA-256 and who needs whom. Crates that only run
   while compiling (procedural macros) are marked `excluded`. The same
   commit gives the same bytes. Each release carries
   `OpenRecord-<version>-<platform>.cdx.json`, covered by
   `SHA256SUMS.txt`. The Rust standard library and the AppImage runtime
   are not crates of the graph and are not listed.
5. **The Windows program carries the C runtime** (`+crt-static`), as the
   camera component already did, so it starts on a clean Windows.
   `xtask check-program` reads the released files and fails the build
   when one loads the Visual C++ runtime or asks for more rights than the
   user's.
6. **The installer is checked through a whole life** on the runner: clean
   install and uninstall; then an older installer, the upgrade, a
   rollback by running the older one again, the upgrade again and the
   uninstall. After each step the program is the one of the installer
   that ran last, and a settings file in the user's folder is untouched.
   The older installer is the one of the latest published release; until
   there is one, it is made on the spot from the same files with a
   program that differs. A rollback is therefore: download the older
   release's installer and run it.
7. **Signing is ready and off.** (Replaced by
   [ADR-0434](0434-windows-files-signed-through-signpath.md).) `sign.ps1` signs the two Windows
   programs and the installer when the repository has the secrets
   `WINDOWS_CERTIFICATE` (a `.pfx` in base64) and
   `WINDOWS_CERTIFICATE_PASSWORD`, and fails the build when a signature
   does not verify against the certificates Windows trusts. Without them
   it says so and signs nothing, and the release notes say that nothing
   is code-signed: they only say otherwise when every signature verified.
   So that the script is not first tried on a release, the workflow signs
   a copy with a certificate made for the run and checks that the script
   refuses to call it valid.

**Blockers recorded:** there is no Authenticode certificate and no Apple
Developer ID. Until the owner has them, Windows shows an unknown
publisher and macOS refuses the app until its quarantine flag is
removed. Notarization is not written: it cannot be tried without the
Apple account, and macOS comes after V1.

## Options considered

- **cargo-cyclonedx, cargo-sbom or syft for the bill.** Each is a tool to
  pin, build and trust in the release job for a document made of data
  Cargo already prints. Rejected.
- **Shipping the Visual C++ redistributable with the installer.** It needs
  administrator rights, which the installer does not ask for, and does
  nothing for the portable archive. Rejected.
- **Building the previous version of the program for the upgrade check.**
  A second release build to prove what the installer does with files. A
  changed copy of the program proves the same.

## Consequences

- The upgrade and rollback between two published releases are checked by
  the same step once a first release exists; until then only between two
  installers made in the same run.
- Security fixes to the C runtime reach users with a new build of Open
  Record rather than through Windows Update.
- The uninstaller Inno Setup writes is not signed, even with a
  certificate.
- The update offered inside the app (ADR-0036) starts the same installer,
  but the app is not started on the runner: that path keeps its own tests.

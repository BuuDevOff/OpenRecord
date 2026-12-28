# ADR-0396: Assembly of the software AV1 encoder

- **Status:** Proposed
- **Date:** 2026-12-28
- **Authors:** BuuDevOff
- **Related:** ADR-0009 (the software AV1 encoder), ADR-0382 (one program
  pipeline on every system).
- **Code:** `crates/encoding/Cargo.toml`, `tools/ci/linux-deps.sh`.
- **Supersedes / superseded by:** changes one choice of ADR-0009, on Linux and
  Apple silicon: rav1e's `asm` feature is on there.

## Context

On a Linux computer whose graphics card does not encode H.264, rav1e makes the
recording. ADR-0009 builds it without its assembly, so that nobody needs
`nasm`. In the first recording of the app on Linux it then fell behind at
640×360 and pictures were lost.

Measured on 2026-12-28 with rav1e 0.8.1 at speed 10, eight threads and eight
tiles, 60 moving pictures, in a Debian 12 container on a computer that was
compiling at the same time. Both builds wrote the same number of bytes.

| Picture | Without assembly | With assembly |
| --- | --- | --- |
| 640×360 | 7.4 a second | 48.6 a second |
| 1280×720 | 3.5 a second | 20.3 a second |
| 1920×1080 | 1.5 a second | 9.0 a second |

They compare the two builds under the same load; they are not the speed of an
idle computer.

## Decision

`asm` is on for Linux and for macOS on Arm. x86-64 Linux needs `nasm`
(BSD-2-Clause) to build, not to run; on Arm the C compiler is enough. The build
scripts it adds are MIT or Apache-2.0.

Windows stays without it: its recordings go through the graphics card or Media
Foundation, and building the app there keeps needing one tool less.

## Consequences

- Building on Linux needs one more package, installed by the CI, the release
  workflow and the command of the build guide.
- Intel Macs would need `nasm` too; no release is made for them, so they stay
  without the assembly.

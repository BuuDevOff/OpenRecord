# Documentation

| I want to | Page |
|---|---|
| Install and use Open Record | [User guide](guide/user-guide.md) |
| Delay my stream | [Instant Delay](guide/instant-delay.md) |
| Choose a file format | [Formats](formats.md) |
| See how it compares with OBS Studio | [Benchmarks](benchmarks.md) |
| Know what the statistics I can send hold | [What the statistics hold](telemetry.md) |
| Know who signs the Windows files | [Code signing policy](code-signing-policy.md) |
| Know what has been tested, and on what | [Support matrix](testing/support-matrix.md) |
| Write a plugin | [Plugin SDK](guide/plugin-sdk.md) |
| Build it or change the code | [Developer guide](dev/README.md) |

<details>
<summary><strong>Reference and project records</strong></summary>

| Page | What it holds |
|---|---|
| [Architecture](architecture/) | Threads, crash safety, plugins, multitrack audio and Instant Delay in depth |
| [ADRs](adr/README.md) | Every design decision and its status |
| [Tests and hardware](testing/hardware-test-plan.md) | Which tests need which hardware |
| [Checks waiting for hardware](testing/hardware-checklist.md) | What is left to check on an Intel card or an RTX 40 |
| [Security](security/) | Threat model and privacy model |
| [Licensing](licensing/) | Dependency licenses, codec patents, contributions |
| [Research](research/) | Upstream audit and platform documentation |
| [Progress log](progress.md) | Evidence for each finished task |
| [Owner checks](owner-checks.md) | What still has to be tried by hand |

API documentation is built with `cargo doc`; see the
[developer guide](dev/README.md#api-documentation).

</details>

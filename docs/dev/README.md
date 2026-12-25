# Open Record developer guide

How the code is organised, how to build and test it, how to change it,
and what to do when something goes wrong. Checked against `main` on
2026-12-22 (commit `3d0133bc`); the code is the reference when the two
disagree.

Read [CONTRIBUTING.md](../../CONTRIBUTING.md) first: it holds the ground
rules (English everywhere, no fabricated results, no OBS code, no secrets
in Git, no history rewriting) and the commit and pull request process.
The [user guide](../guide/user-guide.md) says what the app does today.

## Pages

| Page | What it covers |
| --- | --- |
| [Building and testing](building-and-testing.md) | The pinned toolchain, the first build, the CI gate, crate-scoped commands, the kinds of tests, the GPU and WARP rules, the environment variables tests read, and recording the evidence |
| [Architecture](architecture.md) | Crates and their layers, ports and adapters, the composition root, how to add a source kind, an output or a setting, and user-facing strings |
| [ADRs](adr-process.md) | When an Architecture Decision Record is needed, how to write one, and the index |
| [Plugins](plugins.md) | The plugin crate, the host protocol, the SDK, the example plugins and how the app runs plugins |
| [Troubleshooting](troubleshooting.md) | Logs, crash logs, safe mode, settings files, and common build and test failures |
| [Releasing](releasing.md) | Version numbers, the release workflow and code signing |
| [Security model](security.md) | Secrets, files, logs, network, privileges and plugins, with links to the threat model and the privacy model |

## Where else to look

- [`docs/architecture/`](../architecture/): threading, crash safety,
  plugins, audio plugins, multitrack audio and Instant Delay, in depth.
- [`docs/testing/hardware-test-plan.md`](../testing/hardware-test-plan.md):
  every kind of test, where it runs and the command for it.
- [`docs/security/`](../security/): the threat model, the privacy model
  and the malformed-input tests.
- [`docs/guide/plugin-sdk.md`](../guide/plugin-sdk.md): writing,
  packaging and signing a plugin, with templates.
- [`docs/progress/`](../progress/): audits of what the app reaches, per
  area. They age; check the code.
- [`docs/formats.md`](../formats.md): which codecs go into which file
  format.

## API documentation

There is no published API or SDK reference: the crates are not
published (`publish = false`) and the plugin interface is not stable.
Each crate's documentation is built from its doc comments:

```sh
cargo doc --no-deps -p openrecord-application
```

The output goes to `target/doc/openrecord_application/index.html` (or
under `CARGO_TARGET_DIR` when it is set). The `ports` module of
`openrecord-application` is the place to start: it is the boundary every
adapter implements.

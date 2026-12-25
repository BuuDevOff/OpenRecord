# Contributing to Open Record

Thanks for helping. You don't need to write code: reports from hardware and
platforms the project has never seen are worth a lot.

| You want to | Do this |
|---|---|
| Report a bug | Open a [bug report](https://github.com/BuuDevOff/OpenRecord/issues/new?template=bug_report.yml) with your Windows version, graphics card and driver |
| Suggest a feature | Open a [feature request](https://github.com/BuuDevOff/OpenRecord/issues/new?template=feature_request.yml) |
| Ask a question | Use the [discussions](https://github.com/BuuDevOff/OpenRecord/discussions) |
| Report a vulnerability | Follow [SECURITY.md](SECURITY.md), not a public issue |
| Change the code or the docs | Read on |

## Your first change

1. For anything bigger than a small fix, open an issue first so we can agree on
   the approach. [TASK.md](TASK.md) lists what is still open.
2. Fork the repository and branch from `main`.
3. Make the change, with tests. The [developer guide](docs/dev/README.md)
   covers the setup, the architecture and the kinds of tests.
4. Run the checks:

   ```sh
   cargo fmt --all
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   cargo run -p xtask -- check-architecture
   cargo deny check
   ```

5. Open a pull request to `main` and fill in the template.

Commit messages follow [Conventional Commits](https://www.conventionalcommits.org/),
with the crate or area as the scope: `fix(capture): reconnect after device loss`.

## Rules

- **Say what you tested.** Name the system, the hardware and the result. Code
  that compiles on three systems has not been tested on three systems.
- **No OBS Studio code.** Don't copy, translate or adapt it. OBS is under the
  GPL and Open Record is under the MIT License.
- **No secrets** in Git: keys, tokens, personal recordings, local settings.
- **English** in code, comments, commits and documentation. Interface
  translations live in the locale files.
- **No force pushes** to `main` or shared branches.

<details>
<summary><strong>Larger changes</strong></summary>

- A decision that shapes the architecture needs an
  [ADR](docs/dev/adr-process.md) before the code.
- The logic crates know nothing about the interface, the system or the network,
  and adapters don't depend on each other. `check-architecture` enforces it;
  the [architecture page](docs/dev/architecture.md) explains it.
- Nothing may block the audio, capture or encoder threads. See
  [threading](docs/architecture/threading.md).
- Use typed errors in libraries and `tracing` for logs, with credentials left
  out.
- A change that affects performance comes with a benchmark and its raw results
  in [docs/benchmarks](docs/benchmarks.md).
- When a change completes a TASK.md item, add the evidence to
  [docs/progress.md](docs/progress.md), using the template at the end of
  TASK.md.
- Don't merge your own pull request unless the owner agreed.

</details>

## License of your contribution

You license your contribution under the [MIT License](LICENSE) and keep its
copyright. Only submit work you have the right to submit, keep third-party
notices in place, and point out any code that isn't yours. There is nothing to
sign.

Everyone taking part follows the [Code of Conduct](CODE_OF_CONDUCT.md).
Maintainers: see [Releasing](docs/dev/releasing.md).

# Changelog

All notable changes to Open Record will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

Unreleased changes are tracked under the `[Unreleased]` section and are moved
into a versioned release section when a version is tagged. Dates use ISO-8601
(`YYYY-MM-DD`).

## [Unreleased]

### Added

- Initial repository scaffolding: `README.md`, `TASK.md`, draft `LICENSE`,
  `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `SECURITY.md`, `NOTICE`,
  `AUTHORS`, `.gitignore` and project assets.
- Cargo workspace layout with crate skeletons under `apps/` and `crates/`.
- Initial Architecture Decision Records (ADR) index and first three ADRs:
  GPUI as the UI framework, hexagonal architecture, Cargo workspace layout.
- Progress tracking file `docs/progress.md` and benchmarks scaffold
  `docs/benchmarks.md`.
- GitHub pull request and issue templates under `.github/`.

### Changed

- N/A.

### Deprecated

- N/A.

### Removed

- N/A.

### Fixed

- N/A.

### Security

- Added a security policy (`SECURITY.md`) and clarified that Open Record is
  pre-alpha scaffolding with no shipping binaries.

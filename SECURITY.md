# Security Policy

## Project status

Open Record is **pre-alpha**: the Windows app records, previews and recovers
recordings from a source build of `main`, but it is not yet a shipping
product. There are no releases, signed or not. There is no production
deployment and no installed user base to coordinate with. This policy is in
place early so that security research on `main` and on future alpha/beta
builds has a clear reporting channel from day one.

## Supported versions

| Version        | Supported for security fixes      |
|----------------|-----------------------------------|
| `main`         | yes (best effort, pre-alpha)      |
| any `v0.x`     | once released                     |
| any `v1.x`     | planned, on reaching stable       |

No binaries are published yet; vulnerability triage is currently limited
to source review.

## Reporting a vulnerability

**Please do not open a public issue or pull request for suspected
vulnerabilities.**

Use one of the following private channels:

1. **GitHub Security Advisories** — preferred.
   Go to the repository's "Security" tab and choose "Report a vulnerability".
   This creates a private advisory visible only to repository maintainers.
   <https://github.com/BuuDevOff/OpenRecord/security/advisories/new>

   > **Owner to check:** this link works only while private vulnerability
   > reporting is turned on in the repository's settings.

2. **Direct email** to the owner.

   > **Draft, for the owner to fill in:** `Security contact: <address to
   > be chosen by the owner>`. No address is published yet; until one is,
   > use the GitHub Security Advisories flow.

Please include, to the extent possible:

- a description of the issue;
- the affected component, file paths, commits or release tags;
- steps to reproduce, or a proof of concept;
- the suspected impact (confidentiality, integrity, availability);
- any mitigations, workarounds or related CVEs you are aware of;
- whether you intend to disclose publicly, and on what timeline.

## Coordination

> **Draft, for the owner to confirm:** the response time, the disclosure
> timelines and the paragraph on legal action below are proposals. They
> are not commitments until the owner removes this note.

We aim for coordinated disclosure:

- Initial response within 5 business days of receipt.
- Agreement on a disclosure timeline, defaulting to 90 days for
  high-severity issues, shorter for critical issues under active
  exploitation, longer for low-severity issues requiring deep rework.
- Credit in the release notes and `CHANGELOG.md` unless you request
  otherwise.

We will not take legal action against researchers who:

- make a good-faith effort to avoid privacy violations, destruction of
  data, and interruption of service of real users;
- do not exploit the issue beyond what is needed to prove its existence;
- give us a reasonable window to remediate before public disclosure.

## Scope

In scope:

- Code, configuration and build tooling in this repository.
- Pre-built binaries and installers once the project starts publishing
  releases.
- Official plugin SDK components and sample plugins once published.

Out of scope for this policy:

- Vulnerabilities in third-party upstream dependencies (FFmpeg, GPUI,
  wgpu, CPAL, platform SDKs). Report those to the respective upstream
  projects; we will track and apply the fixes.
- Social-engineering attacks against maintainers or contributors.
- Attacks that require physical access to a user's machine.
- Platform-level issues (operating system, driver, codec SDK) that Open
  Record exposes but does not introduce.

## What is already known

[`docs/security/threat-model.md`](docs/security/threat-model.md) lists the
assets, trust boundaries and threats of each area, the mitigations in the
code, and the known gaps (its section 7), for example that updates are not
signed yet. Plugin packages are signed and checked, but this build trusts
no key of its own. A report that shows one of those gaps
can be exploited is still welcome. What Open Record stores, sends and
keeps is in [`docs/security/privacy.md`](docs/security/privacy.md).

## Hardening expectations

Open Record aims to:

- minimize privileges held by each process and each plugin;
- sandbox optional components, including any browser source and non-core
  plugins;
- store credentials in OS keystores and keep them out of logs and crash
  reports;
- verify integrity and provenance of downloaded plugins and updates;
- redact tokens, device identifiers and personal information in logs;
- fail safely under disk full, device loss and abrupt termination;
- provide a vulnerability-disclosure acknowledgement in every release.

Which of these the code already does, and where, is in the threat model
above; the rest are goals, not guarantees. Until the first release, treat
Open Record as pre-alpha software.

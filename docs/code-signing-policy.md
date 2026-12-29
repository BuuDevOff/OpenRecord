# Code signing policy

**Open Record is not code-signed yet.** This page says how the Windows files
will be signed once [SignPath Foundation](https://signpath.org) has accepted
the project. The notes of each release say whether its files are signed.

Free code signing provided by [SignPath.io](https://about.signpath.io),
certificate by [SignPath Foundation](https://signpath.org).

## What is signed

The program, its virtual camera component, the uninstaller and the installer:
only files built from the source code of
[this repository](https://github.com/BuuDevOff/OpenRecord), by its
[release workflow](../.github/workflows/release.yml) on GitHub's machines.
Windows then shows SignPath Foundation as the publisher. The Linux and macOS
files are not signed.

## Who does what

| Role | Who |
|---|---|
| Committers and reviewers | [BuuDevOff](https://github.com/BuuDevOff) |
| Approvers | [BuuDevOff](https://github.com/BuuDevOff) |

A change from anyone else is reviewed by a committer before it is merged. An
approver allows each signature by hand, for each release.

## Privacy

What Open Record sends, to whom and when, is in its
[privacy policy](https://openrecord.studio/privacy/), and field by field in
[What the statistics hold](telemetry.md).

- It never sends what you record, and streams only to the channels you set up,
  after you press **Go Live**.
- It sends crash reports and statistics only after you say yes. Each can be
  turned off in **Settings > Privacy**. An alpha or a beta then stays closed.
- It asks GitHub at startup whether a newer version is out, unless you turn
  that off.
- It contacts Twitch, YouTube, Kick and other services only for what you
  connect or add. Their own privacy policies apply.

## Installing and removing

The installer says what it adds, the virtual camera included, and Windows asks
for your permission. To remove Open Record, use **Settings > Apps** in Windows.

## Reporting a problem

If a signed file looks wrong, tell us as [SECURITY.md](../SECURITY.md)
explains, or write to SignPath at support@signpath.io.

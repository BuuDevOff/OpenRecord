# Code signing policy

**Open Record is not code-signed.** Windows therefore warns about an unknown
publisher when you run the installer: choose **More info**, then **Run anyway**.

## How to check a file

Every file of a release is built from the source code of
[this repository](https://github.com/BuuDevOff/OpenRecord), by its
[release workflow](../.github/workflows/release.yml) on GitHub's machines.

- Its SHA-256 is in the `SHA256SUMS.txt` of the release.
- GitHub keeps a signed record of where it was built:
  `gh attestation verify <file> --repo BuuDevOff/OpenRecord` checks it.

## Who does what

| Role | Who |
|---|---|
| Committers and reviewers | [BuuDevOff](https://github.com/BuuDevOff) |

A change from anyone else is reviewed by a committer before it is merged.

## Privacy

What Open Record sends, to whom and when, is in its
[privacy policy](https://openrecord.studio/privacy/), and field by field in
[What the statistics hold](telemetry.md).

- It never sends what you record, and streams only to the channels you set up,
  after you press **Go Live**.
- It sends crash reports and statistics only after you say yes. Each can be
  turned off in **Settings > Privacy**. The beta then stays closed.
- It asks GitHub at startup whether a newer version is out, unless you turn
  that off.
- It contacts Twitch, YouTube, Kick and other services only for what you
  connect or add. Their own privacy policies apply.

## Installing and removing

The installer says what it adds, the virtual camera included, and Windows asks
for your permission. To remove Open Record, use **Settings > Apps** in Windows.

## Reporting a problem

If a file looks wrong, tell us as [SECURITY.md](../SECURITY.md) explains.

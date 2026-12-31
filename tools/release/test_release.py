"""What release.py decides for a commit (ADR-0035), on made-up manifests.

    python3 -m unittest discover -s tools/release

Only the standard library, like release.py. The remote is never asked: each
case says whether the tag exists.
"""

from __future__ import annotations

import contextlib
import io
import tempfile
import unittest
from pathlib import Path

import release

SHA = "0123456789abcdef0123456789abcdef01234567"


class Plan(unittest.TestCase):
    def plan(self, version: str, tagged: bool, changelog: str = "", event: str = "workflow_run"):
        """The plan, or None when the run is refused."""
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            manifest = f'[workspace.package]\nversion = "{version}"\n'
            (root / "Cargo.toml").write_text(manifest, encoding="utf-8")
            (root / "CHANGELOG.md").write_text(changelog, encoding="utf-8")
            with contextlib.redirect_stderr(io.StringIO()):
                try:
                    return release.plan(event, SHA, str(tagged).lower(), root)
                except SystemExit:
                    return None

    def test_no_release_until_the_version_is_raised(self):
        plan = self.plan("0.0.0", tagged=False)
        self.assertEqual((plan["build"], plan["publish"]), ("false", "false"))

    def test_a_new_version_is_published_under_its_tag(self):
        plan = self.plan("1.2.3", tagged=False, changelog="## [1.2.3] - 2026-12-22\n- A fix.\n")
        self.assertEqual((plan["tag"], plan["publish"], plan["sha"]), ("v1.2.3", "true", SHA))
        self.assertEqual(plan["prerelease"], "false")

    def test_versions_below_one_and_with_a_label_are_pre_releases(self):
        for version in ("0.1.0", "0.1.0-alpha.1", "1.0.0-rc.1"):
            plan = self.plan(version, tagged=False, changelog=f"## [{version}]\n- New.\n")
            self.assertEqual((plan["prerelease"], plan["publish"]), ("true", "true"), version)
            self.assertNotIn("-", plan["numeric"])

    def test_a_published_version_is_never_published_again(self):
        plan = self.plan("0.1.0", tagged=True, changelog="## [0.1.0]\n- New.\n")
        self.assertEqual((plan["build"], plan["publish"]), ("false", "false"))

    def test_a_version_without_its_changelog_or_not_semver_is_refused(self):
        self.assertIsNone(self.plan("0.2.0", tagged=False, changelog="## [Unreleased]\n- New.\n"))
        self.assertIsNone(self.plan("0.2.0", tagged=False, changelog="## [0.2.0]\n\n## [0.1.0]\n- x\n"))
        for version in ("1.0", "01.0.0", "1.0.0-", "v1.0.0"):
            self.assertIsNone(self.plan(version, tagged=False), version)

    def test_a_run_by_hand_never_publishes(self):
        plan = self.plan("1.0.0", tagged=False, event="workflow_dispatch")
        self.assertEqual((plan["build"], plan["publish"]), ("true", "false"))
        self.assertEqual(plan["label"], "1.0.0-0123456")


class Notes(unittest.TestCase):
    def test_the_notes_name_every_file_and_how_to_check_it(self):
        text = release.downloads("0.1.0")
        for part in (
            "OpenRecord-0.1.0-windows-x64-setup.exe",
            "OpenRecord-0.1.0-linux-x64.tar.gz",
            "OpenRecord-0.1.0-macos-arm64.dmg",
            "has only run on\nvirtual machines",
            ".cdx.json",
            "SHA256SUMS.txt",
            "THIRD-PARTY-NOTICES.html",
            "gh attestation verify",
            "not code-signed",
        ):
            self.assertIn(part, text)
        signed = release.downloads("0.1.0", windows_signed=True)
        self.assertNotIn("not code-signed", signed)
        # The words and the link SignPath asks for on every download page.
        self.assertIn("Free code signing provided by\n  [SignPath.io]", signed)
        self.assertIn("docs/code-signing-policy.md", signed)

    def test_the_notes_say_which_stage_the_version_is_at(self):
        beta = release.downloads("1.0.0-beta.1")
        self.assertIn("- This is a beta: settings files", beta)
        self.assertNotIn("alpha", beta)
        self.assertIn("- This is an alpha: settings files", release.downloads("0.9.0-alpha.4"))
        for text in (beta, release.downloads("1.0.0")):
            self.assertIn("\n- The program and its installer are not code-signed", text)
        self.assertNotIn("settings files", release.downloads("1.0.0"))

    def test_a_link_of_the_changelog_leads_somewhere_from_the_release_page(self):
        with tempfile.TemporaryDirectory() as folder:
            Path(folder, "CHANGELOG.md").write_text("## [1.0.0]\n\n### Added\n\n- [Matrix](docs/m.md)\n", encoding="utf-8")
            text = release.notes("1.0.0", "1.0.0", root=Path(folder))
        self.assertIn("](https://github.com/BuuDevOff/OpenRecord/blob/main/docs/m.md)", text)

    def test_the_notes_offer_no_file_that_is_not_published(self):
        text = release.downloads("0.1.0")
        self.assertNotIn(".AppImage", text)

    def test_the_files_come_between_the_opening_words_and_the_lists(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / "CHANGELOG.md").write_text("## [0.1.0]\n\nHello.\n\n### Added\n\n- A thing.\n", encoding="utf-8")
            text = release.notes("0.1.0", "0.1.0", root=root)
        places = [text.index(part) for part in ("Hello.", "## Downloads", "## Changes", "### Added", "- A thing.")]
        self.assertEqual(places, sorted(places))


if __name__ == "__main__":
    unittest.main()

"""The test groups of the ci workflow miss no crate, and the workflows and
the branch protection use the same names. Its lints name the warnings of
every crate (ADR-0347).

    python3 -m unittest discover -s tools/ci

Only the standard library, so the files are read as text.
"""

from __future__ import annotations

import contextlib
import io
import os
import re
import shlex
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import groups
from groups import GROUPS, ROOT, problems

WORKFLOW = (ROOT / ".github/workflows/ci.yml").read_text(encoding="utf-8")
AUDITS = (ROOT / ".github/workflows/deny.yml").read_text(encoding="utf-8")
PROTECTION = (ROOT / "tools/github/protect-main.sh").read_text(encoding="utf-8")


def jobs(workflow: str = WORKFLOW) -> dict[str, str]:
    """The text of each job of the workflow, by its id."""
    parts = re.split(r"^  ([\w-]+):\n", workflow.split("\njobs:\n", 1)[1], flags=re.MULTILINE)
    return dict(zip(parts[1::2], parts[2::2]))


def listed(text: str, key: str) -> list[str]:
    """The items of `key: [a, b]`."""
    return re.search(rf"^\s*{key}: \[(.*)\]$", text, flags=re.MULTILINE)[1].split(", ")


class Groups(unittest.TestCase):
    def test_every_crate_of_the_workspace_is_tested_once(self):
        self.assertEqual(problems(GROUPS, groups.workspace_crates()), [])

    def test_a_crate_added_later_is_named(self):
        self.assertEqual(problems({"one": ["a"]}, ["a", "b"]), ["b is in no test group"])

    def test_a_crate_listed_twice_is_named(self):
        twice = {"one": ["a"], "two": ["a"]}
        self.assertEqual(problems(twice, ["a"]), ["a is listed 2 times: one, two"])

    def test_a_crate_that_is_gone_is_named(self):
        gone = ["b, in the group one, is not a crate of the workspace"]
        self.assertEqual(problems({"one": ["a", "b"]}, ["a"]), gone)

    def test_no_group_gets_its_packages_while_a_crate_is_left_out(self):
        crates = {name for names in GROUPS.values() for name in names}
        for more, code in ((set(), 0), ({"openrecord-new"}, 1)):
            for group in GROUPS:
                out, err = io.StringIO(), io.StringIO()
                with (
                    mock.patch.object(groups, "workspace_crates", return_value=crates | more),
                    contextlib.redirect_stdout(out),
                    contextlib.redirect_stderr(err),
                ):
                    self.assertEqual(groups.main(["packages", group]), code)
                self.assertEqual(out.getvalue() == "", code == 1)
                self.assertEqual("openrecord-new is in no test group" in err.getvalue(), code == 1)


class Workflow(unittest.TestCase):
    def test_every_group_runs_on_every_system(self):
        test = jobs()["test"]
        self.assertEqual(listed(test, "group"), list(GROUPS))
        self.assertEqual(listed(test, "os"), listed(jobs()["check"], "os"))
        self.assertNotIn("exclude:", test)

    def test_the_last_job_waits_for_all_the_others(self):
        everything = jobs()
        last = everything.pop("result")
        self.assertEqual(listed(last, "needs"), list(everything))

    def test_the_protected_names_are_reported_by_the_workflows(self):
        # The last job waits for every other one of `ci`, and an audit that
        # fails on an advisory published overnight must not stop a push.
        names = [jobs()["result"].split("name: ", 1)[1].split("\n", 1)[0]]
        names += [job.split("name: ", 1)[1].split("\n", 1)[0] for job in jobs(AUDITS).values()]
        contexts = PROTECTION.split('"contexts": [', 1)[1].split("]", 1)[0]
        required = re.findall(r'"(.+)"', contexts)
        self.assertIn(names[0], required)
        self.assertLessEqual(set(required), set(names))


class Lints(unittest.TestCase):
    def test_a_warning_in_one_crate_hides_none_in_the_crates_that_use_it(self):
        """The command of the workflow, on two small crates."""
        step = jobs()["check"].split("- name: cargo clippy\n", 1)[1].split("- name: ", 1)[0]
        command = shlex.split(re.search(r"^ +run: (.+)$", step, flags=re.MULTILINE)[1])
        toolchain = (ROOT / "rust-toolchain.toml").read_text(encoding="utf-8")
        with tempfile.TemporaryDirectory() as folder:
            env = {
                **os.environ,
                **dict(re.findall(r"^ +(CARGO_\w+): (\S+)$", step, flags=re.MULTILINE)),
                "CARGO_TARGET_DIR": str(Path(folder, "target")),
                "RUSTUP_TOOLCHAIN": re.search(r'^channel = "(.+)"$', toolchain, re.MULTILINE)[1],
            }

            def write(path: str, text: str) -> None:
                file = Path(folder, path)
                file.parent.mkdir(parents=True, exist_ok=True)
                file.write_text(text, encoding="utf-8")

            def lint(first: str, second: str) -> tuple[int, str]:
                write("first/src/lib.rs", first)
                write("second/src/lib.rs", second)
                # The lock file the command asks for.
                lock = ["cargo", "generate-lockfile", "--offline"]
                subprocess.run(lock, cwd=folder, env=env, check=True, capture_output=True)
                done = subprocess.run(
                    command, cwd=folder, env=env, capture_output=True, encoding="utf-8"
                )
                return done.returncode, done.stderr

            package = '[package]\nname = "{}"\nversion = "0.0.0"\nedition = "2021"\n'
            uses = '[dependencies]\nfirst = { path = "../first" }\n'
            write("Cargo.toml", '[workspace]\nresolver = "2"\nmembers = ["first", "second"]\n')
            write("first/Cargo.toml", package.format("first"))
            write("second/Cargo.toml", package.format("second") + uses)

            code, said = lint("pub fn one() {}\n", "pub use first::one;\n")
            self.assertEqual(code, 0, said)
            code, said = lint(
                "pub fn one() { let in_first = 1; }\n",
                "pub use first::one;\npub fn two() { let in_second = 2; }\n",
            )
            self.assertNotEqual(code, 0, said)
            self.assertIn("in_first", said)
            self.assertIn("in_second", said)


if __name__ == "__main__":
    unittest.main()

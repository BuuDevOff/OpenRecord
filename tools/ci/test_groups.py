"""The test groups of the ci workflow miss no crate, and the workflow and
the branch protection use the same names (ADR-0347).

    python3 -m unittest discover -s tools/ci

Only the standard library, so the two files are read as text.
"""

from __future__ import annotations

import contextlib
import io
import re
import unittest
from unittest import mock

import groups
from groups import GROUPS, ROOT, problems

WORKFLOW = (ROOT / ".github/workflows/ci.yml").read_text(encoding="utf-8")
PROTECTION = (ROOT / "tools/github/protect-main.sh").read_text(encoding="utf-8")


def jobs() -> dict[str, str]:
    """The text of each job of the workflow, by its id."""
    parts = re.split(r"^  ([\w-]+):\n", WORKFLOW.split("\njobs:\n", 1)[1], flags=re.MULTILINE)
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

    def test_the_protected_names_are_reported_by_the_workflow(self):
        names = [jobs()["result"].split("name: ", 1)[1].split("\n", 1)[0]]
        check = jobs()["check"]
        pattern = check.split("name: ", 1)[1].split("\n", 1)[0]
        names += [pattern.replace("${{ matrix.os }}", os) for os in listed(check, "os")]
        contexts = PROTECTION.split('"contexts": [', 1)[1].split("]", 1)[0]
        required = re.findall(r'"(.+)"', contexts)
        self.assertEqual(sorted(n for n in required if "cargo-deny" not in n), sorted(names))


if __name__ == "__main__":
    unittest.main()

"""python -m unittest discover -s tools/bench"""

import json
import tempfile
import unittest
import xml.dom.minidom
from pathlib import Path
from unittest import mock

import charts


class Figures(unittest.TestCase):
    def test_halves_go_up(self):
        self.assertEqual(charts.rounded(104.5, 0), "105")
        self.assertEqual(charts.rounded(12.05, 1), "12.1")

    def test_obs_is_the_baseline(self):
        self.assertEqual(charts.difference(50, 200, "MiB"), "75 % less")
        self.assertEqual(charts.difference(300, 200, "MiB"), "50 % more")
        self.assertEqual(charts.difference(200, 200, "MiB"), "same")

    def test_a_share_is_told_in_points(self):
        self.assertEqual(charts.difference(9, 12, "%"), "3.0 points less (25 % less)")
        self.assertEqual(charts.difference(2, 1, "%"), "1.0 points more")
        self.assertEqual(charts.difference(2, 0, "MiB"), "")

    def test_tick_times_are_refused(self):
        with self.assertRaises(charts.Bad):
            charts.compare("earlier", "cpu")

    def test_the_first_start_is_left_out(self):
        self.assertTrue(all(r["run"] for runs in charts.load("start-24").values() for r in runs))

    def test_missing_figures_and_runs_are_refused(self):
        with self.assertRaises(charts.Bad):
            charts.values([{"run": 1, "app": "or", "rec": {}}], "ws")
        with tempfile.TemporaryDirectory() as folder, mock.patch.object(charts, "RUNS", Path(folder)):
            run = {"tag": "start", "app": "or", "run": 1}
            Path(folder, "results.jsonl").write_text(json.dumps(run), encoding="utf-8")
            with self.assertRaises(charts.Bad):
                charts.load("start-24")


class Pictures(unittest.TestCase):
    def test_they_parse_and_do_not_change(self):
        for chart in charts.CHARTS:
            for theme in charts.THEMES:
                made = charts.svg(chart, theme)
                xml.dom.minidom.parseString(made)
                self.assertEqual(made, charts.svg(chart, theme))

    def test_the_files_are_up_to_date(self):
        for path, made in charts.outputs().items():
            self.assertEqual(path.read_text(encoding="utf-8"), made, path.name)


if __name__ == "__main__":
    unittest.main()

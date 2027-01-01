"""python -m unittest discover -s tools/bench"""

import json
import tempfile
import unittest
from pathlib import Path

import summarise

PUBLISHED = Path(__file__).resolve().parents[2] / "docs/benchmarks/obs-2026-12-31/results.jsonl"


def recording(app, run, cpu, **more):
    rec = {"cpu": cpu, "ws": 100.0, "private": 200.0, "vram": 50.0, "gpu_shared": 4.0, "gpu_3d": 1.0,
           "gpu_copy": 0.0, "gpu_encode": 2.0, "switches": 500.0, "threads": 40.0, "handles": 900.0, "busiest": 3.0}
    return {"tag": "1080p", "app": app, "run": run, "launch": {"window_ms": 300, "answers_ms": 310}, "rec": rec,
            "files": [{"file": "a.mp4", "stop_ms": 70, "created_ms": 90, "lost_frames": 0, "dup_frames": 2}],
            "close_ms": 200, "gate": {"calm": 6.0, "busy": 5.0, "seen": 3.1}, **more}


class Statistics(unittest.TestCase):
    def test_a_percentile_lies_between_two_passes(self):
        values = [float(n) for n in range(1, 11)]
        self.assertAlmostEqual(summarise.percentile(values, 0.5), 5.5)
        self.assertAlmostEqual(summarise.percentile(values, 0.95), 9.55)
        self.assertEqual(summarise.percentile([7.0], 0.95), 7.0)

    def test_the_spread_is_told_as_a_share_of_the_median(self):
        found = summarise.figures([8.0, 10.0, 12.0])
        self.assertEqual((found["min"], found["max"], found["spread"]), (8.0, 12.0, 4.0))
        self.assertAlmostEqual(found["share"], 40.0)
        self.assertIsNone(summarise.figures([0.0, 0.0])["share"])

    def test_halves_go_up(self):
        self.assertEqual(summarise.rounded(104.5, 0), "105")
        self.assertEqual(summarise.rounded(12.05, 1), "12.1")


class Passes(unittest.TestCase):
    def test_pass_0_and_busy_passes_are_left_out(self):
        runs = [recording("or", 0, 50.0), recording("or", 1, 10.0), recording("or", 2, 12.0),
                recording("or", 3, 90.0, busy=14.0), recording("obs", 1, 8.0),
                {"tag": "1080p", "app": "or", "run": 4, "covered": "the window was covered: Open Record"}]
        by_app, left = summarise.kept(runs, "1080p")
        self.assertEqual([r["run"] for r in by_app["or"]], [1, 2])
        self.assertEqual((left["pass 0"], left["busy"], left["covered"]), (1, 1, 1))
        made = summarise.summary(runs)
        self.assertIn("| Processor, every thread and child process, % of one core | Open Record | 2 | 11.0 | 11.9 | 10.0 | 12.0 | 2.0 (18 %) |", made)
        self.assertIn("started under 6.0 % of the computer busy, redone above 5.0 %", made)

    def test_a_figure_no_pass_holds_is_a_dash(self):
        made = summarise.summary([recording("or", 1, 10.0)])
        self.assertIn("| Encode latency, P95 (told by the application), ms | Open Record | 0 | – | – | – | – | – |", made)
        self.assertIn("## What no pass holds", made)

    def test_what_the_application_tells_is_read_from_its_last_line(self):
        run = recording("or", 1, 10.0, counts={"program": [{"encode_p95_us": 1000.0}, {"encode_p95_us": 2500.0, "repeated": 3.0}]})
        self.assertEqual(summarise.own("program", "encode_p95_us", scale=0.001)(run), [2.5])
        obs = recording("obs", 1, 8.0, counts={"frame_interval_ms": {"median": 16.667, "max": 17.1}, "lagged": 0})
        self.assertEqual(summarise.own("frame_interval_ms", "max")(obs), [17.1])
        self.assertEqual(summarise.own("frame_interval_ms", "max")(run), [])

    def test_the_long_runs_keep_every_pass_and_show_their_growth(self):
        series = [{"t": t, "ws": 100 + t / 100, "private": 200.0, "vram": 50.0, "gpu_shared": 4.0, "handles": 900, "threads": 40}
                  for t in range(10, 310, 10)]
        run = dict(recording("or", 1, 10.0), tag="soak", series=series,
                   growth={"per": "hour", "skipped_s": 60, "ws": 36.0, "private": 0.0, "vram": 0.0, "gpu_shared": 0.0, "handles": 0.0, "threads": 0.0})
        made = summarise.summary([run])
        self.assertIn("| Working set, MiB | Open Record | 1 | 36.00 | 100.7 | 103.0 | 24 |", made)

    def test_a_cold_start_counts_only_when_it_is_the_first(self):
        first = {"tag": "launch-cold", "app": "or", "run": 1, "launch": {"window_ms": 900, "first_since_boot": 1}, "close_ms": 1}
        again = {"tag": "launch-cold", "app": "or", "run": 2, "launch": {"window_ms": 300}, "close_ms": 1}
        by_app, left = summarise.kept([first, again], "launch-cold")
        self.assertEqual(len(by_app["or"]), 1)
        self.assertEqual(left["not the first launch since the computer started"], 1)

    def test_failed_passes_are_named(self):
        failed = {"tag": "failed", "app": "obs", "run": 0, "what": "stream", "why": "the stream did not reach the receiver"}
        self.assertIn("- stream, OBS Studio: the stream did not reach the receiver", summarise.summary([failed]))


class Files(unittest.TestCase):
    def test_the_published_runs_are_read_as_they_are(self):
        made = summarise.summary(summarise.load([PUBLISHED]))
        self.assertIn("## 3. Recording 1920×1080 at 60 fps", made)
        self.assertIn("10 of Open Record, 10 of Open Record before, 10 of OBS Studio", made)

    def test_the_file_is_checked_against_the_runs(self):
        with tempfile.TemporaryDirectory() as folder:
            results, out = Path(folder, "results.jsonl"), Path(folder, "summary.md")
            results.write_text(json.dumps(recording("or", 1, 10.0)) + "\n", encoding="utf-8")
            self.assertEqual(summarise.main([str(results), "--out", str(out)]), 0)
            self.assertEqual(summarise.main([str(results), "--out", str(out), "--check"]), 0)
            results.write_text(json.dumps(recording("or", 1, 11.0)) + "\n", encoding="utf-8")
            self.assertEqual(summarise.main([str(results), "--out", str(out), "--check"]), 1)

    def test_a_line_that_is_not_a_run_is_refused(self):
        with tempfile.TemporaryDirectory() as folder:
            results = Path(folder, "results.jsonl")
            results.write_text('{"run": 1}\n', encoding="utf-8")
            with self.assertRaises(summarise.Bad):
                summarise.load([results])


if __name__ == "__main__":
    unittest.main()

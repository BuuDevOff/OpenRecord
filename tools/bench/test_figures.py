"""python -m unittest discover -s tools/bench"""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent / "compare"))

import figures  # noqa: E402
import summarise  # noqa: E402

MIB = 2**20


def instance(pid, engine, kind):
    return f"pid_{pid}_luid_0x00000000_0x0000C5A1_phys_0_eng_{engine}_engtype_{kind}"


def memory(pid):
    return f"pid_{pid}_luid_0x00000000_0x0000C5A1_phys_0"


READING = {
    "eng": [(instance(900, 0, "3D"), 2.0), (instance(900, 0, "3D"), 0.5), (instance(900, 5, "3D"), 1.0),
            (instance(900, 2, "Copy"), 0.25), (instance(40, 0, "3D"), 7.0), (instance(40, 1, "VideoEncode"), 19.0),
            (instance(901, 0, "3D"), 4.0)],
    "ded": [(memory(900), 300 * MIB), (memory(901), 20 * MIB), (memory(40), 80 * MIB)],
    "sha": [(memory(900), 10 * MIB), (memory(40), 3 * MIB)],
    "cpu": [("dwm", 30.0), ("dwm#1", 1.5)],
}


class Counters(unittest.TestCase):
    def test_a_process_is_given_its_own_engines_and_memory(self):
        found = figures.gpu(READING, {40})
        self.assertEqual((found["gpu_3d"], found["gpu_encode"], found["gpu_copy"]), (7.0, 19.0, 0))
        self.assertEqual((found["vram"], found["gpu_shared"]), (80.0, 3.0))

    def test_an_engine_type_is_as_busy_as_its_busiest_engine(self):
        # Engine 0 of process 900 is read twice (two adapters' worth of lines): added; engine 5 is another queue.
        self.assertEqual(figures.gpu(READING, {900})["gpu_3d"], 2.5)

    def test_every_dwm_is_added_and_nothing_of_the_application_is(self):
        found = figures.beside(READING, [900, 901])
        self.assertEqual(found, {"dwm_cpu": 31.5, "dwm_3d": 6.5, "dwm_copy": 0.25, "dwm_vram": 320.0, "dwm_shared": 10.0})

    def test_no_dwm_is_nothing(self):
        found = figures.beside(dict(READING, cpu=[]), [])
        self.assertEqual((found["dwm_cpu"], found["dwm_3d"], found["dwm_vram"]), (0, 0, 0.0))


class Told(unittest.TestCase):
    def run_of(self, app, run, **more):
        rec = {"cpu": 10.0, "ws": 100.0, "private": 200.0, "vram": 50.0, "gpu_shared": 4.0, "gpu_3d": 1.0,
               "gpu_copy": 0.0, "gpu_encode": 2.0, "switches": 500.0, "threads": 40.0, "handles": 900.0, "busiest": 3.0}
        return {"tag": "1080p", "app": app, "run": run, "rec": rec, "files": [], "close_ms": 200,
                "gate": {"calm": 6.0, "busy": 5.0, "seen": 3.1}, **more}

    def test_dwm_is_shown_for_the_base_and_the_candidate_alike(self):
        runs = [self.run_of("or", 1, rec_sys={"cpu": 9.0, "dwm_cpu": 30.0, "dwm_3d": 2.0, "dwm_vram": 310.0}),
                self.run_of("or", 2, rec_sys={"cpu": 9.0, "dwm_cpu": 32.0, "dwm_3d": 2.5, "dwm_vram": 312.0}),
                self.run_of("was", 1, rec_sys={"cpu": 9.0, "dwm_cpu": 40.0, "dwm_3d": 3.0, "dwm_vram": 300.0})]
        made = summarise.summary(runs)
        self.assertIn("| dwm.exe beside it, processor, % of one core | Open Record | 2 | 31.0 |", made)
        self.assertIn("| dwm.exe beside it, GPU memory, dedicated, MiB | Open Record | 2 | 311.0 |", made)
        self.assertIn("| dwm.exe beside it, GPU, 3D engine, % |", made)
        self.assertIn("| 1 | 40.0 |", made)

    def test_a_pass_older_than_the_figure_is_a_dash(self):
        made = summarise.summary([self.run_of("or", 1, rec_sys={"cpu": 9.0, "dwm_cpu": 30.0, "dwm_3d": 2.0})])
        self.assertIn("| dwm.exe beside it, GPU memory, dedicated, MiB | Open Record | 0 | – |", made)

    def test_presents_given_up_are_read_from_either_line(self):
        reader = dict((name, read) for name, _, _, read in summarise.TOLD)[
            "Preview pictures drawn and not presented, since launch (told by the application)"]
        own = self.run_of("or", 1, counts={"previews": [{"presents_not_taken": 0.0, "late_reads": 0.0},
                                                        {"presents_not_taken": 3.0, "late_reads": 1.0}]})
        self.assertEqual(reader(own), [3.0])
        recording = self.run_of("or", 2, counts={"recording": [{"encoded": 2400.0, "presents_not_taken": 0.0}]})
        self.assertEqual(reader(recording), [0.0])
        self.assertEqual(reader(self.run_of("obs", 1, counts={"lagged": 0})), [])


if __name__ == "__main__":
    unittest.main()

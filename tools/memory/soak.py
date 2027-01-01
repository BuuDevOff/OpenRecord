"""Does Open Record keep what it should give back? Three runs of a test copy.

Windows only. It starts the application the way the comparison with OBS
does (tools/bench/compare/compare.py: settings of its own under --work, the
clip playing on one display, the record shortcut), waits for the same calm,
and reads the counters Windows keeps for the process. It trims nothing.

  python soak.py --work DIR --openrecord openrecord.exe --clip CLIP
      --display DISPLAY3 --slots=X,Y/X,Y  cycles [N]
  ... hold [SECONDS] [--every S]
  ... snap
  ... launch [N]
  python soak.py --work DIR report

cycles  starts and stops a recording N times (100), and reads the memory,
        the handles and the threads at rest after each stop.
hold    records for SECONDS (7200) and reads them every S seconds (10).
snap    writes where the memory is at rest and while recording
        (regions.py), and what the recording added.
launch  starts it N times (5) with OPENRECORD_STARTUP_TRACE set to the
        moment it was asked for, and prints the times of each start: the
        window, the first answer to a message, and the steps the
        application says it went through.
report  the slope of each series already in DIR, without running anything.

Each run adds lines to DIR/soak.jsonl and ends with the slope of every
counter over the last four fifths of the run, the first fifth being left to
the caches that fill once. A run is flat when private bytes grow by less
than 1 MiB over those four fifths and handles and threads do not grow.
"""
import argparse
import json
import os
import sys
import time

_p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
_p.add_argument("--work", required=True)
_p.add_argument("--openrecord")
_p.add_argument("--clip")
_p.add_argument("--display", default="DISPLAY1")
_p.add_argument("--slots", default="0,0/0,900")
_p.add_argument("--every", type=float, default=10)
_p.add_argument("--calm", type=float, default=11)
_p.add_argument("--record-for", type=float, default=3, help="seconds each recording of `cycles` lasts")
_p.add_argument("what", choices=["cycles", "hold", "snap", "launch", "report"])
_p.add_argument("count", nargs="?", type=int)
A = _p.parse_args()
HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(os.path.abspath(A.work), "soak.jsonl")


def slope(rows, key):
    """Least squares over the last four fifths: growth over that span, and per step."""
    tail = rows[len(rows) // 5:]
    n = len(tail)
    if n < 3:
        return 0.0, 0.0
    xs = range(n)
    mx, my = (n - 1) / 2, sum(r[key] for r in tail) / n
    per = sum((x - mx) * (r[key] - my) for x, r in zip(xs, tail)) / sum((x - mx) ** 2 for x in xs)
    return per * (n - 1), per


def report(run=None):
    rows = [json.loads(line) for line in open(OUT)]
    runs = dict.fromkeys(r["run"] for r in rows)
    ok = True
    for name in runs if run is None else [run]:
        mine = [r for r in rows if r["run"] == name and "private" in r]
        if len(mine) < 3:
            continue
        unit = "cycle" if mine[0]["kind"] == "cycles" else "sample"
        span = mine[-1]["at"] - mine[len(mine) // 5]["at"]
        print(f"\n{name}: {len(mine)} {unit}s, the last four fifths cover {span:.0f} s")
        print(f"  {'counter':10} {'first':>9} {'fifth':>9} {'last':>9} {'growth':>9} {'per ' + unit:>12}")
        for key in ("private", "ws", "handles", "threads", "vram", "gdi", "user"):
            if key not in mine[0]:
                continue
            grown, per = slope(mine, key)
            print(f"  {key:10} {mine[0][key]:9.1f} {mine[len(mine)//5][key]:9.1f} {mine[-1][key]:9.1f} {grown:9.2f} {per:12.4f}")
            if key == "private" and grown >= 1.0 or key in ("handles", "threads") and grown >= 1.0:
                ok = False
        stops = [r["stop_ms"] for r in mine if r.get("stop_ms")]
        if stops:
            stops.sort()
            print(f"  stop key to file ready: median {stops[len(stops)//2]} ms, lowest {stops[0]}, highest {stops[-1]}, {len(stops)} stops")
        print("  flat" if ok else "  NOT flat: private bytes, handles or threads grow")
    return ok


if A.what == "report":
    sys.exit(0 if report() else 1)
if not (A.openrecord and A.clip):
    sys.exit("give --openrecord and --clip")

# The comparison's own launcher, settings and shortcuts, used as they are.
sys.argv = ["compare.py", "--work", A.work, "--openrecord", A.openrecord, "--against", A.openrecord,
            "--clip", A.clip, "--display", A.display, "--slots=" + A.slots, "--calm", str(A.calm), "start"]
sys.path.insert(0, os.path.join(HERE, "..", "bench", "compare"))
sys.path.insert(0, HERE)
sys.dont_write_bytecode = True
import ctypes  # noqa: E402

import compare as c  # noqa: E402
import psutil  # noqa: E402
import regions  # noqa: E402

RUN = time.strftime(f"{A.what}-%Y%m%d-%H%M%S")
T0 = time.perf_counter()
U = ctypes.WinDLL("user32")
K = ctypes.WinDLL("kernel32")
K.OpenProcess.restype = ctypes.c_void_p
U.GetGuiResources.argtypes = [ctypes.c_void_p, ctypes.c_uint]


def read(p, pdh, **more):
    m = p.memory_info()
    g = c.gpu(pdh.read(), {p.pid})
    h = ctypes.c_void_p(K.OpenProcess(0x0400, False, p.pid))
    gdi, user = U.GetGuiResources(h, 0), U.GetGuiResources(h, 1)
    K.CloseHandle(h)
    row = dict(run=RUN, kind=A.what, at=round(time.perf_counter() - T0, 2), private=round(m.private / 2**20, 2),
               ws=round(m.rss / 2**20, 2), handles=p.num_handles(), threads=p.num_threads(),
               vram=round(g["vram"], 1), gdi=gdi, user=user, **more)
    open(OUT, "a").write(json.dumps(row) + "\n")
    return row


def heap_list(name):
    """Ask a build made with `--features heap-sites` for the list of its heap; other builds say nothing."""
    prefix = os.path.join(os.path.abspath(A.work), "heap")
    open(prefix + ".ask", "w").write(name)
    for _ in range(50):
        time.sleep(0.1)
        if not os.path.exists(prefix + ".ask"):
            print(f"heap sites: {prefix}.{name}.txt")
            return regions.heap_regions(f"{prefix}.{name}.txt")
    os.remove(prefix + ".ask")
    return ()


def launches(n):
    """Start and close it `n` times, each start saying its steps."""
    for i in range(n):
        c.calm()
        os.environ["OPENRECORD_STARTUP_TRACE"] = str(int(time.time() * 1e6))
        r = c.launch("or")
        note_pids(app=c.APPS["or"]["p"].pid)
        os.environ.pop("OPENRECORD_STARTUP_TRACE")
        log = c.APPS["or"]["log"]
        closed = c.close("or")
        time.sleep(2)
        text = open(log, encoding="utf-8", errors="replace").read()
        at = text.find("startup trace")
        table = text[at:].split("\n\n")[0] if at >= 0 else "(no trace in the log)"
        row = dict(run=RUN, kind="launch", n=i, window_ms=r.get("window_ms"), answers_ms=r.get("answers_ms"), close_ms=closed)
        open(OUT, "a").write(json.dumps(dict(row, trace=table)) + "\n")
        print(json.dumps(row)); print(table, flush=True)


def note_pids(**pids):
    """Keep the process ids of this run in DIR/pids.json: whoever stops the run stops these too, by id.
    A player of the clip left alone stays full screen over a display."""
    path = os.path.join(os.path.abspath(A.work), "pids.json")
    known = json.load(open(path)) if os.path.exists(path) else {}
    known.update(pids)
    json.dump(known, open(path, "w"))


def main():
    note_pids(script=os.getpid(), player=None, app=None)
    c.calm()
    c.setup(1920, 1080, 12000)
    player = c.play()
    c.player = player
    note_pids(player=player.pid)
    if A.what == "launch":
        try: launches(A.count or 5)
        finally: c.clean(); player.kill()
        return True
    try:
        if A.what == "snap":
            os.environ["OPENRECORD_HEAP_SITES"] = os.path.join(os.path.abspath(A.work), "heap")
        launch = c.launch("or")
        c.top("or")
        p = c.APPS["or"]["p"]
        note_pids(app=p.pid)
        print(f"started pid {p.pid}, window in {launch.get('window_ms')} ms, log {c.APPS['or']['log']}", flush=True)
        pdh = c.Pdh()
        time.sleep(12)
        if A.what == "snap":
            rest = regions.snapshot(p.pid, heap_list("rest"))
            json.dump(rest, open(os.path.join(A.work, "regions-rest.json"), "w"))
            print("at rest"); regions.table(rest)
            r = c.start(["or"]); time.sleep(20)
            rec = regions.snapshot(p.pid, heap_list("recording"))
            json.dump(rec, open(os.path.join(A.work, "regions-recording.json"), "w"))
            print("\nrecording"); regions.table(rec)
            print("\nwhat the recording added"); regions.diff(rest, rec)
            c.stop(["or"], r); time.sleep(6)
            after = regions.snapshot(p.pid, heap_list("after"))
            json.dump(after, open(os.path.join(A.work, "regions-after.json"), "w"))
            print("\nwhat is left of it after the stop"); regions.diff(rest, after)
        elif A.what == "cycles":
            print(json.dumps(read(p, pdh, cycle=0)), flush=True)
            for n in range(1, (A.count or 100) + 1):
                r = c.start(["or"]); time.sleep(A.record_for); c.stop(["or"], r)
                f = r["or"]
                time.sleep(2.5)
                row = read(p, pdh, cycle=n, stop_ms=f.get("stop_ms"), missed=f.get("missed", 0))
                try: os.remove(f["file"])
                except OSError: pass
                if n % 10 == 0 or n < 4: print(json.dumps(row), flush=True)
        else:
            r = c.start(["or"]); end = time.perf_counter() + (A.count or 7200); n = 0
            while time.perf_counter() < end:
                time.sleep(A.every); n += 1
                row = read(p, pdh, sample=n)
                if n % 30 == 1: print(json.dumps(row), flush=True)
            c.stop(["or"], r)
            f = r["or"]; f.update(c.check(f["file"]))
            print("the file:", json.dumps({k: v for k, v in f.items() if k != "t"}), flush=True)
            try: os.remove(f["file"])
            except OSError: pass
        closed = c.close("or")
        print(f"closed in {closed} ms", flush=True)
    finally:
        c.clean()
        player.kill()
    return report(RUN) if A.what != "snap" else True


if __name__ == "__main__":
    sys.exit(0 if main() else 1)

"""What Open Record holds and where a start goes, read on a test copy.

Windows only. It starts the application the way the comparison with OBS
does (tools/bench/compare/compare.py: settings of its own under --work, the
clip playing on one display, the record shortcut) and waits at the same
gate: never beside another Open Record or OBS. It trims nothing. Whether
the memory grows over many recordings or a long one is the `cycles` and
`soak` steps of that comparison (docs/benchmarks/campaign/README.md), not
this.

  python inside.py --work DIR --openrecord openrecord.exe --clip CLIP
      --display DISPLAY3 --slots=X,Y/X,Y  snap
  ... launch [N]

snap    writes where the memory is at rest, while recording and after the
        stop (regions.py), and what the recording added and left. A build
        made with `--features heap-sites` also writes the list of its heap
        at each of the three (heap_sites.py names the code).
launch  starts it N times (5) with OPENRECORD_STARTUP_TRACE set to the
        moment it was asked for, and prints the times of each start: the
        window, the first answer to a message, and the steps the
        application says it went through.

Each run adds lines to DIR/inside.jsonl, and keeps the process ids it
started in DIR/pids.json: whoever stops a run stops those too, by id.
"""
import argparse
import json
import os
import sys
import time

_p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
_p.add_argument("--work", required=True)
_p.add_argument("--openrecord", required=True)
_p.add_argument("--clip", required=True)
_p.add_argument("--display", default="DISPLAY1")
_p.add_argument("--slots", default="0,0/0,900")
_p.add_argument("--calm", type=float, default=6)
_p.add_argument("what", choices=["snap", "launch"])
_p.add_argument("count", nargs="?", type=int)
A = _p.parse_args()
HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(os.path.abspath(A.work), "inside.jsonl")

# The comparison's own launcher, settings and shortcuts, used as they are.
sys.argv = ["compare.py", "--work", A.work, "--openrecord", A.openrecord, "--against", A.openrecord,
            "--clip", A.clip, "--display", A.display, "--slots=" + A.slots, "--calm", str(A.calm), "start"]
sys.path.insert(0, os.path.join(HERE, "..", "bench", "compare"))
sys.path.insert(0, HERE)
sys.dont_write_bytecode = True
import compare as c  # noqa: E402
import regions  # noqa: E402

RUN = time.strftime(f"{A.what}-%Y%m%d-%H%M%S")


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
        os.environ["OPENRECORD_HEAP_SITES"] = os.path.join(os.path.abspath(A.work), "heap")
        launch = c.launch("or")
        c.top("or")
        p = c.APPS["or"]["p"]
        note_pids(app=p.pid)
        print(f"started pid {p.pid}, window in {launch.get('window_ms')} ms, log {c.APPS['or']['log']}", flush=True)
        time.sleep(12)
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
        closed = c.close("or")
        print(f"closed in {closed} ms", flush=True)
    finally:
        c.clean()
        player.kill()
    return True


if __name__ == "__main__":
    sys.exit(0 if main() else 1)

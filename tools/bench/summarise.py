"""The tables of a campaign of tools/bench/compare/compare.py, as Markdown.

    python tools/bench/summarise.py WORK/results.jsonl                # to the screen
    python tools/bench/summarise.py WORK/results.jsonl --out FILE.md  # to a file
    python tools/bench/summarise.py WORK/results.jsonl --out FILE.md --check

For each scenario and application: the median, the 95th percentile, the
lowest and the highest of the passes, and their spread (highest minus
lowest, and that as a share of the median). Pass 0 of a scenario fills the
caches and is left out, as are the passes written with "busy" or "covered"
and the failed ones; how many were left out is said. A figure no pass holds is
shown as a dash, and the figures nothing gives today are listed at the end
with what would give them.

Standard library only. The same runs give the same bytes on every system.
Nothing here is rounded before the statistics are taken.
"""

import argparse
import json
import sys
from decimal import ROUND_HALF_UP, Decimal
from pathlib import Path

APPS = {"or": "Open Record", "was": "Open Record before", "obs": "OBS Studio"}

# Tag of the runs: title, what the passes are.
SCENARIOS = {
    "still": "1. At rest, a still picture on the captured display",
    "video": "2. At rest, the clip playing on the captured display",
    "minimised": "At rest, the window minimised",
    "1080p": "3. Recording 1920×1080 at 60 fps",
    "1440p": "4. Recording 2560×1440 at 60 fps",
    "2160p": "5. Recording 3840×2160 at 60 fps",
    "stream": "6. Streaming to a local receiver and recording at once",
    "canvases": "7. Multi-Canvas: the PC and the Mobile canvas recorded at once",
    "clips": "8. Instant Replay: the last 30 s kept ready, nothing recorded",
    "soak": "9. Stability: one long recording",
    "cycles": "10. Start and stop of a recording, many times in one session",
    "launch": "11. Launch (warm), and stop key to file ready",
    "launch-cold": "11. Launch (cold: the first since the computer started)",
    "start": "Launch alone (warm)",
    "both": "Both applications recording at once",
}
# Scenarios whose every pass counts: they have no pass 0.
WHOLE = {"soak", "cycles", "launch-cold"}


def rounded(value, decimals):
    """Halves go up, whatever the system."""
    return str(Decimal(repr(float(value))).quantize(Decimal(1).scaleb(-decimals), rounding=ROUND_HALF_UP))


def percentile(values, share):
    """Between the two nearest passes, in proportion (the usual reading of a percentile)."""
    ordered = sorted(values)
    place = (len(ordered) - 1) * share
    low = int(place)
    high = min(low + 1, len(ordered) - 1)
    return ordered[low] + (ordered[high] - ordered[low]) * (place - low)


def figures(values):
    """Median, 95th percentile, lowest, highest, spread and spread as a share of the median."""
    median = percentile(values, 0.5)
    low, high = min(values), max(values)
    share = 100 * (high - low) / median if median else None
    return {"n": len(values), "median": median, "p95": percentile(values, 0.95), "min": low, "max": high,
            "spread": high - low, "share": share}


def part(name, key):
    """A figure of one part of a pass: "idle" at rest, "rec" while recording."""
    return lambda run: [run[name][key]] if key in run.get(name, {}) else []


def of_files(key, scale=1.0, first=False):
    """A figure of the files of a pass; `first` keeps the long one only."""
    def read(run):
        files = [f for f in run.get("files", []) if "canvas" not in f]
        return [f[key] * scale for f in (files[:1] if first else files) if f.get(key) is not None]
    return read


def own(*path, scale=1.0):
    """A figure the application counted by itself, from its log (the last line of that kind)."""
    def read(run):
        at = run.get("counts", {})
        for key in path:
            if isinstance(at, list):
                at = at[-1] if at else {}
            at = at.get(key) if isinstance(at, dict) else None
            if at is None:
                return []
        return [at * scale] if isinstance(at, (int, float)) else []
    return read


def either(*readers):
    def read(run):
        for reader in readers:
            found = reader(run)
            if found:
                return found
        return []
    return read


def measured(name):
    """The figures taken from outside the process during one part of a pass."""
    return [
        ("Processor, every thread and child process", "% of one core", 1, part(name, "cpu")),
        ("Processor, busiest thread", "% of one core", 1, part(name, "busiest")),
        ("Thread wake-ups", "per second", 0, part(name, "switches")),
        ("Working set", "MiB", 1, part(name, "ws")),
        ("Private bytes", "MiB", 1, part(name, "private")),
        ("GPU memory, dedicated", "MiB", 1, part(name, "vram")),
        ("GPU memory, shared", "MiB", 1, part(name, "gpu_shared")),
        ("GPU, 3D engine", "%", 2, part(name, "gpu_3d")),
        ("GPU, Copy engine", "%", 2, part(name, "gpu_copy")),
        ("GPU, Video Encode engine", "%", 2, part(name, "gpu_encode")),
        ("Threads", "", 0, part(name, "threads")),
        ("Handles", "", 0, part(name, "handles")),
        # The desktop's compositor meanwhile: what the application no longer does must not be found here.
        ("dwm.exe beside it, processor", "% of one core", 1, part(name + "_sys", "dwm_cpu")),
        ("dwm.exe beside it, GPU, 3D engine", "%", 2, part(name + "_sys", "dwm_3d")),
        ("dwm.exe beside it, GPU memory, dedicated", "MiB", 1, part(name + "_sys", "dwm_vram")),
    ]


LAUNCH = [
    ("Launch to window shown", "ms", 0, lambda run: [run["launch"]["window_ms"]] if "window_ms" in run.get("launch", {}) else []),
    ("Launch to interface answering", "ms", 0, lambda run: [run["launch"]["answers_ms"]] if "answers_ms" in run.get("launch", {}) else []),
]
FILES = [
    ("Record key to file created", "ms", 0, of_files("created_ms")),
    ("Stop key to file finalised and let go", "ms", 0, of_files("stop_ms")),
    ("Frames lost in the file (gaps in its time stamps)", "frames", 0, of_files("lost_frames", first=True)),
    ("Frames equal to the one before in the file", "frames", 0, of_files("dup_frames", first=True)),
    ("Frames decoded from the file", "frames", 0, of_files("decoded", first=True)),
    ("Bit rate of the file", "Mb/s", 2, of_files("mbps", first=True)),
]
# Told by the application in its log, never measured from outside: shown apart.
TOLD = [
    ("Encode latency, median (told by the application)", "ms", 2,
     either(own("program", "encode_p50_us", scale=0.001), own("recording", "encode_p50_us", scale=0.001))),
    ("Encode latency, P95 (told by the application)", "ms", 2, own("program", "encode_p95_us", scale=0.001)),
    ("Encode latency, P99 (told by the application)", "ms", 2,
     either(own("program", "encode_p99_us", scale=0.001), own("recording", "encode_p99_us", scale=0.001))),
    ("Canvas pictures repeated (told by the application)", "frames", 0,
     either(own("program", "repeated"), own("recording", "repeated"))),
    ("Pictures not encoded (told by the application)", "frames", 0,
     either(own("program", "slots_skipped"), own("recording", "slots_skipped"), own("skipped"))),
    ("Pictures late in rendering (told by the application)", "frames", 0,
     either(own("program", "late"), own("recording", "late"), own("lagged"))),
    ("Preview pictures drawn and not presented, since launch (told by the application)", "frames", 0,
     either(own("previews", "presents_not_taken"), own("recording", "presents_not_taken"))),
    ("Time between two pictures, median (told by the application)", "ms", 3, own("frame_interval_ms", "median")),
    ("Time between two pictures, longest (told by the application)", "ms", 3, own("frame_interval_ms", "max")),
    ("Pictures within 2 % of their time (told by the application)", "%", 2, own("frame_interval_ms", "within_2_pct")),
    ("Time to render a picture, P99 (told by the application)", "ms", 3, own("render_ms", "p99")),
    ("Time to hand a picture to the encoder, P99 (told by the application)", "ms", 3, own("encode_submit_ms", "p99")),
]
STREAM = [
    ("Go-live press to 60 pictures received", "ms", 0, lambda run: [run["live_ms"]] if "live_ms" in run else []),
    ("Pictures received by the local receiver", "frames", 0, lambda run: [run["stream"]["frames"]] if "frames" in run.get("stream", {}) else []),
    ("Pictures dropped on the way (told by the application)", "frames", 0, either(own("stream", "dropped_frames"), own("dropped"))),
]
CLIPS = [
    ("Clip key to clip file let go", "ms", 0, lambda run: [c["save_ms"] for c in run.get("clips", []) if "save_ms" in c]),
    ("Length of the clip", "s", 1, lambda run: [c["seconds"] for c in run.get("clips", []) if "seconds" in c]),
    ("Clips that read back", "of 1", 0, lambda run: [float(bool(c.get("readable"))) for c in run.get("clips", [])]),
]
OTHER_CANVAS = [
    ("Stop key to every canvas's file let go", "ms", 0, lambda run: [f["stop_all_ms"] for f in run.get("files", []) if "stop_all_ms" in f]),
    ("Files written by one recording", "", 0, lambda run: [float(len(run["files"]))] if run.get("files") else []),
]
CYCLES = [
    ("Recordings made", "", 0, lambda run: [float(len(run["files"]))] if run.get("files") else []),
    ("Files that do not read back", "", 0, lambda run: [float(run["unreadable"])] if "unreadable" in run else []),
]
CLOSE = [("Close to process gone", "ms", 0, lambda run: [run["close_ms"]] if run.get("close_ms") is not None else [])]

RESTING = LAUNCH + measured("idle") + CLOSE
RECORDING = measured("rec") + FILES + TOLD
METRICS = {
    "still": RESTING,
    "video": RESTING,
    "minimised": RESTING,
    "1080p": RECORDING,
    "1440p": RECORDING,
    "2160p": RECORDING,
    "both": RECORDING,
    "stream": measured("rec") + STREAM + FILES + TOLD,
    "canvases": measured("rec") + OTHER_CANVAS + FILES + TOLD,
    "clips": measured("idle") + CLIPS,
    "soak": measured("rec") + FILES + TOLD,
    "cycles": CYCLES + FILES[:2],
    "launch": LAUNCH + FILES[:2] + CLOSE,
    "launch-cold": LAUNCH + FILES[:2] + CLOSE,
    "start": LAUNCH + CLOSE,
}
GROWING = (("ws", "Working set", "MiB"), ("private", "Private bytes", "MiB"), ("vram", "GPU memory, dedicated", "MiB"),
           ("gpu_shared", "GPU memory, shared", "MiB"), ("handles", "Handles", ""), ("threads", "Threads", ""))

MISSING = """## What no pass holds

| Figure | Open Record | OBS Studio | What would give it |
|---|---|---|---|
| Frame time P95 and P99 | not written anywhere a tool can read: the Stats panel alone shows them | neither: its profiler logs the shortest, the median and the longest time between two pictures and the share within 2 % of a sixtieth of a second, and the P99 of the time to render one | a line in Open Record's log when a pipeline stops (`frame_p95_us`, `frame_p99_us`), beside the encode latency it already writes |
| Encode latency | median, P95 and P99 of `program pipeline stopped`; no P95 when a recording has a pipeline of its own (`recording pipeline counts`) | not logged: only the time to hand a picture to the encoder | `encode_p95_us` in `recording pipeline counts`; nothing to do for OBS |
| Allocations per frame | counted in test builds only | not counted | a counting allocator behind an environment variable in a release build, its total written when a pipeline stops |
| Frames lost and repeated, as the application counts them | in its log | in its log, when not zero | – (the tables above count them in the file instead, the same way for both) |
| A second canvas | measured | none without a third-party plugin | – |
| Cold start | one pass per restart of the computer (`cold`) | the same | a restart: nothing else empties the file cache without touching what is measured |
"""


class Bad(Exception):
    pass


def load(paths):
    runs = []
    for path in paths:
        for number, line in enumerate(Path(path).read_text(encoding="utf-8").splitlines(), 1):
            if not line.strip():
                continue
            try:
                run = json.loads(line)
            except ValueError as error:
                raise Bad(f"{path}, line {number}: {error}") from error
            if "tag" not in run or "app" not in run:
                raise Bad(f"{path}, line {number}: no tag or no app")
            runs.append(run)
    return runs


def kept(runs, tag):
    """The passes of a scenario that count, by application, and how many were left out and why."""
    by_app, left = {}, {"pass 0": 0, "busy": 0, "covered": 0}
    for run in runs:
        if run["tag"] != tag:
            continue
        if "covered" in run:
            left["covered"] += 1
        elif "busy" in run:
            left["busy"] += 1
        elif tag not in WHOLE and not run.get("run"):
            left["pass 0"] += 1
        elif tag == "launch-cold" and not run.get("launch", {}).get("first_since_boot"):
            left["not the first launch since the computer started"] = left.get("not the first launch since the computer started", 0) + 1
        else:
            by_app.setdefault(run["app"], []).append(run)
    return by_app, left


def cell(value, decimals):
    return "–" if value is None else rounded(value, decimals)


def scenario(runs, tag):
    by_app, left = kept(runs, tag)
    lines = [f"## {SCENARIOS.get(tag, tag)}", ""]
    apps = [a for a in APPS if a in by_app] + [a for a in by_app if a not in APPS]
    said = ", ".join(f"{len(by_app[a])} of {APPS.get(a, a)}" for a in apps) or "none"
    out = ", ".join(f"{n} {why}" for why, n in left.items() if n)
    lines.append(f"Passes kept: {said}." + (f" Left out: {out}." if out else ""))
    builds = {a: sorted({str(r["build"]) for r in by_app[a] if r.get("build")}) for a in apps}
    if any(builds.values()):
        lines.append("Builds: " + "; ".join(f"{APPS.get(a, a)} {', '.join(b)}" for a, b in builds.items() if b) + ".")
    gates = sorted({(r["gate"].get("calm"), r["gate"].get("busy")) for a in apps for r in by_app[a] if r.get("gate")})
    if gates:
        lines.append("Gate: " + "; ".join(f"started under {c} % of the computer busy, redone above {b} %" for c, b in gates) + ".")
    lines += ["", "| Figure | Application | Passes | Median | P95 | Lowest | Highest | Spread |", "|---|---|---|---|---|---|---|---|"]
    for label, unit, decimals, read in METRICS.get(tag, []):
        name = f"{label}, {unit}" if unit else label
        for app in apps:
            values = [v for run in by_app[app] for v in read(run)]
            if not values:
                lines.append(f"| {name} | {APPS.get(app, app)} | 0 | – | – | – | – | – |")
                continue
            f = figures(values)
            share = f" ({rounded(f['share'], 0)} %)" if f["share"] is not None and f["spread"] else ""
            lines.append(f"| {name} | {APPS.get(app, app)} | {f['n']} | {cell(f['median'], decimals)} | {cell(f['p95'], decimals)} "
                         f"| {cell(f['min'], decimals)} | {cell(f['max'], decimals)} | {cell(f['spread'], decimals)}{share} |")
    grown = [(a, r) for a in apps for r in by_app[a] if r.get("growth")]
    if grown:
        per = grown[0][1]["growth"].get("per", "hour")
        lines += ["", f"Growth, by the least squares over the points of each pass, its beginning left out "
                      f"(first and last are the first and the last point kept):", "",
                  f"| Figure | Application | Pass | Growth per {per} | First | Last | Points |", "|---|---|---|---|---|---|---|"]
        for key, label, unit in GROWING:
            for app, run in grown:
                g = run["growth"]
                skip = g.get("skipped_s", g.get("skipped", 0))
                at = "t" if per == "hour" else "cycle"
                points = [p for p in run.get("series", []) if p.get(at, 0) - run["series"][0].get(at, 0) >= skip]
                if key not in g or not points:
                    continue
                lines.append(f"| {label}{', ' + unit if unit else ''} | {APPS.get(app, app)} | {run['run']} | {rounded(g[key], 2)} "
                             f"| {rounded(points[0][key], 1)} | {rounded(points[-1][key], 1)} | {len(points)} |")
    return lines + [""]


def summary(runs):
    tags = [t for t in SCENARIOS if any(r["tag"] == t for r in runs)]
    tags += sorted({r["tag"] for r in runs} - set(SCENARIOS) - {"failed"})
    lines = ["# Campaign summary", "",
             "Made by `tools/bench/summarise.py` from the passes of `tools/bench/compare/compare.py`; not written by hand.",
             "Figures marked \"told by the application\" come from its own log and are not measured the same way in both.", ""]
    for tag in tags:
        lines += scenario(runs, tag)
    failed = [r for r in runs if r["tag"] == "failed"]
    if failed:
        lines += ["## Passes that failed three times", ""]
        lines += [f"- {r.get('what', '?')}, {APPS.get(r['app'], r['app'])}: {r.get('why', '')}" for r in failed] + [""]
    return "\n".join(lines) + "\n" + MISSING


def main(arguments=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("results", nargs="+", help="results.jsonl of one or more work folders")
    parser.add_argument("--out", help="the Markdown file to write; the screen without it")
    parser.add_argument("--check", action="store_true", help="exit 1 when --out is not what the results give")
    options = parser.parse_args(arguments)
    try:
        made = summary(load(options.results))
    except (Bad, OSError) as error:
        print(f"summarise: {error}", file=sys.stderr)
        return 2
    if not options.out:
        sys.stdout.reconfigure(encoding="utf-8")
        sys.stdout.write(made)
        return 0
    out = Path(options.out)
    if options.check:
        if not out.exists() or out.read_text(encoding="utf-8") != made:
            print(f"summarise: {out} is stale", file=sys.stderr)
            return 1
        return 0
    out.write_text(made, encoding="utf-8", newline="\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())

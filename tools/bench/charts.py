"""Draw the charts and tables of the comparison with OBS Studio.

The raw runs in docs/benchmarks/obs-2026-12-24 and obs-2026-12-31 are the only source
of the numbers. This script writes the SVG files of docs/assets/benchmarks
and fills the generated blocks of docs/benchmarks.md and README.md (between
`<!-- generated:<name> -->` and `<!-- end:<name> -->`). The text around the
blocks is written by hand and stays as it is.

    python tools/bench/charts.py          # write every file
    python tools/bench/charts.py --check  # exit 1 when one is stale

Standard library only. The same runs give the same bytes on every system.
To publish new runs, change RUNS and SERIES below. The passes of 2026-12-31
(PASSES) compare two builds of Open Record and OBS Studio in tables of their
own.
"""

import argparse
import base64
import json
import statistics
import sys
from decimal import ROUND_HALF_UP, Decimal
from html import escape
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RUNS = ROOT / "docs/benchmarks/obs-2026-12-24"
ASSETS = ROOT / "docs/assets/benchmarks"
LOGO = ASSETS / "logo-72.png"
APPS = {"or": "Open Record", "obs": "OBS Studio"}

# Name: file, tag of its runs, Open Record build kept (None for all of
# them), fewest runs of each application, picture size, whether its
# processor figures may be used. Those of results.jsonl come from the tick
# times of Windows, which miss or double loads this small.
SERIES = {
    # The passes of 2026-12-31, ten runs of each application: what the chart
    # and the first table show. Their file is in the folder of those runs.
    "recording": ("../obs-2026-12-31/results.jsonl", "1080p", "a747f05a", 10, "1920x1080", True),
    "start": ("../obs-2026-12-31/results.jsonl", "1080p", "a747f05a", 10, "1920x1080", True),
    # The runs of 2026-12-24, kept below as they were.
    "start-24": ("results.jsonl", "start", None, 6, None, False),
    "recording-24": ("results-cycles.jsonl", "1080p-cycles", "after", 3, "1920x1080", True),
    "earlier": ("results.jsonl", "1080p", None, 4, "1920x1080", False),
    "both": ("results.jsonl", "both", None, 3, "1920x1080", False),
    "2160p": ("results.jsonl", "2160p", None, 3, "3840x2160", False),
}

# Name: label, unit, decimals, where the values are in a run.
METRICS = {
    "cpu": ("Processor", "% of one core", 1, ("rec", "cpu")),
    "ws": ("Memory (working set)", "MiB", 0, ("rec", "ws")),
    "private": ("Memory (private bytes)", "MiB", 0, ("rec", "private")),
    "vram": ("Video memory", "MiB", 0, ("rec", "vram")),
    "gpu_3d": ("GPU, 3D engine", "%", 1, ("rec", "gpu_3d")),
    "gpu_encode": ("GPU, encode engine", "%", 1, ("rec", "gpu_encode")),
    "idle_cpu": ("Processor, idle", "% of one core", 1, ("idle", "cpu")),
    "idle_ws": ("Memory (working set), idle", "MiB", 0, ("idle", "ws")),
    "idle_private": ("Memory (private bytes), idle", "MiB", 0, ("idle", "private")),
    "idle_vram": ("Video memory, idle", "MiB", 0, ("idle", "vram")),
    "window": ("Launch to window shown", "ms", 0, ("launch", "window_ms")),
    "answers": ("Launch to window answering", "ms", 0, ("launch", "answers_ms")),
    "close": ("Close to process gone", "ms", 0, ("close_ms",)),
    "created": ("Record key to file created", "ms", 0, ("files", "created_ms")),
    "stop": ("Stop key to file ready", "ms", 0, ("files", "stop_ms")),
    "lost": ("Recording time lost between the keys", "ms", 0, ("files", "lost_ms")),
}

RECORDING = ("recording", ("cpu", "ws", "private", "vram", "gpu_3d"))
# (heading, series, metrics) of each chart.
CHARTS = {
    "obs-comparison": (
        ("While recording", *RECORDING),
        ("Starting and stopping", "start", ("window",)),
        (None, "recording", ("stop",)),
    ),
    "obs-summary": (
        ("While recording", "recording", ("cpu", "ws", "vram")),
        ("Starting", "start", ("window",)),
    ),
}
THEMES = {
    "light": dict(surface="#ffffff", edge="#d1d9e0", ink="#1f2328", muted="#59636e", **{"or": "#7c3aed", "obs": "#7d8792"}),
    "dark": dict(surface="#0d1117", edge="#3d444d", ink="#f0f6fc", muted="#9198a1", **{"or": "#8b5cf6", "obs": "#7d8590"}),
}
IDLE = ("idle_cpu", "idle_ws", "idle_private", "idle_vram")
LATENCY = ("created", "stop", "lost")


class Bad(Exception):
    """The runs cannot give the figure asked of them."""


def rounded(value, digits):
    """`value` as text, halves away from zero, so 0.5 reads 1."""
    step = Decimal(1).scaleb(-digits)
    return str(Decimal(str(value)).quantize(step, ROUND_HALF_UP))


def load(series):
    """The runs of a series by application, checked against each other."""
    file, tag, build, fewest, size, _ = SERIES[series]
    lines = (RUNS / file).read_text(encoding="utf-8").splitlines()
    runs = {app: [] for app in APPS}
    for run in map(json.loads, filter(str.strip, lines)):
        # Run 0 of a series fills the caches of the system.
        # Nor does a run during which the rest of the computer was busy count,
        # nor one of an application this page does not compare.
        if run["tag"] != tag or run["run"] == 0 or "busy" in run or run["app"] not in APPS:
            continue
        if run["app"] == "or" and build and run.get("build") != build:
            continue
        runs[run["app"]].append(run)
    for app, found in runs.items():
        if len(found) < fewest:
            raise Bad(f"{series}: {len(found)} runs of {APPS[app]}, {fewest} expected")
        for run in found:
            for made in run.get("files", []):
                have = (made["codec"], made["size"], made["fps"])
                if have != ("h264", size, "60/1"):
                    raise Bad(f"{series}: a recording of {APPS[app]} is {have}")
    return runs


def values(runs, metric):
    path = METRICS[metric][3]
    found = []
    for run in runs:
        if path[0] == "files":
            got = [made.get(path[1]) for made in run.get("files", [])]
        else:
            got = run
            for key in path:
                got = got.get(key) if got else None
            got = [got]
        if not got or any(type(v) not in (int, float) or v < 0 for v in got):
            raise Bad(f"{metric}: missing or impossible in run {run['run']} of {run['app']}")
        found += got
    return found


def compare(series, metric):
    """Median, lowest and highest of both applications, and what to say of them."""
    if METRICS[metric][3][-1] == "cpu" and not SERIES[series][5]:
        raise Bad(f"{series}: its processor figures come from tick times")
    runs = load(series)
    side = {}
    for app in APPS:
        v = values(runs[app], metric)
        side[app] = (statistics.median(v), min(v), max(v))
    ours, obs = side["or"], side["obs"]
    side["overlap"] = ours[1] <= obs[2] and obs[1] <= ours[2]
    side["difference"] = difference(ours[0], obs[0], METRICS[metric][1])
    return side


def difference(ours, obs, unit):
    """Open Record against OBS, which is the baseline: (OBS - ours) / OBS."""
    # The runs hold decimal numbers: 3.55 - 2.90 is 0.65, not 0.6499.
    ours, obs = Decimal(str(ours)), Decimal(str(obs))
    word = "less" if ours < obs else "more"
    percent = ""
    if obs > 0:
        percent = rounded(abs(obs - ours) / obs * 100, 0)
        percent = f"{percent} % {word}" if percent != "0" else "same"
    if not unit.startswith("%"):
        return percent
    points = f"{rounded(abs(obs - ours), 1)} points {word}"
    # A share of a figure this small says more than was measured.
    return f"{points} ({percent})" if obs >= 5 and percent != "same" else points


def amount(value, metric):
    _, unit, digits, _ = METRICS[metric]
    text = rounded(value, digits)
    return f"{text} %" if unit.startswith("%") else f"{text} {unit}"


def table(series, metrics):
    rows = ["| Metric | Open Record | OBS Studio | Difference |", "|---|---|---|---|"]
    for name, metric in ((s, m) for s, group in zip(series, metrics) for m in group):
        got = compare(name, metric)
        label, unit, digits, _ = METRICS[metric]
        cells = []
        for app in APPS:
            middle, low, high = got[app]
            cells.append(f"{amount(middle, metric)} ({rounded(low, digits)}–{rounded(high, digits)})")
        label += ", of one core" if unit == "% of one core" else ""
        said = got["difference"] + ("; ranges overlap" if got["overlap"] else "")
        rows.append(f"| {label} | {cells[0]} | {cells[1]} | {said} |")
    return "\n".join(rows)


# The passes of 2026-12-31: Open Record before a change and after it, and OBS
# Studio, each in its turn. Block: tag of its runs, part of a run, metrics.
PASSES = ROOT / "docs/benchmarks/obs-2026-12-31/results.jsonl"
PASS_APPS = {"was": "Open Record before", "or": "Open Record after", "obs": "OBS Studio"}
PASS_BLOCKS = {
    "passes-rest": ("video", "idle", ("cpu", "ws", "private", "vram", "gpu_3d")),
    "passes-recording": ("1080p", "rec", ("cpu", "ws", "private", "vram", "gpu_3d", "gpu_encode")),
}


def passes(block):
    """Median (lowest–highest) of each application over the runs of a block."""
    tag, part, metrics = PASS_BLOCKS[block]
    runs = {app: [] for app in PASS_APPS}
    lines = PASSES.read_text(encoding="utf-8").splitlines()
    for run in map(json.loads, filter(str.strip, lines)):
        # A run during which the rest of the computer was busy says nothing.
        if run["tag"] == tag and run["run"] > 0 and "busy" not in run:
            runs[run["app"]].append(run)
    if min(map(len, runs.values())) < 10:
        raise Bad(f"{block}: fewer than 10 runs of an application")
    said = ", ".join(f"{len(found)} runs of {PASS_APPS[app]}" for app, found in runs.items())
    rows = [f"{said}.", "", "| Metric | " + " | ".join(PASS_APPS.values()) + " |", "|---|---|---|---|"]
    for metric in metrics:
        label, unit, digits, _ = METRICS[metric]
        digits = max(digits, 1)
        cells = []
        for found in runs.values():
            v = [run[part][metric] for run in found]
            if any(type(x) not in (int, float) or x < 0 for x in v):
                raise Bad(f"{block}: {metric} missing or impossible")
            middle = rounded(statistics.median(v), digits)
            cells.append(f"{middle} ({rounded(min(v), digits)}–{rounded(max(v), digits)})")
        label += f", {unit}" if unit != "%" else ", %"
        rows.append(f"| {label} | " + " | ".join(cells) + " |")
    return "\n".join(rows)


def counts(series):
    runs = load(series)
    return f"{len(runs['or'])} runs of Open Record, {len(runs['obs'])} of OBS Studio"


# --- the picture

WIDTH, LEFT, BARS, RIGHT = 560, 24, 122, 84


def svg(chart, theme):
    c = THEMES[theme]
    out, y = [], 0

    def text(x, y, said, size, ink="ink", weight=400, anchor="start"):
        out.append(
            f'<text x="{x}" y="{y}" font-size="{size}" font-weight="{weight}" '
            f'fill="{c[ink]}" text-anchor="{anchor}">{escape(said)}</text>'
        )

    logo = base64.b64encode(LOGO.read_bytes()).decode()
    out.append(f'<image x="{LEFT}" y="20" width="36" height="36" href="data:image/png;base64,{logo}"/>')
    text(70, 36, "Open Record and OBS Studio 32.2.2", 17, weight=600)
    text(70, 55, "1080p60 recording, NVENC H.264. Lower is better in every row.", 13, "muted")
    y = 74
    for heading, series, metrics in CHARTS[chart]:
        if heading:
            out.append(f'<path d="M{LEFT} {y}H{WIDTH - LEFT}" stroke="{c["edge"]}"/>')
            text(LEFT, y + 24, heading, 13, "muted", 600)
            y += 34
        for metric in metrics:
            got = compare(series, metric)
            label, unit, _, _ = METRICS[metric]
            said = got["difference"] + (", ranges overlap" if got["overlap"] else "")
            text(LEFT, y + 16, label, 15, weight=600)
            text(WIDTH - LEFT, y + 16, said, 13, "muted", anchor="end")
            # Every row starts at zero and has a scale of its own.
            scale = (WIDTH - BARS - RIGHT) / max(got["or"][2], got["obs"][2])
            for app, top in (("or", y + 25), ("obs", y + 43)):
                middle, low, high = (round(v * scale, 1) for v in got[app])
                text(LEFT, top + 11.5, APPS[app], 13, "muted")
                r = min(4, middle / 2)
                out.append(
                    f'<path d="M{BARS} {top}h{round(middle - r, 1)}q{r} 0 {r} {r}v{14 - 2 * r}'
                    f'q0 {r} -{r} {r}H{BARS}z" fill="{c[app]}"/>'
                )
                a, b, mid = round(BARS + low, 1), round(BARS + high, 1), top + 7
                if b - a >= 3:
                    out.append(
                        f'<path d="M{a} {mid}H{b}M{a} {mid - 3}v6M{b} {mid - 3}v6" '
                        f'stroke="{c["surface"]}" stroke-width="4" fill="none"/>'
                        f'<path d="M{a} {mid}H{b}M{a} {mid - 3}v6M{b} {mid - 3}v6" '
                        f'stroke="{c["ink"]}" stroke-width="1.5" fill="none"/>'
                    )
                text(round(max(b, BARS + middle) + 8, 1), top + 12, amount(got[app][0], metric), 14, weight=600)
            y += 70
    out.append(f'<path d="M{LEFT} {y}H{WIDTH - LEFT}" stroke="{c["edge"]}"/>')
    text(LEFT, y + 21, "Medians; thin lines run from the lowest run to the highest. Processor: % of one core.", 12, "muted")
    text(LEFT, y + 38, "One computer, ten runs of each, 2026-12-31. Each row starts at zero, on its own scale.", 12, "muted")
    height = y + 54
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{WIDTH}" height="{height}" '
        f'viewBox="0 0 {WIDTH} {height}" role="img" aria-labelledby="t" '
        "font-family=\"-apple-system,BlinkMacSystemFont,'Segoe UI','Noto Sans',Helvetica,Arial,sans-serif\">\n"
        f'<title id="t">{escape(alt(chart))}</title>\n'
        f'<rect x="0.5" y="0.5" width="{WIDTH - 1}" height="{height - 1}" rx="8" '
        f'fill="{c["surface"]}" stroke="{c["edge"]}"/>\n' + "\n".join(out) + "\n</svg>\n"
    )


def alt(chart):
    said = []
    for _, series, metrics in CHARTS[chart]:
        for metric in metrics:
            got = compare(series, metric)
            said.append(
                f"{METRICS[metric][0].lower().replace('gpu', 'GPU').replace('3d', '3D')} "
                f"{amount(got['or'][0], metric)} against {amount(got['obs'][0], metric)}"
            )
    return "Open Record against OBS Studio 32.2.2, 1080p60 recording: " + "; ".join(said) + "."


def picture(chart, folder):
    return "\n".join(
        (
            '<p align="center">',
            "  <picture>",
            f'    <source media="(prefers-color-scheme: dark)" srcset="{folder}/{chart}-dark.svg" />',
            f'    <img src="{folder}/{chart}-light.svg" width="640" alt="{escape(alt(chart))}" />',
            "  </picture>",
            "</p>",
        )
    )


def blocks():
    """The generated blocks of each document."""
    return {
        ROOT / "README.md": {"obs-summary": picture("obs-summary", "docs/assets/benchmarks")},
        ROOT / "docs/benchmarks.md": {
            "obs-chart": picture("obs-comparison", "assets/benchmarks"),
            "obs-table": table(("recording", "start", "recording"), (RECORDING[1] + ("gpu_encode",), ("window",), ("stop",))),
            "obs-start": f"{counts('start-24')}.\n\n" + table(("start-24",), (("window", "answers", "close"),)),
            "obs-idle": f"{counts('recording-24')}.\n\n" + table(("recording-24",), (IDLE + LATENCY,)),
            "obs-recording-24": f"{counts('recording-24')}.\n\n" + table(("recording-24",), (RECORDING[1] + ("gpu_encode", "stop"),)),
            "obs-earlier": f"{counts('earlier')}.\n\n" + table(("earlier",), (RECORDING[1][1:] + ("gpu_encode",) + IDLE[1:] + LATENCY,)),
            "obs-both": f"{counts('both')}.\n\n" + table(("both",), (RECORDING[1][1:] + ("gpu_encode",) + LATENCY,)),
            "obs-2160p": f"{counts('2160p')}.\n\n" + table(("2160p",), (RECORDING[1][1:] + ("gpu_encode",) + LATENCY,)),
            **{block: passes(block) for block in PASS_BLOCKS},
        },
    }


def filled(text, name, body):
    start, end = f"<!-- generated:{name} -->", f"<!-- end:{name} -->"
    if text.count(start) != 1 or text.count(end) != 1 or text.index(start) > text.index(end):
        raise Bad(f"the block {name} is not there once")
    before, rest = text.split(start)
    return f"{before}{start}\n{body}\n{end}{rest.split(end)[1]}"


def outputs():
    made = {ASSETS / f"{chart}-{theme}.svg": svg(chart, theme) for chart in CHARTS for theme in THEMES}
    for path, found in blocks().items():
        text = path.read_text(encoding="utf-8")
        for name, body in found.items():
            text = filled(text, name, body)
        made[path] = text
    return made


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--check", action="store_true", help="write nothing; exit 1 when a file is stale")
    check = parser.parse_args().check
    try:
        made = outputs()
    except (Bad, KeyError, OSError, ValueError) as error:
        sys.exit(f"charts: {type(error).__name__}: {error}")
    stale = [p for p, text in made.items() if not p.exists() or p.read_text(encoding="utf-8") != text]
    for path in stale:
        name = path.relative_to(ROOT).as_posix()
        if check:
            print(f"stale: {name}")
        else:
            path.write_text(made[path], encoding="utf-8", newline="\n")
            print(f"wrote {name}")
    if check and stale:
        sys.exit("run: python tools/bench/charts.py")


if __name__ == "__main__":
    main()

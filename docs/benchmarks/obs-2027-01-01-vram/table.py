"""The tables of README.md, from results.jsonl: python table.py [results.jsonl]

Median, 95th percentile and lowest-highest of the runs that were not busy,
for each application ("was": Open Record before, "or": after, "obs"), at
rest ("video": 30 s with the clip playing) and while recording ("1080p":
40 s). Dedicated and shared video memory are the bytes Windows counts for the
process (GPU Process Memory); the engines are the busiest one of each kind.
"""
import json, statistics as st, sys, os

rows = [json.loads(l) for l in open(sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.dirname(__file__), 'results.jsonl'))]
FIELDS = [('vram', 'Dedicated video memory, MiB'), ('gpu_shared', 'Shared video memory, MiB'), ('gpu_3d', '3D engine, %'),
          ('gpu_copy', 'Copy engine, %'), ('gpu_encode', 'Encode engine, %'), ('cpu', 'Processor, % of a core'),
          ('ws', 'Working set, MiB'), ('private', 'Private bytes, MiB')]


def p95(v):
    v = sorted(v)
    return v[min(len(v) - 1, int(round(0.95 * (len(v) - 1) + 0.4999)))]


def cell(v):
    return f'{st.median(v):.1f}, {p95(v):.1f} ({min(v):.1f}-{max(v):.1f})' if v else '-'


for tag, part in (('video', 'idle'), ('1080p', 'rec')):
    apps = [a for a in ('was', 'or', 'obs') if any(r['tag'] == tag and r['app'] == a for r in rows)]
    good = {a: [r for r in rows if r['tag'] == tag and r['app'] == a and r['run'] > 0 and 'busy' not in r] for a in apps}
    print(f"\n{tag}: median, 95th percentile (lowest-highest); " + ', '.join(f'{len(good[a])} runs of {a}' for a in apps) + '\n')
    print('| | ' + ' | '.join(apps) + ' |\n|---|' + '---|' * len(apps))
    for key, name in FIELDS:
        print(f'| {name} | ' + ' | '.join(cell([r[part][key] for r in good[a] if part in r]) for a in apps) + ' |')
    if tag == '1080p':
        for key, name in (('lost_ms', 'Recording shorter than asked, ms'), ('stop_ms', 'Stop to file ready, ms'), ('mbps', 'Rate of the file, Mb/s')):
            print(f'| {name} | ' + ' | '.join(cell([f[key] for r in good[a] for f in r.get('files', []) if f.get(key) is not None]) for a in apps) + ' |')
        print('| Frames of the 40 s file | ' + ' | '.join(cell([r['files'][0]['frames'] for r in good[a] if r.get('files')]) for a in apps) + ' |')

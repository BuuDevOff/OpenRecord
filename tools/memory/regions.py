"""Where the memory of a running process is, read from outside it.

Windows only, Python 3 with nothing to install. It reads; it changes
nothing in the process, and it never asks Windows to trim anything.

  python regions.py PID                 the table
  python regions.py PID --json OUT      the table, and every region in OUT
  python regions.py PID --heap LIST     the table, the heap told from the rest
  python regions.py --diff A.json B.json   what B has that A had not

Private bytes are what the process committed for itself alone; the working
set is what of all its memory is in RAM now. The table says both, by kind:

  image      the program and its libraries (their written pages are private)
  mapped     files and shared sections
  stack      thread stacks: the committed part, not the reserve
  heap N     the Windows heaps, the process heap first (Rust allocates there)
  other      every other private allocation: graphics driver, Direct3D,
             buffers asked straight from Windows

A heap is known by the list the process keeps of them; its segments and
its large blocks are followed when it is of the older kind. The newer kind
(the segment heap) keeps its memory in allocations this cannot follow from
outside: they count as `other` unless `--heap LIST` names a list written by
a build made with `--features heap-sites` (inside.py's `snap` passes it).
Allocations are named by who made them only
when that is a heap or a stack: for the rest, `--diff` between a snapshot
at rest and one while recording shows what a recording adds, by size.
"""
import collections
import ctypes as C
import ctypes.wintypes as W
import json
import os
import sys

K = C.WinDLL("kernel32", use_last_error=True)
P = C.WinDLL("psapi")
N = C.WinDLL("ntdll")
MIB = 2.0**20
PAGE = 4096


class MBI(C.Structure):
    _fields_ = [
        ("base", C.c_void_p), ("abase", C.c_void_p), ("aprot", W.DWORD), ("pid", W.WORD),
        ("size", C.c_size_t), ("state", W.DWORD), ("prot", W.DWORD), ("type", W.DWORD),
    ]


class WSX(C.Structure):
    _fields_ = [("va", C.c_void_p), ("attr", C.c_size_t)]


class PBI(C.Structure):
    _fields_ = [("status", C.c_void_p), ("peb", C.c_void_p), ("a", C.c_void_p * 2),
                ("pid", C.c_void_p), ("parent", C.c_void_p)]


class TBI(C.Structure):
    _fields_ = [("status", C.c_void_p), ("teb", C.c_void_p), ("pid", C.c_void_p),
                ("tid", C.c_void_p), ("affinity", C.c_void_p), ("prio", W.LONG), ("base", W.LONG)]


class TE32(C.Structure):
    _fields_ = [("size", W.DWORD), ("use", W.DWORD), ("tid", W.DWORD), ("pid", W.DWORD),
                ("pri", W.LONG), ("delta", W.LONG), ("flags", W.DWORD)]


K.OpenProcess.restype = C.c_void_p
K.OpenThread.restype = C.c_void_p
K.CloseHandle.argtypes = [C.c_void_p]
K.VirtualQueryEx.argtypes = [C.c_void_p, C.c_void_p, C.c_void_p, C.c_size_t]
K.VirtualQueryEx.restype = C.c_size_t
K.ReadProcessMemory.argtypes = [C.c_void_p, C.c_void_p, C.c_void_p, C.c_size_t, C.c_void_p]
K.CreateToolhelp32Snapshot.restype = C.c_void_p
K.Thread32First.argtypes = K.Thread32Next.argtypes = [C.c_void_p, C.c_void_p]
K.GetThreadDescription.argtypes = [C.c_void_p, C.POINTER(C.c_wchar_p)]
P.GetMappedFileNameW.argtypes = [C.c_void_p, C.c_void_p, C.c_wchar_p, W.DWORD]
P.QueryWorkingSetEx.argtypes = [C.c_void_p, C.c_void_p, W.DWORD]
N.NtQueryInformationProcess.argtypes = [C.c_void_p, C.c_int, C.c_void_p, C.c_ulong, C.c_void_p]
N.NtQueryInformationThread.argtypes = [C.c_void_p, C.c_int, C.c_void_p, C.c_ulong, C.c_void_p]


def heap_regions(path):
    """Where the regions of the process heap start, as a build made with `--features heap-sites` lists them."""
    return {int(p[1], 16) for p in (line.split() for line in open(path)) if len(p) >= 2 and p[0] == "region"}


def snapshot(pid, known=()):
    """Every committed region of `pid`, each with its kind and what of it is in RAM.

    `known`: addresses known to be in the process heap (see `heap_regions`), for the heaps
    whose own lists this cannot follow from outside."""
    h = C.c_void_p(K.OpenProcess(0x0410, False, pid))
    if not h:
        sys.exit(f"cannot open process {pid}")

    def read(at, n):
        b = C.create_string_buffer(n)
        got = C.c_size_t()
        ok = K.ReadProcessMemory(h, C.c_void_p(at), b, n, C.byref(got))
        return b.raw if ok and got.value == n else None

    def ptr(at):
        b = read(at, 8)
        return int.from_bytes(b, "little") if b else 0

    regions = []
    reserved = collections.Counter()
    at = 0
    m = MBI()
    while K.VirtualQueryEx(h, C.c_void_p(at), C.byref(m), C.sizeof(m)):
        if m.state == 0x1000:
            regions.append(dict(base=m.base or 0, size=m.size, type=m.type, prot=m.prot, abase=m.abase or 0))
        elif m.state == 0x2000:
            reserved[m.abase or 0] += m.size
        at = (m.base or 0) + m.size
        if at >= 0x7FFFFFFF0000:
            break

    # Thread stacks, from the block Windows keeps for each thread.
    stacks = {}
    snap = C.c_void_p(K.CreateToolhelp32Snapshot(4, 0))
    e = TE32()
    e.size = C.sizeof(e)
    ok = K.Thread32First(snap, C.byref(e))
    while ok:
        if e.pid == pid:
            t = C.c_void_p(K.OpenThread(0x0840, False, e.tid))
            if t:
                i = TBI()
                if N.NtQueryInformationThread(t, 0, C.byref(i), C.sizeof(i), None) == 0 and i.teb:
                    top, low, bottom = ptr(i.teb + 8), ptr(i.teb + 0x10), ptr(i.teb + 0x1478)
                    name = C.c_wchar_p()
                    K.GetThreadDescription(t, C.byref(name))
                    stacks[bottom] = dict(tid=e.tid, name=name.value or "", reserve=top - bottom, touched=top - low)
                K.CloseHandle(t)
        ok = K.Thread32Next(snap, C.byref(e))
    K.CloseHandle(snap)

    # The heaps, from the list the process keeps; each one's segments and
    # large blocks are allocations of their own.
    heap_of = {}
    heaps = []
    b = PBI()
    if N.NtQueryInformationProcess(h, 0, C.byref(b), C.sizeof(b), None) == 0 and b.peb:
        raw = read(b.peb + 0xE8, 4)
        count = int.from_bytes(raw, "little") if raw else 0
        table = ptr(b.peb + 0xF0)
        for n in range(min(count, 256)):
            heap = ptr(table + 8 * n)
            sig = read(heap + 0x10, 4)
            kind = {b"\xee\xff\xee\xff": "nt", b"\xee\xdd\xee\xdd": "segment"}.get(sig, "?")
            heaps.append(dict(index=n, base=heap, kind=kind))
            heap_of[heap] = n
            if kind != "nt":
                continue
            for head, back in ((heap + 0x120, 0x18), (heap + 0x110, 0)):
                entry = ptr(head)
                seen = 0
                while entry and entry != head and seen < 100000:
                    heap_of.setdefault(entry - back, n)
                    entry = ptr(entry)
                    seen += 1
    abases = {r["abase"] for r in regions}
    for r in regions:
        if any(r["base"] <= a < r["base"] + r["size"] for a in known):
            heap_of.setdefault(r["abase"], 0)
    heap_of = {a: n for a, n in heap_of.items() if a in abases}
    # A large block starts 0x40 into its allocation: find those by the page.
    for a, n in list(heap_of.items()):
        heap_of[a & ~0xFFFF] = n

    names = {}

    def name_of(abase):
        if abase not in names:
            buf = C.create_unicode_buffer(600)
            names[abase] = os.path.basename(buf.value) if P.GetMappedFileNameW(h, C.c_void_p(abase), buf, 600) else ""
        return names[abase]

    for r in regions:
        n = r["size"] // PAGE
        arr = (WSX * n)()
        for i in range(n):
            arr[i].va = r["base"] + i * PAGE
        P.QueryWorkingSetEx(h, arr, C.sizeof(arr))
        r["ws"] = sum(1 for x in arr if x.attr & 1) * PAGE
        r["ws_private"] = sum(1 for x in arr if x.attr & 1 and not (x.attr >> 15) & 1) * PAGE
        a = r["abase"]
        if r["type"] == 0x1000000:
            r["kind"] = "image"
            r["name"] = name_of(a)
            # Written pages of an image are the process's own.
            r["private"] = r["size"] if r["prot"] & 0xFF in (0x04, 0x08, 0x40, 0x80) else 0
        elif r["type"] == 0x40000:
            r["kind"] = "mapped"
            r["name"] = os.path.splitext(name_of(a))[1].lower() or "(section)"
            r["private"] = 0
        else:
            r["private"] = r["size"]
            if a in stacks:
                r["kind"], r["name"] = "stack", stacks[a]["name"] or "(no name)"
            elif a in heap_of:
                r["kind"], r["name"] = f"heap {heap_of[a]}", ""
            else:
                r["kind"], r["name"] = "other", ""
    K.CloseHandle(h)
    return dict(pid=pid, regions=regions, stacks=list(stacks.values()), heaps=heaps,
                reserved=sum(reserved.values()))


def allocations(snap, kind=None):
    """Committed bytes, bytes in RAM and region count of each private allocation."""
    out = {}
    for r in snap["regions"]:
        if not r["private"] or r["kind"] in ("image",) or (kind and r["kind"] != kind):
            continue
        a = out.setdefault(r["abase"], dict(abase=r["abase"], kind=r["kind"], committed=0, ws=0, regions=0))
        a["committed"] += r["private"]
        a["ws"] += r["ws"]
        a["regions"] += 1
    return out


def table(snap):
    ws = collections.Counter()
    priv = collections.Counter()
    for r in snap["regions"]:
        k = r["kind"]
        if k == "image":
            k = "image: openrecord.exe" if r["name"].lower() == "openrecord.exe" else "image: libraries"
        ws[k] += r["ws"]
        priv[k] += r["private"]
    print(f"process {snap['pid']}: private {sum(priv.values())/MIB:.1f} MiB committed, "
          f"working set {sum(ws.values())/MIB:.1f} MiB, {snap['reserved']/MIB:.0f} MiB reserved and not committed")
    print(f"  {'kind':26} {'private':>9} {'in RAM':>9}")
    for k, v in sorted(priv.items(), key=lambda x: -max(x[1], ws[x[0]])):
        print(f"  {k:26} {v/MIB:9.1f} {ws[k]/MIB:9.1f}")
    st = snap["stacks"]
    print(f"threads {len(st)}: stacks reserve {sum(s['reserve'] for s in st)/MIB:.0f} MiB, "
          f"touched {sum(s['touched'] for s in st)/MIB:.2f} MiB")
    by = collections.Counter()
    touched = collections.Counter()
    for s in st:
        by[s["name"] or "(no name)"] += 1
        touched[s["name"] or "(no name)"] += s["touched"]
    print("  by name: " + ", ".join(f"{n} x{c} ({touched[n]//1024} KiB)" for n, c in by.most_common()))
    libs = collections.Counter()
    libs_ws = collections.Counter()
    for r in snap["regions"]:
        if r["kind"] == "image":
            libs[r["name"]] += r["private"]
            libs_ws[r["name"]] += r["ws"]
    print("libraries with the most in RAM (private written pages, in RAM), MiB:")
    for n, v in libs_ws.most_common(14):
        print(f"  {n:34} {libs[n]/MIB:7.1f} {v/MIB:7.1f}")
    other = sorted(allocations(snap, "other").values(), key=lambda a: -a["committed"])
    print("the largest allocations that are neither heap nor stack (committed, in RAM), MiB:")
    print("  " + ", ".join(f"{a['committed']/MIB:.1f}/{a['ws']/MIB:.1f}" for a in other[:24]))
    sizes = collections.Counter()
    for a in other:
        c = a["committed"]
        sizes[">=8 MiB" if c >= 8 << 20 else "1-8 MiB" if c >= 1 << 20 else "64 KiB-1 MiB" if c >= 1 << 16 else "<64 KiB"] += c
    print("  by size of allocation: " + ", ".join(f"{k} {v/MIB:.1f}" for k, v in sizes.items()))


def diff(a, b):
    """What `b` committed that `a` had not, by kind; and the new allocations by size."""
    A, B = allocations(a), allocations(b)
    grown = collections.Counter()
    ws = collections.Counter()
    new = []
    for base, x in B.items():
        was = A.get(base, dict(committed=0, ws=0))
        d = x["committed"] - was["committed"]
        if d or x["ws"] != was["ws"]:
            k = x["kind"] + (" (new allocation)" if base not in A else " (grown)")
            grown[k] += d
            ws[k] += x["ws"] - was["ws"]
        if base not in A and x["kind"] == "other":
            new.append(x)
    for base, x in A.items():
        if base not in B:
            grown[x["kind"] + " (freed)"] -= x["committed"]
            ws[x["kind"] + " (freed)"] -= x["ws"]
    img = lambda s: (sum(r["private"] for r in s["regions"] if r["kind"] == "image"),
                     sum(r["ws"] for r in s["regions"] if r["kind"] in ("image", "mapped")))
    grown["image and mapped"] = img(b)[0] - img(a)[0]
    ws["image and mapped"] = img(b)[1] - img(a)[1]
    print(f"  {'kind':34} {'private':>9} {'in RAM':>9}   (MiB, second minus first)")
    for k, v in sorted(grown.items(), key=lambda x: -abs(x[1])):
        print(f"  {k:34} {v/MIB:9.1f} {ws[k]/MIB:9.1f}")
    print(f"  {'total':34} {sum(grown.values())/MIB:9.1f} {sum(ws.values())/MIB:9.1f}")
    new.sort(key=lambda x: -x["committed"])
    print("new allocations that are neither heap nor stack (committed/in RAM, MiB):")
    print("  " + ", ".join(f"{x['committed']/MIB:.1f}/{x['ws']/MIB:.1f}" for x in new[:40]))
    print(f"threads: {len(a['stacks'])} then {len(b['stacks'])}")


if __name__ == "__main__":
    if len(sys.argv) >= 4 and sys.argv[1] == "--diff":
        diff(json.load(open(sys.argv[2])), json.load(open(sys.argv[3])))
    elif len(sys.argv) >= 2 and sys.argv[1].isdigit():
        heap = heap_regions(sys.argv[sys.argv.index("--heap") + 1]) if "--heap" in sys.argv else ()
        s = snapshot(int(sys.argv[1]), heap)
        table(s)
        if "--json" in sys.argv:
            json.dump(s, open(sys.argv[sys.argv.index("--json") + 1], "w"))
    else:
        sys.exit(__doc__)

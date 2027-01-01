"""Which code holds the heap of Open Record: the lists of a build made with
`--features heap-sites`, named from its symbols.

Windows only. The build writes a list each time a file asks for one
(`OPENRECORD_HEAP_SITES=PREFIX`, then a name in `PREFIX.ask`): inside.py's
`snap` asks for `rest` and `recording`. Build it with the symbols kept:

  CARGO_PROFILE_RELEASE_DEBUG=line-tables-only CARGO_PROFILE_RELEASE_STRIP=none
      cargo build --release -p openrecord-desktop --features heap-sites

  python heap_sites.py openrecord.exe PREFIX.rest.txt [--top 40] [--frames 6]
  python heap_sites.py openrecord.exe PREFIX.rest.txt --diff PREFIX.recording.txt
  python heap_sites.py openrecord.exe PREFIX.rest.txt --by crate

Each site is the bytes its blocks hold now, as they were asked for (the
sixteen bytes the build adds to each are not counted), the blocks, and the
code: the frames of the allocator, of the standard library and of the
containers are passed over, then `--frames` callers are shown. `--by crate`
adds the sites up by the crate of that first caller, `--by function` by the
caller itself. `--whole` passes nothing over and gives each frame its line:
for the one site a list has named.
"""
import collections
import ctypes as C
import os
import re
import sys

MIB = 2.0**20
SKIP = re.compile(
    r"^(alloc::|core::|std::|hashbrown|__rust|__rdl|__rg_|openrecord_telemetry::heap_sites|"
    r"<alloc::|<core::|<std::|<hashbrown|smallvec|<smallvec|bytes::|<bytes::|indexmap|<indexmap|"
    r"serde|<serde|RtlCapture|BaseThreadInitThunk|RtlUserThreadStart)")


class SI(C.Structure):
    _fields_ = [("size", C.c_uint32), ("ti", C.c_uint32), ("r", C.c_uint64 * 2), ("i", C.c_uint32),
                ("sz", C.c_uint32), ("mod", C.c_uint64), ("fl", C.c_uint32), ("v", C.c_uint64),
                ("a", C.c_uint64), ("reg", C.c_uint32), ("sc", C.c_uint32), ("tag", C.c_uint32),
                ("nl", C.c_uint32), ("ml", C.c_uint32), ("nm", C.c_wchar * 1000)]


class LINE(C.Structure):
    _fields_ = [("size", C.c_uint32), ("key", C.c_void_p), ("line", C.c_uint32), ("file", C.c_wchar_p),
                ("address", C.c_uint64)]


# `--whole`: every frame of a site, with its line, nothing passed over.
WHOLE = "--whole" in sys.argv


class Names:
    """Function names of the program's own addresses, from the .pdb beside it."""

    def __init__(self, exe, base):
        self.d = C.WinDLL("dbghelp")
        self.h = C.c_void_p(0xF00D)
        self.base = base
        self.d.SymSetOptions(0x2 | 0x10)
        self.d.SymInitializeW.argtypes = [C.c_void_p, C.c_wchar_p, C.c_int]
        self.d.SymLoadModuleExW.argtypes = [C.c_void_p, C.c_void_p, C.c_wchar_p, C.c_wchar_p, C.c_uint64,
                                           C.c_uint32, C.c_void_p, C.c_uint32]
        self.d.SymLoadModuleExW.restype = C.c_uint64
        self.d.SymFromAddrW.argtypes = [C.c_void_p, C.c_uint64, C.c_void_p, C.c_void_p]
        self.d.SymInitializeW(self.h, os.path.dirname(os.path.abspath(exe)), False)
        size = os.path.getsize(exe)
        self.end = base + max(size * 2, 1 << 28)
        if not self.d.SymLoadModuleExW(self.h, None, os.path.abspath(exe), None, base, size, None, 0):
            sys.exit("the symbols of the program could not be loaded")
        self.cache = {}

    def of(self, a):
        if a not in self.cache:
            name = "(a library)"
            if self.base <= a < self.end:
                b = SI()
                b.size = 88
                b.ml = 1000
                d = C.c_uint64()
                name = b.nm if self.d.SymFromAddrW(self.h, a, C.byref(d), C.byref(b)) else "(a library)"
                name = re.sub(r"::h[0-9a-f]{16}$", "", name)
            if WHOLE and name != "(a library)":
                line = LINE()
                line.size = C.sizeof(LINE)
                moved = C.c_uint32()
                if self.d.SymGetLineFromAddrW64(self.h, C.c_uint64(a), C.byref(moved), C.byref(line)):
                    name += f"  ({os.path.basename(line.file or '')}:{line.line})"
            self.cache[a] = name
        return self.cache[a]


def read(path):
    lines = open(path).read().split("\n")
    base = int(lines[0].split()[1], 16)
    sites = []
    for line in lines[1:]:
        p = line.split()
        if p and p[0] == "heap":
            h = dict(zip(p[1::2], map(int, p[2::2])))
            print(f"the process heap, every user together: {h['committed']/MIB:.1f} MiB committed in its regions "
                  f"and {h['large']/MIB:.1f} MiB in large blocks outside them, "
                  f"{h['busy']/MIB:.1f} MiB in {h['busy_blocks']} blocks in use "
                  f"(16 bytes of each are this build's own), {h['overhead']/MIB:.1f} MiB of heap overhead, "
                  f"{h['free']/MIB:.1f} MiB free inside it")
        elif p and p[0] == "region":
            continue
        elif len(p) >= 3:
            sites.append((int(p[0]), int(p[1]), int(p[2]), tuple(int(x, 16) for x in p[3:])))
    return base, sites


def callers(names, frames, n):
    """The first `n` frames past the allocator, the standard library and the containers."""
    named = [names.of(a) for a in frames]
    if WHOLE:
        return tuple(named)
    i = 0
    while i < len(named) and (SKIP.match(named[i]) or named[i] == "(a library)"):
        i += 1
    out = named[i:i + n] or named[-n:]
    return tuple(out)


def crate(name):
    m = re.match(r"<?(?:impl |dyn )?([A-Za-z0-9_]+)", name)
    return m.group(1) if m else name


def main():
    a = sys.argv[1:]
    if len(a) < 2:
        sys.exit(__doc__)
    opt = lambda k, d: a[a.index(k) + 1] if k in a else d
    top, depth, by = int(opt("--top", 40)), int(opt("--frames", 6)), opt("--by", None)
    base, sites = read(a[1])
    names = Names(a[0], base)
    held = collections.Counter()
    blocks = collections.Counter()
    for live, n, _made, frames in sites:
        key = callers(names, frames, depth)
        held[key] += live
        blocks[key] += n
    title = f"{os.path.basename(a[1])}: {sum(held.values())/MIB:.1f} MiB in {sum(blocks.values())} blocks"
    if "--diff" in a:
        base2, sites2 = read(opt("--diff", None))
        names2 = Names(a[0], base2) if base2 != base else names
        # Second minus first.
        first, first_blocks = held, blocks
        held, blocks = collections.Counter(), collections.Counter()
        for live, n, _made, frames in sites2:
            key = callers(names2, frames, depth)
            held[key] += live
            blocks[key] += n
        total2 = sum(held.values())
        for key in set(first) | set(held):
            held[key] -= first.get(key, 0)
            blocks[key] -= first_blocks.get(key, 0)
        title = (f"{os.path.basename(opt('--diff', ''))} minus {os.path.basename(a[1])}: "
                 f"{(total2 - sum(first.values()))/MIB:+.1f} MiB")
    if by:
        grouped = collections.Counter()
        grouped_blocks = collections.Counter()
        for key, v in held.items():
            k = crate(key[0]) if by == "crate" else key[0]
            grouped[(k,)] += v
            grouped_blocks[(k,)] += blocks[key]
        held, blocks = grouped, grouped_blocks
    print(title)
    rows = sorted(held.items(), key=lambda x: -abs(x[1]))
    shown = 0
    for key, v in rows[:top]:
        if v == 0:
            continue
        shown += v
        print(f"{v/MIB:9.2f} MiB {blocks[key]:8d} blocks  {key[0][:150]}")
        for f in key[1:]:
            print(f"{'':32}{f[:150]}")
    print(f"{(sum(held.values()) - shown)/MIB:9.2f} MiB in the {max(0, len(rows) - top)} other sites")


if __name__ == "__main__":
    main()

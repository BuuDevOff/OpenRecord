"""Write the dependency and licence matrix from Cargo.lock.

Fills the generated blocks of docs/licensing/dependency-license-matrix.md
(between `<!-- generated:<name> -->` and `<!-- end:<name> -->`) and writes
docs/licensing/dependencies.csv. The text around the blocks is written by
hand and stays as it is.

    python tools/licensing/matrix.py          # write both files
    python tools/licensing/matrix.py --check  # exit 1 when they are stale

Only `cargo metadata`, `cargo tree` and `cargo deny list` are read, all
offline and with the lockfile locked: nothing is compiled or downloaded.
The rules are in "How the matrix is made" of the document.
"""

import argparse
import csv
import hashlib
import io
import json
import re
import subprocess
import sys
from collections import Counter, defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
DOC = ROOT / "docs/licensing/dependency-license-matrix.md"
CSV = ROOT / "docs/licensing/dependencies.csv"

# The targets of deny.toml, with the names the document gives them.
TARGETS = {
    "win-x64": "x86_64-pc-windows-msvc",
    "win-arm64": "aarch64-pc-windows-msvc",
    "linux-x64": "x86_64-unknown-linux-gnu",
    "linux-arm64": "aarch64-unknown-linux-gnu",
    "mac-x64": "x86_64-apple-darwin",
    "mac-arm64": "aarch64-apple-darwin",
}
SYSTEMS = {
    "Windows": ("win-x64", "win-arm64"),
    "Linux": ("linux-x64", "linux-arm64"),
    "macOS": ("mac-x64", "mac-arm64"),
}
# The crates whose artifacts reach users.
SHIPPED = ("openrecord-desktop", "openrecord-cli", "openrecord-virtual-camera-source")

KINDS = ("linked", "proc-macro", "build", "native", "dev", "not built")
KIND_NAMES = {"native": "build (native macOS host)"}
CSV_KINDS = {"native": "build-native-host", "not built": "not-built"}

# The allow-list of deny.toml, the fewest duties for a binary first.
KEEP_ORDER = (
    "MIT",
    "ISC",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "Zlib",
    "CC0-1.0",
    "Apache-2.0",
    "Apache-2.0 WITH LLVM-exception",
    "Unicode-3.0",
    "MPL-2.0",
)
TREE_LINE = re.compile(r"^(\d+)([A-Za-z_][\w-]*) v(\S+)(.*)\|(.*)$")


def run(*command):
    """The standard output of `command`, run from the repository root."""
    done = subprocess.run(
        command, cwd=ROOT, capture_output=True, encoding="utf-8", check=False
    )
    if done.returncode != 0:
        sys.exit(f"{' '.join(command)} failed:\n{done.stderr}")
    return done.stdout


def metadata(triple=None):
    command = ["cargo", "metadata", "--format-version", "1", "--offline", "--locked"]
    if triple:
        command += ["--filter-platform", triple]
    return json.loads(run(*command))


class Tree:
    """The crates of one `cargo tree`, its edges and its direct dependencies."""

    def __init__(self, triple, edges, packages=()):
        command = ["cargo", "tree", "--offline", "--locked", "-e", edges]
        command += ["--target", triple, "--prefix", "depth", "--format", "{p}|{l}"]
        for package in packages:
            command += ["-p", package]
        self.crates = set()
        self.children = defaultdict(set)
        self.direct = defaultdict(set)
        stack = []
        for line in run(*command).splitlines():
            if not line.strip():
                continue
            found = TREE_LINE.match(line)
            if not found:
                sys.exit(f"cargo tree printed a line this script cannot read: {line}")
            depth = int(found[1])
            key = (found[2], found[3])
            # Workspace crates are printed with their path. So are the copies
            # of other people's crates in vendor/, which stay third parties.
            path = re.search(r"\((?!proc-macro|\*)([^)]*[\\/][^)]*)\)", found[4])
            ours = path is not None and not re.search(r"[\\/]vendor[\\/][^\\/]+$", path[1])
            del stack[depth:]
            if not ours:
                self.crates.add(key)
                if stack:
                    parent, parent_ours = stack[-1]
                    if parent_ours:
                        self.direct[key].add(parent[0])
                    else:
                        self.children[parent].add(key)
            stack.append((key, ours))

    def reached(self, start):
        seen, waiting = set(), [start]
        while waiting:
            crate = waiting.pop()
            if crate not in seen:
                seen.add(crate)
                waiting += self.children[crate]
        return seen


def alternatives(expression):
    """An SPDX expression as a list of alternatives, each a set of ids."""
    tokens = re.findall(r"\(|\)|[^\s()]+", expression.replace("/", " OR "))
    position = 0

    def either():
        nonlocal position
        found = both()
        while position < len(tokens) and tokens[position] == "OR":
            position += 1
            found = found + both()
        return found

    def both():
        nonlocal position
        found = one()
        while position < len(tokens) and tokens[position] == "AND":
            position += 1
            right = one()
            found = [a | b for a in found for b in right]
        return found

    def one():
        nonlocal position
        token = tokens[position]
        position += 1
        if token == "(":
            found = either()
            position += 1
            return found
        if position < len(tokens) and tokens[position] == "WITH":
            token = f"{token} WITH {tokens[position + 1]}"
            position += 2
        return [frozenset([token])]

    return either()


def kept(expression):
    """The licences kept of an expression: the allow-listed alternative with
    the fewest duties, or an empty set when none is allow-listed."""
    allowed = [a for a in alternatives(expression) if all(i in KEEP_ORDER for i in a)]
    return min(
        allowed,
        key=lambda a: sorted((KEEP_ORDER.index(i) for i in a), reverse=True),
        default=frozenset(),
    )


class Matrix:
    def __init__(self):
        self.lock = {}
        for package in metadata()["packages"]:
            self.lock[(package["name"], package["version"])] = package
        self.kinds = defaultdict(dict)  # crate -> target -> kind
        self.via = defaultdict(set)  # crate -> direct dependencies
        self.workspace_tree = {}
        self.linked_direct = defaultdict(set)
        self.linked_reach = defaultdict(set)
        denied = json.loads(run("cargo", "deny", "--offline", "list", "-f", "json", "-l", "crate"))
        self.in_deny = {
            tuple(name.split(" ")[:2]) for name in denied if "crates.io" in name or "/vendor/" in name
        }
        self.parents = defaultdict(set)
        for target, triple in TARGETS.items():
            self.read(target, triple)

    def read(self, target, triple):
        linked = Tree(triple, "normal,no-proc-macro", SHIPPED)
        shipped = Tree(triple, "normal,build", SHIPPED)
        built = Tree(triple, "normal,build")
        everything = Tree(triple, "normal,build,dev")
        self.workspace_tree[target] = len(built.crates)
        if built.crates != shipped.crates:
            extra = sorted(f"{n} {v}" for n, v in built.crates - shipped.crates)
            print(f"note: {target}: built outside what ships: {', '.join(extra)}")
        meta = metadata(triple)
        ours = set(meta["workspace_members"])
        names = {p["id"]: (p["name"], p["version"]) for p in meta["packages"]}
        present = {names[p["id"]] for p in meta["packages"] if p["id"] not in ours}
        kinds = {}
        for crate in present:
            if crate in linked.crates:
                kind = "linked"
            elif crate in built.crates:
                kind = "proc-macro" if self.is_proc_macro(crate) else "build"
            elif crate in everything.crates:
                kind = "dev"
            else:
                kind = "not built"
            kinds[crate] = kind
        if target.startswith("mac"):
            for crate in self.native_build(meta, names, built.crates):
                if kinds.get(crate) in ("not built", "dev") and crate in self.in_deny:
                    kinds[crate] = "native"
        for crate, kind in kinds.items():
            self.kinds[crate][target] = kind
        for tree, wanted in (
            (linked, ("linked",)),
            (shipped, ("proc-macro", "build")),
            (everything, ("proc-macro", "build", "dev")),
        ):
            for direct in tree.direct:
                for crate in tree.reached(direct):
                    if kinds.get(crate) in wanted and (
                        tree is not everything or not self.via[crate] or crate in tree.direct
                    ):
                        self.via[crate].add(direct)
        for direct, declared in linked.direct.items():
            self.linked_direct[direct] |= declared
            self.linked_reach[direct] |= linked.reached(direct)
        for node in meta["resolve"]["nodes"]:
            for dep in node["deps"]:
                self.parents[names[dep["pkg"]]].add(names[node["id"]][0])

    def is_proc_macro(self, crate):
        return any("proc-macro" in t["kind"] for t in self.lock[crate]["targets"])

    @staticmethod
    def native_build(meta, names, built):
        """Crates a build-dependency with a platform condition brings on a
        host of the target itself."""
        nodes = {node["id"]: node for node in meta["resolve"]["nodes"]}
        waiting = []
        for node in nodes.values():
            if names[node["id"]] in built:
                for dep in node["deps"]:
                    if any(k["kind"] == "build" and k["target"] for k in dep["dep_kinds"]):
                        waiting.append(dep["pkg"])
        seen = set()
        while waiting:
            package = waiting.pop()
            if package in seen:
                continue
            seen.add(package)
            for dep in nodes[package]["deps"]:
                if any(k["kind"] in (None, "build") for k in dep["dep_kinds"]):
                    waiting.append(dep["pkg"])
        return {names[package] for package in seen}

    def licence(self, crate):
        return self.lock[crate]["license"] or "(licence file)"

    def kind(self, crate):
        return min(self.kinds[crate].values(), key=KINDS.index)

    def crates(self, *kinds):
        return sorted(c for c in self.kinds if self.kind(c) in kinds)

    def where(self, crate):
        """The targets where the strongest kind applies, others in brackets."""
        by_kind = defaultdict(list)
        for target, kind in self.kinds[crate].items():
            by_kind[kind].append(target)
        strongest = self.kind(crate)
        text = named_targets(by_kind.pop(strongest))
        others = [
            f"{KIND_NAMES.get(kind, kind)} on {named_targets(by_kind[kind])}"
            for kind in KINDS
            if kind in by_kind and kind != "not built"
        ]
        return f"{text} ({'; '.join(others)})" if others else text

    def pulled(self, crate):
        names = sorted({name for name, _ in self.via[crate]})
        if any(crate == direct for direct in self.via[crate]):
            names = ["direct"] + [name for name in names if name != crate[0]]
        elif not names:
            names = sorted(self.parents[crate])
        more = f", +{len(names) - 4}" if len(names) > 4 else ""
        return ", ".join(names[:4]) + more


def named_targets(targets):
    targets = set(targets)
    if len(targets) == len(TARGETS):
        return "all six"
    parts = []
    for system, pair in SYSTEMS.items():
        there = [t for t in pair if t in targets]
        if len(there) == 2:
            parts.append(system)
        elif there:
            parts.append(f"{system} {there[0].split('-')[1]}")
    return ", ".join(parts)


def table(header, rows, align=None):
    align = align or ["---"] * len(header)
    lines = ["| " + " | ".join(header) + " |", "|" + "|".join(align) + "|"]
    lines += ["| " + " | ".join(str(cell) for cell in row) + " |" for row in rows]
    return "\n".join(lines)


def numbers(count):
    return ["---"] + ["---:"] * count


def crate_table(matrix, crates):
    if not crates:
        return "None."
    return table(
        ["Crate", "Version", "Licence (declared)", "Kind", "Targets", "Pulled in by"],
        [
            [
                name,
                version,
                f"`{matrix.licence((name, version))}`",
                KIND_NAMES.get(matrix.kind((name, version)), matrix.kind((name, version))),
                matrix.where((name, version)),
                matrix.pulled((name, version)),
            ]
            for name, version in crates
        ],
    )


def blocks(matrix):
    linked = matrix.crates("linked")
    everything = matrix.crates(*KINDS)
    built = matrix.crates("linked", "proc-macro", "build", "native", "dev")
    ours = [c for c, p in matrix.lock.items() if p["source"] is None]
    third = [c for c, p in matrix.lock.items() if p["source"] is not None]
    per_target = {
        t: Counter(k[t] for k in matrix.kinds.values() if t in k) for t in TARGETS
    }

    def has(crate, licence):
        return any(licence in part for a in alternatives(matrix.licence(crate)) for part in a)

    gpl = [c for c in everything if has(c, "GPL")]
    gpl_only = [
        c for c in third if all(any("GPL" in i for i in a) for a in alternatives(matrix.licence(c)))
    ]
    gpl_lock = [c for c in third if has(c, "GPL") and c not in matrix.kinds]
    out = {}

    lock_hash = hashlib.sha256(
        (ROOT / "Cargo.lock").read_bytes().replace(b"\r\n", b"\n")
    ).hexdigest()
    keeps = {c: kept(matrix.licence(c)) for c in linked}
    unkept = [c for c in built if not kept(matrix.licence(c))]
    counts = ", ".join(f"{per_target[t]['linked']} on {t}" for t in TARGETS)

    def listed(crates):
        return ", ".join(f"`{n}` {v}" for n, v in crates) or "none"

    apache = [c for c in linked if any(i.startswith("Apache") for i in keeps[c])]
    out["summary"] = "\n".join(
        [
            f"- Made from the `Cargo.lock` whose SHA-256 is `{lock_hash[:16]}…` "
            "(line ends as LF).",
            f"- It holds {len(matrix.lock)} packages: {len(ours)} workspace crates and "
            f"{len(third)} third-party crates, {len(built)} of them built for at least one of "
            "the six targets.",
            f"- **{len(linked)} third-party crates are linked** into what ships on at least one "
            f"target: {counts}.",
            f"- Crates whose only licence is a GPL, LGPL or AGPL one: {listed(gpl_only)}. Crates "
            f"of the six targets that offer one beside another licence: {listed(gpl)}.",
            f"- Built crates with no licence of the `deny.toml` allow-list: {listed(unkept)}.",
            "- Linked crates under MPL-2.0: "
            f"{listed([c for c in linked if 'MPL-2.0' in keeps[c]])}.",
            f"- {len(apache)} linked crates keep Apache-2.0 whatever the choice, "
            f"{sum('Unicode-3.0' in k for k in keeps.values())} keep Unicode-3.0.",
        ]
    )

    out["counts"] = table(
        ["Set", "Third-party crates", "Command"],
        [
            ["`Cargo.lock`", len(third), "`cargo metadata` without a platform filter"],
            ["Union over the six targets", len(everything), "`cargo metadata --filter-platform`"],
            ["Built for at least one target", len(built), "`cargo tree`, and the build crates of a native macOS host"],
            ["Linked on at least one target", len(linked), "`cargo tree -e normal,no-proc-macro` on the three shipped crates"],
            ["cargo-deny's graph", len(matrix.in_deny), "`cargo deny list`"],
        ],
        ["---", "---:", "---"],
    )
    out["per-target"] = table(
        ["Target", "In `cargo metadata`", "Linked", "Proc-macro", "Build", "Build, native macOS host", "Dev only", "Not built"],
        [
            [t, sum(per_target[t].values())] + [per_target[t][k] or 0 for k in KINDS]
            for t in TARGETS
        ]
        + [
            ["At least one target", len(everything)]
            + [len(matrix.crates(k)) for k in KINDS]
        ],
        numbers(7),
    )
    not_checked = [
        c for c in matrix.crates("linked", "proc-macro", "build", "native") if c not in matrix.in_deny
    ]
    out["coverage"] = (
        "Linked and build-time crates that `cargo deny check licenses` does not see: "
        f"{listed(not_checked)}."
    )

    expressions = defaultdict(Counter)
    for crate in everything:
        expressions[matrix.licence(crate)][matrix.kind(crate)] += 1
    out["expressions"] = table(
        ["Licence expression (as declared)", "Linked", "Proc-macro", "Build", "Build, native macOS host", "Dev", "Not built", "Total"],
        [
            [f"`{e}`"] + [c[k] or "" for k in KINDS] + [sum(c.values())]
            for e, c in sorted(expressions.items(), key=lambda i: (-sum(i[1].values()), i[0]))
        ]
        + [
            ["**Total**"]
            + [f"**{len(matrix.crates(k))}**" for k in KINDS]
            + [f"**{len(everything)}**"]
        ],
        numbers(7),
    )

    rows = []
    for licence in KEEP_ORDER:
        there = [c for c in linked if licence in keeps[c]]
        if there:
            rows.append(
                [licence]
                + [sum(matrix.kinds[c].get(t) == "linked" for c in there) for t in TARGETS]
                + [len(there)]
            )
    rows.append(
        ["**Linked crates**"]
        + [f"**{per_target[t]['linked']}**" for t in TARGETS]
        + [f"**{len(linked)}**"]
    )
    out["kept"] = table(["Licence kept", *TARGETS, "Union"], rows, numbers(7))
    out["kept-other"] = table(
        ["Crate", "Version", "Declared", "Kept", "Targets", "Pulled in by"],
        [
            [n, v, f"`{matrix.licence((n, v))}`", " AND ".join(sorted(keeps[(n, v)])), matrix.where((n, v)), matrix.pulled((n, v))]
            for n, v in linked
            if keeps[(n, v)] != {"MIT"}
        ],
    )

    def of(test):
        return crate_table(matrix, [c for c in everything if test(c)])

    out["gpl"] = crate_table(matrix, gpl)
    out["gpl-lock"] = (
        "In `Cargo.lock` but in none of the six targets, crates that offer a GPL-family "
        f"licence beside another: {listed(gpl_lock)}."
    )
    out["outside"] = of(
        lambda c: any(i not in KEEP_ORDER for a in alternatives(matrix.licence(c)) for i in a)
    )
    out["mpl"] = of(lambda c: has(c, "MPL"))
    out["apache"] = of(lambda c: any(i.startswith("Apache") for i in kept(matrix.licence(c))))
    out["unicode"] = of(lambda c: has(c, "Unicode"))
    out["cc0"] = of(lambda c: has(c, "CC0"))
    out["zlib"] = of(lambda c: has(c, "Zlib"))
    out["and-with"] = of(lambda c: re.search(r" (AND|WITH) ", matrix.licence(c)))
    out["slash"] = of(lambda c: "/" in matrix.licence(c))
    out["windows"] = of(
        lambda c: c[0] in ("windows", "windows-core", "windows-sys", "windows-targets")
    )

    notices = []
    for crate in linked:
        folder = Path(matrix.lock[crate]["manifest_path"]).parent
        for file in sorted(folder.iterdir()):
            if file.name.upper().startswith("NOTICE"):
                notices.append(f"`{crate[0]}` {crate[1]} (`{file.name}`)")
    out["notice-files"] = (
        "Linked crates whose crates.io package has a file named `NOTICE…` at its root: "
        f"{', '.join(notices) or 'none'}."
    )

    rows = []
    for direct in sorted(matrix.linked_direct):
        reach = matrix.linked_reach[direct]
        others = set()
        for other, there in matrix.linked_reach.items():
            if other != direct:
                others |= there
        rows.append(
            [
                direct[0],
                direct[1],
                f"`{matrix.licence(direct)}`",
                ", ".join(f"`{name}`" for name in sorted(matrix.linked_direct[direct])),
                matrix.where(direct),
                len(reach),
                len(reach - others),
            ]
        )
    out["direct"] = table(
        ["Direct dependency", "Version", "Licence", "Declared by", "Targets", "Linked crates reached through it", "Only through it"],
        rows,
        ["---"] * 5 + ["---:"] * 2,
    )

    out["appendix-a"] = crate_table(matrix, built)
    out["appendix-b"] = crate_table(matrix, matrix.crates("not built"))
    only_deny = sorted(c for c in matrix.in_deny if c not in matrix.kinds)
    parents = defaultdict(set)
    for crate, package in matrix.lock.items():
        for dep in package["dependencies"]:
            parents[dep["name"]].add(crate[0])
    out["appendix-c"] = table(
        ["Crate", "Version", "Licence (declared)", "Named as a dependency by"],
        [
            [n, v, f"`{matrix.licence((n, v))}`", ", ".join(sorted(parents[n]))]
            for n, v in only_deny
        ],
    )
    return out


def csv_text(matrix):
    text = io.StringIO()
    writer = csv.writer(text, lineterminator="\n")
    writer.writerow(
        ["name", "version", "license", "kind", *TARGETS, "pulled_in_by", "in_cargo_deny_graph"]
    )
    for crate in matrix.crates(*KINDS):
        kinds = matrix.kinds[crate]
        writer.writerow(
            [
                *crate,
                matrix.licence(crate),
                CSV_KINDS.get(matrix.kind(crate), matrix.kind(crate)),
                *(CSV_KINDS.get(kinds.get(t, "-"), kinds.get(t, "-")) for t in TARGETS),
                " ".join(sorted({name for name, _ in matrix.via[crate]} or matrix.parents[crate])),
                "yes" if crate in matrix.in_deny else "no",
            ]
        )
    return text.getvalue()


def filled(document, found):
    for name, text in found.items():
        pattern = re.compile(
            rf"(<!-- generated:{re.escape(name)} -->\n).*?(<!-- end:{re.escape(name)} -->)", re.S
        )
        document, count = pattern.subn(lambda m: f"{m[1]}\n{text}\n\n{m[2]}", document)
        if count != 1:
            sys.exit(f"the document needs one generated block named {name}, it has {count}")
    return document


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--check", action="store_true", help="write nothing; exit 1 when stale")
    check = parser.parse_args().check
    matrix = Matrix()
    document = DOC.read_text(encoding="utf-8")
    written = {DOC: filled(document, blocks(matrix)), CSV: csv_text(matrix)}
    stale = [p for p, text in written.items() if not p.exists() or p.read_text(encoding="utf-8") != text]
    for path in stale:
        if not check:
            path.write_text(written[path], encoding="utf-8", newline="\n")
        print(f"{'stale' if check else 'written'}: {path.relative_to(ROOT).as_posix()}")
    if check and stale:
        sys.exit("the licence matrix is stale: run python tools/licensing/matrix.py")


if __name__ == "__main__":
    main()

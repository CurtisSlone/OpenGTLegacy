#!/usr/bin/env python3
"""Write the license notices of everything built into game.exe that is not the project's own.

    python3 -I tools/license-notices.py OUT.txt [--target TRIPLE ...]

The default targets are the two the release ships (game.exe and the Linux game); one licenses.txt covers both.

Lists each library the game links (cargo's own record for the target, without build and test tools), its
version, its license and where it comes from, then the license texts the libraries ship, each text once. Also the
fonts inside the libraries, Rust's standard library and the MinGW runtime (for the Windows game).

A library that ships no license text gets the standard text of its license, taken from another library's copy. The
run fails when a license is not on the list below, or when a text is missing: look at the library, then add it.
"""
import argparse
import html
import json
import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
APP = "game-app"
# the licenses looked at: all allow shipping a program when the notice goes with it
KNOWN = {
    "MIT", "Apache-2.0", "Zlib", "BSD-2-Clause", "BSD-3-Clause", "0BSD", "ISC", "BSL-1.0", "Unlicense",
    "Unicode-3.0", "OFL-1.1", "Ubuntu-font-1.0",
    # (a library used unchanged: its text and where its source is go with the program)
    "MPL-2.0",
    # (an exception to Apache-2.0 that only allows more; offered beside plain Apache-2.0 and MIT)
    "LLVM-exception",
}
# licenses a library offers as one choice of several: the other one is taken
NOT_TAKEN = {"GPL-2.0-only"}
NAMES = ("LICEN", "COPYING", "NOTICE", "UNLICENSE", "COPYRIGHT")
MINGW = "/usr/share/licenses"
# the parts of the MinGW toolchain a Windows program carries, and the files that hold their terms
MINGW_TEXTS = (
    ("MinGW-w64 C runtime", "mingw64-crt", ("COPYING",)),
    ("MinGW-w64 winpthreads", "mingw64-winpthreads", ("COPYING",)),
    ("GCC runtime library (libgcc), with the GCC Runtime Library Exception", "mingw64-libgcc",
     ("COPYING.RUNTIME", "COPYING3")),
)


def fail(msg):
    sys.exit(f"license-notices: {msg}")


def run(*cmd):
    r = subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True)
    if r.returncode:
        fail(f"{' '.join(cmd[:2])}: {r.stderr.strip()[-400:]}")
    return r.stdout


def read(path):
    with open(path, encoding="utf-8", errors="replace") as f:
        return f.read().replace("\r\n", "\n").strip("\n")


def linked(target):
    """The outside packages the game links for `target`, by name and version."""
    m = json.loads(run("cargo", "metadata", "--locked", "--offline", "--format-version", "1",
                       "--filter-platform", target))
    packages = {p["id"]: p for p in m["packages"]}
    nodes = {n["id"]: n for n in m["resolve"]["nodes"]}
    todo = [p["id"] for p in m["packages"] if p["name"] == APP]
    if len(todo) != 1:
        fail(f"no package {APP}")
    seen = set()
    while todo:
        i = todo.pop()
        if i in seen:
            continue
        seen.add(i)
        todo += [d["pkg"] for d in nodes[i]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
    out = [packages[i] for i in seen if packages[i]["source"]]
    return sorted(out, key=lambda p: (p["name"], p["version"]))


def terms(p):
    """The license names in a package's license line."""
    line = p["license"] or ""
    ids = set(re.findall(r"[A-Za-z0-9][A-Za-z0-9.\-]*", line.replace("/", " "))) - {"OR", "AND", "WITH"}
    bad = ids - KNOWN - NOT_TAKEN
    if not ids or bad:
        fail(f"{p['name']} {p['version']}: license not looked at yet: {line!r}")
    if ids & NOT_TAKEN and (" AND " in line or not ids & KNOWN):
        fail(f"{p['name']} {p['version']}: no other choice than {line!r}")
    return ids


def files_of(p):
    """The license texts a package ships: beside its manifest, in a folder of licenses, beside its fonts."""
    top = os.path.dirname(p["manifest_path"])
    found = []
    for d, subs, names in os.walk(top):
        rel = os.path.relpath(d, top)
        in_licenses = rel.upper().startswith("LICENS")
        fonts = any(n.lower().endswith((".ttf", ".otf")) for n in names)
        for n in sorted(names):
            own = n.upper().startswith(NAMES) and not n.lower().endswith((".rs", ".py", ".toml"))
            if own or in_licenses or (fonts and n.lower().endswith(".txt")):
                found.append(os.path.join(d, n))
        subs[:] = sorted(s for s in subs if s not in (".git", "tests", "examples", "benches"))
    return found


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("out")
    ap.add_argument("--target", action="append", help="repeat for several (default: the Windows and Linux games)")
    a = ap.parse_args()
    targets = a.target or ["x86_64-pc-windows-gnu", "x86_64-unknown-linux-gnu"]
    both = {(p["name"], p["version"]): p for t in targets for p in linked(t)}
    packages = [both[k] for k in sorted(both)]
    texts, apache = {}, None  # text -> who ships it

    def add(who, text):
        if text.strip():
            texts.setdefault(text, []).append(who)

    none = []
    for p in packages:
        who = f"{p['name']} {p['version']}"
        ids = terms(p)
        got = files_of(p)
        for f in got:
            t = read(f)
            add(who, t)
            if f.endswith("LICENSE-APACHE") and "END OF TERMS AND CONDITIONS" in t:
                apache = apache or t
        if not any(os.path.basename(f).upper().startswith(NAMES) for f in got):
            none.append((who, ids))
    for who, ids in none:
        if "Apache-2.0" not in ids:
            fail(f"{who} ships no license text and is not under Apache-2.0")
        if not apache:
            fail("no library ships the Apache-2.0 text")
        add(f"{who} (Apache-2.0; the library ships no copy)", apache)

    docs = os.path.join(run("rustc", "--print", "sysroot").strip(), "share/doc/rust")
    rust = run("rustc", "--version").split()[1]
    page = os.path.join(docs, "COPYRIGHT-library.html")
    if not os.path.isfile(page):
        fail(f"no {page}: install the toolchain's rust-docs")
    body = re.sub(r"(?s)<(style|script|head).*?</\1>", "", read(page))
    body = html.unescape(re.sub(r"<[^>]+>", "", body))
    add(f"Rust standard library {rust}", re.sub(r"\n{3,}", "\n\n", body).strip("\n"))
    extra = [f"Rust standard library {rust}"]
    if any(t.endswith("windows-gnu") for t in targets):
        for name, d, names in MINGW_TEXTS:
            extra.append(name)
            for n in names:
                f = os.path.join(MINGW, d, n)
                if not os.path.isfile(f):
                    fail(f"no {f}")
                add(name, read(f))

    bar = "=" * 100
    with open(a.out, "w", encoding="utf-8", newline="\r\n") as o:
        o.write("Software by others that is built into this game, and its licenses.\n\n")
        for p in packages:
            o.write(f"{p['name']} {p['version']}: {p['license']}. {p['repository'] or ''}".rstrip() + "\n")
            if "MPL-2.0" in terms(p):
                # (section 3.2: say how to get the source)
                o.write(f"  Used unchanged. Its source: https://crates.io/crates/{p['name']}/{p['version']}\n")
        for e in extra:
            o.write(f"{e}\n")
        for t, who in texts.items():
            o.write(f"\n{bar}\n{', '.join(dict.fromkeys(who))}\n{bar}\n\n{t}\n")
    size = os.path.getsize(a.out)
    print(f"license-notices: {len(packages)} libraries, {len(texts)} texts, {size // 1024} KB, "
          f"{len(none)} without their own text")


if __name__ == "__main__":
    main()

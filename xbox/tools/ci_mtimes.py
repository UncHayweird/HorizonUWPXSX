#!/usr/bin/env python3
"""Lets CI reuse the compiled crates of an earlier build (the cached `horizon/target`).

Cargo decides whether a local crate is up to date by file modification times, and a fresh
checkout makes every file new, so everything would be rebuilt. This gives every tracked file,
and every file under the extra folders (the standard library's sources, which `-Zbuild-std`
treats the same way), one old fixed time, then the current time to the files that changed since
the commit the cache was built from (named in the marker file). Without a usable marker nothing
is changed, so everything rebuilds as before.

The files the cached build compiled with native mods' edits (xbox/native-gen lists them in
`native-edited.txt` beside the marker) also count as changed: this checkout has them as
committed, which the cached build never saw.

Run from the repository root, with the full history checked out:
    python xbox/tools/ci_mtimes.py horizon/target/built-from.txt <folder>...
"""

import os
import subprocess
import sys

OLD = 946684800  # 2000-01-01: older than any cached build output.


def git(*args):
    return subprocess.run(["git", *args], capture_output=True, text=True)


def main():
    marker, extra = sys.argv[1], sys.argv[2:]
    base = open(marker).read().strip() if os.path.exists(marker) else ""
    diff = git("diff", "--name-only", "-z", base, "HEAD") if base else None
    if diff is None or diff.returncode != 0:
        print(f"No usable cache marker ({base or 'none'}): building everything.")
        return
    changed = set(filter(None, diff.stdout.split("\0")))
    edited = os.path.join(os.path.dirname(marker), "native-edited.txt")
    if os.path.exists(edited):
        changed |= {line.strip() for line in open(edited) if line.strip()}
        os.remove(edited)
    for name in filter(None, git("ls-files", "-z").stdout.split("\0")):
        if name not in changed and os.path.isfile(name):
            os.utime(name, (OLD, OLD))
    for folder in extra:
        for root, _, files in os.walk(folder):
            for name in files:
                os.utime(os.path.join(root, name), (OLD, OLD))
    print(f"Cache built from {base}; {len(changed)} files changed since:")
    for name in sorted(changed):
        print(f"  {name}")


if __name__ == "__main__":
    main()

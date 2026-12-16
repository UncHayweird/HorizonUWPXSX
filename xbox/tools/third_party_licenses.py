#!/usr/bin/env python3
"""Writes the licence list for a Sunset build: every outside crate compiled into the game, with
the licence its authors declare and the licence files it ships with.

The crates are the ones `cargo tree` gives for the game's own build (its package, features and
target, normal dependencies only: build scripts and proc macros run on the build machine and are
not in the game), plus Rust's standard library as `-Zbuild-std` compiles it. Crates of this
project's own (Horizon's crates and the port's, LGPL-3.0-or-later, in LICENSE) are left out.
Everything else is listed: crates.io, git, Horizon's patched copies in horizon/third_party, and
any native mods a build compiles in (xbox/native-mods/mods).

    python xbox/tools/third_party_licenses.py --repo . --title "Sunset build 54" --out licenses/THIRD-PARTY-LICENSES.txt

Needs cargo, and the crates already downloaded (as after a build); it doesn't build anything.
"""

import argparse
import hashlib
import json
import os
import re
import subprocess
import sys
from pathlib import Path

# Files a crate ships its licence in: LICENSE, LICENSE-MIT, LICENCE.md, COPYING, NOTICE, ...
LICENCE_FILE = re.compile(r"^(un)?licen[cs]e|^copying|^notice|^copyright", re.IGNORECASE)
LICENCE_DIRS = ("licenses", "licences", "license")
# A licence file larger than this is not a licence file.
MAX_FILE = 256 * 1024
TREE_LINE = re.compile(r"^(?P<name>\S+) v(?P<version>\S+)(?: \((?P<where>.+)\))?$")

# Rust's standard library ships no licence file in rust-src; its crates are MIT OR Apache-2.0,
# copyright the Rust project's contributors (the Rust repository's COPYRIGHT and LICENSE-MIT).
RUST_MIT = """Copyright (c) The Rust Project Contributors

Permission is hereby granted, free of charge, to any
person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the
Software without restriction, including without
limitation the rights to use, copy, modify, merge,
publish, distribute, sublicense, and/or sell copies of
the Software, and to permit persons to whom the Software
is furnished to do so, subject to the following
conditions:

The above copyright notice and this permission notice
shall be included in all copies or substantial portions
of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF
ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED
TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A
PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT
SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY
CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION
OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR
IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
DEALINGS IN THE SOFTWARE.
"""


def cargo(args, cwd, offline):
    command = ["cargo", *args] + (["--offline"] if offline else [])
    done = subprocess.run(command, cwd=cwd, capture_output=True, text=True, encoding="utf-8")
    if done.returncode != 0:
        sys.exit(f"{' '.join(command)} (in {cwd}) failed:\n{done.stderr}")
    return done.stdout


def tree(workspace, packages, target, features, offline):
    """(name, version) of every package the build compiles into the binary."""
    args = ["tree", "--target", target, "-e", "normal,no-proc-macro", "--prefix", "none", "--format", "{p}"]
    for p in packages:
        args += ["-p", p]
    if features is not None and not features.startswith("sysroot/"):
        args += ["--no-default-features"] + (["--features", features] if features else [])
    elif features:
        args += ["--features", features]
    found = set()
    for line in cargo(args, workspace, offline).splitlines():
        line = line.strip().removesuffix(" (*)")
        m = TREE_LINE.match(line)
        if m:
            found.add((m["name"], m["version"]))
    return found


def metadata(workspace, offline, all_features=False):
    """The workspace's resolved packages, by (name, version): with its default features, or with
    every feature (which may download crates the build never needed)."""
    args = ["metadata", "--format-version", "1"] + (["--all-features"] if all_features else [])
    text = cargo(args, workspace, offline)
    return {(p["name"], p["version"]): p for p in json.loads(text)["packages"]}


def inside(path, folder):
    try:
        path.resolve().relative_to(folder.resolve())
        return True
    except ValueError:
        return False


def licence_files(directory, stop):
    """The licence files in a crate's folder; for a crate inside a bigger source tree (a git
    checkout, a patched copy, a mod) without its own, those of the folders above it, up to
    `stop`."""
    here = directory
    while True:
        files = []
        for entry in sorted(here.iterdir(), key=lambda e: e.name.lower()):
            if entry.is_file() and LICENCE_FILE.match(entry.name):
                files.append(entry)
            elif entry.is_dir() and entry.name.lower() in LICENCE_DIRS:
                files += sorted((f for f in entry.iterdir() if f.is_file()), key=lambda f: f.name.lower())
        files = [f for f in files if f.stat().st_size <= MAX_FILE]
        if files or stop is None or here.resolve() == stop.resolve() or here.parent == here:
            return files
        if not inside(here.parent, stop):
            return files
        here = here.parent


def where(package, repo, sysroot_library):
    """Where the crate comes from, in words, and the folder to stop at looking for licence files."""
    source = package.get("source") or ""
    directory = Path(package["manifest_path"]).parent
    if source.startswith("registry+"):
        return f"crates.io, https://crates.io/crates/{package['name']}/{package['version']}", None
    if source.startswith("git+"):
        url = source[4:].split("?")[0].split("#")[0]
        # A git checkout's root is the folder that holds `.git`, or else the top of its revision.
        stop = next((p for p in [directory, *directory.parents] if (p / ".git").exists()), None)
        return f"git, {url}", stop
    if sysroot_library and inside(directory, sysroot_library):
        return "Rust's standard library", sysroot_library
    if not inside(directory, repo):
        return f"a local folder, {directory}", directory
    rel = directory.resolve().relative_to(repo.resolve()).as_posix()
    if rel.startswith("horizon/third_party/"):
        stop = repo / "horizon" / "third_party" / rel.split("/")[2]
        return f"this repository, {rel} (Horizon's copy of the crate; this project's changes are in docs/xbox/UPSTREAM-CHANGES.md)", stop
    if rel.startswith("xbox/native-mods/mods/"):
        stop = repo / "xbox" / "native-mods" / "mods" / rel.split("/")[3]
        return f"a native mod from Horizon's registry, compiled in ({rel})", stop
    return f"this repository, {rel}", directory


def own(package, repo, sysroot_library):
    """This project's own code: Horizon's crates and the port's, not patched copies or mods."""
    if package.get("source"):
        return False
    directory = Path(package["manifest_path"]).parent
    if sysroot_library and inside(directory, sysroot_library):
        return False
    if not inside(directory, repo):
        return False
    rel = directory.resolve().relative_to(repo.resolve()).as_posix()
    return not (rel.startswith("horizon/third_party/") or rel.startswith("xbox/native-mods/mods/"))


def collect(repo, workspace, packages, target, features, sysroot_library, offline):
    entries, listed = [], set()
    groups = [(workspace, packages, features)]
    if sysroot_library:
        # As -Zbuild-std=std,panic_unwind builds it: the sysroot crate with these features, and
        # proc_macro, which cargo always adds.
        groups.append((sysroot_library, ["sysroot", "proc_macro"], "sysroot/panic-unwind,sysroot/backtrace"))
    for root, names, feats in groups:
        keys = sorted(tree(root, names, target, feats, offline))
        known = metadata(root, offline)
        if any(key not in known for key in keys):
            known = metadata(root, offline, all_features=True)
        for key in keys:
            package = known.get(key)
            if package is None:
                sys.exit(f"{key[0]} {key[1]} is in cargo tree but not in cargo metadata ({root})")
            if own(package, repo, sysroot_library) or key in listed:
                continue
            listed.add(key)
            origin, stop = where(package, repo, sysroot_library)
            directory = Path(package["manifest_path"]).parent
            licence = (package.get("license") or "").strip()
            if not licence and origin == "Rust's standard library":
                licence = "MIT OR Apache-2.0 (Rust's standard library)"
            files = licence_files(directory, stop)
            entries.append({
                "name": key[0],
                "version": key[1],
                "licence": licence or "not declared",
                "licence_file": package.get("license_file"),
                "origin": origin,
                "files": files,
                "std": origin == "Rust's standard library",
            })
    return entries


def render(entries, title):
    out = [
        f"Third-party software in {title}",
        "",
        "Sunset is an unofficial port of Horizon. Horizon's code and this project's changes to it are",
        "LGPL-3.0-or-later: see LICENSE and GPL-3.0.txt beside this file; Horizon's code from before",
        "its move to the LGPL is also MIT (HORIZON-MIT.txt). Horizon's own notices, for code and assets",
        "it adapted (its menu fonts: OFL-*.txt; JEI's recipe data: JEI-LICENSE.txt), are in",
        "HORIZON-THIRD-PARTY-NOTICES.md. The source is the commit named in SOURCE.txt. dxcompiler.dll, built from the DirectX Shader Compiler's source, has its",
        "own licence and notices in the DXC-*.txt files in this folder. The Microsoft.VCLibs package",
        "in Dependencies is Microsoft's C++ runtime for UWP apps, under Microsoft's terms.",
        "",
        "The game also contains the crates below. For each: its version, the licence its authors",
        "declare (an SPDX expression), where it comes from, and the licence files it ships with.",
        "Where a crate offers a choice of licences, any of them may be used.",
        "",
        f"{len(entries)} crates.",
        "",
        "=" * 100,
        "Summary",
        "=" * 100,
        "",
    ]
    width = max(len(f"{e['name']} {e['version']}") for e in entries)
    for e in entries:
        out.append(f"{e['name'] + ' ' + e['version']:<{width}}  {e['licence']}")
    out += ["", "=" * 100, "Licence texts", "=" * 100]
    seen = {}
    for e in entries:
        out += ["", "-" * 100, f"{e['name']} {e['version']}", f"Licence: {e['licence']}", f"From: {e['origin']}", "-" * 100]
        if not e["files"]:
            if e["std"]:
                digest = hashlib.sha256(RUST_MIT.encode()).hexdigest()
                if digest in seen:
                    out += ["", f"Rust's MIT licence: the same text as for {seen[digest]} above."]
                else:
                    seen[digest] = f"{e['name']} {e['version']}"
                    out += ["", "Rust's MIT licence (rust-src ships none; this is the Rust repository's):", "", RUST_MIT.rstrip()]
            else:
                out += ["", f"The crate ships no licence file; its authors declare {e['licence']}."]
            continue
        for f in e["files"]:
            text = f.read_text(encoding="utf-8", errors="replace").replace("\r\n", "\n").strip()
            digest = hashlib.sha256(text.encode()).hexdigest()
            if digest in seen:
                out += ["", f"{f.name}: the same text as {seen[digest]} above."]
                continue
            seen[digest] = f"{f.name} of {e['name']} {e['version']}"
            out += ["", f"{f.name}:", "", text]
    return "\n".join(out) + "\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--repo", type=Path, default=Path("."), help="the repository's root")
    parser.add_argument("--package", action="append", help="the game's package (default horizon-game)")
    parser.add_argument("--features", default="audio,controllers", help="the build's features (no default features)")
    parser.add_argument("--target", default="x86_64-uwp-windows-msvc")
    parser.add_argument("--no-std", action="store_true", help="leave Rust's standard library out")
    parser.add_argument("--offline", action="store_true", help="pass --offline to cargo")
    parser.add_argument("--title", default="this Sunset build")
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()

    repo = args.repo.resolve()
    sysroot_library = None
    if not args.no_std:
        sysroot = subprocess.run(["rustc", "--print", "sysroot"], capture_output=True, text=True, check=True).stdout.strip()
        sysroot_library = Path(sysroot) / "lib" / "rustlib" / "src" / "rust" / "library"
        if not (sysroot_library / "Cargo.toml").is_file():
            sys.exit(f"no rust-src at {sysroot_library}: install the rust-src component or pass --no-std")
    entries = collect(repo, repo / "horizon", args.package or ["horizon-game"], args.target, args.features, sysroot_library, args.offline)
    if not entries:
        sys.exit("no crates found")
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(render(entries, args.title), encoding="utf-8", newline="\n")
    missing = [f"{e['name']} {e['version']}" for e in entries if not e["files"] and not e["std"]]
    print(f"{args.out}: {len(entries)} crates, {args.out.stat().st_size} bytes")
    if missing:
        print(f"{len(missing)} without a licence file (listed with their declared licence): {', '.join(missing)}")


if __name__ == "__main__":
    os.environ.setdefault("RUSTC_BOOTSTRAP", "1")
    main()

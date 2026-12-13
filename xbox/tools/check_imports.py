#!/usr/bin/env python3
"""Checks a UWP exe's imports against the App Certification Kit's SupportedAPIs-x64.xml.

Input: the text of `dumpbin /imports` and `dumpbin /headers` for the exe. Output: a report that
lists every imported DLL and function, marks the ones the supported-API list does not name, and
checks the header for the AppContainer flag and the stack reserve.

A function the list does not name may still exist on the Xbox (Dev Mode does not run the
certification kit), so for the phase 0 spike this only reports. With --strict it fails when a
function that is loaded at start-up (a normal import, not a delay-load import) is not listed:
those stop the exe from loading if the console lacks them. It also fails when it could not check:
no supported-API list, an empty one, no header text, or no imports found in the dumpbin text.

With --dll it checks a DLL the package carries (dxcompiler.dll) instead: the same import checks,
without the header's (a DLL needs neither the AppContainer flag nor a stack reserve). A start-up
import the console lacks stops that DLL from loading.

    python check_imports.py --imports imports.txt --headers headers.txt \
        --supported "C:/Program Files (x86)/Windows Kits/10/App Certification Kit/SupportedAPIs-x64.xml" \
        --out import-check.txt
"""

import argparse
import re
import sys
import xml.etree.ElementTree as ET
from collections import defaultdict

# DLLs that come with the package or its framework dependency rather than the OS list.
PACKAGED = {"vcruntime140_app.dll", "vcruntime140_1_app.dll", "msvcp140_app.dll"}
DESKTOP_CRT = {"vcruntime140.dll", "vcruntime140_1.dll", "msvcp140.dll"}

# Functions outside the list that the phase 0 spike found on the console (Xbox Series X, OS
# 10.0.26100, docs/xbox/reports/phase0-series-x-run3.txt): GetProcAddress returned them. Not a
# start-up risk on that console. Add only what a console report shows.
CONFIRMED = {
    "bcryptprimitives.dll": {"ProcessPrng"},
    "kernel32.dll": {
        "LoadLibraryExW", "CreateHardLinkW", "AddVectoredExceptionHandler",
        "SetThreadStackGuarantee", "GetCurrentThreadStackLimits", "SetThreadSelectedCpuSets",
        "CreateFiberEx", "CreateJobObjectW", "CreateProcessW", "GetActiveProcessorCount",
    },
}


def parse_imports(text):
    """Returns {"imports": {dll: [funcs]}, "delay": {dll: [funcs]}} from dumpbin /imports."""
    result = {"imports": defaultdict(list), "delay": defaultdict(list)}
    section = None
    dll = None
    for raw in text.splitlines():
        line = raw.rstrip()
        stripped = line.strip()
        if "Section contains the following imports" in line:
            section, dll = "imports", None
            continue
        if "Section contains the following delay load imports" in line:
            section, dll = "delay", None
            continue
        if section is None or not stripped:
            continue
        if stripped.startswith("Summary"):
            section = None
            continue
        # A DLL name line: indented, a single token ending in .dll (or .drv etc.).
        if re.fullmatch(r"\s{2,6}[\w.\-]+\.(dll|DLL|drv|exe|sys)", line):
            dll = stripped.lower()
            result[section][dll]  # touch
            continue
        if dll is None:
            continue
        # Function lines: "<hint hex> <name>" or "Ordinal <n>". Delay-load lines start with the
        # address of the thunk as well: "<address> <hint hex> <name>" or "<address> Ordinal <n>".
        addr = r"\s+(?:[0-9A-Fa-f]{9,16}\s+)?"
        m = re.fullmatch(addr + r"([0-9A-Fa-f]+)\s+([A-Za-z_?@$][\w?@$<>:.,~\-]*)", line)
        if m and m.group(2) != "Characteristics" and not re.fullmatch(r"[0-9A-Fa-f]+", m.group(2)):
            result[section][dll].append(m.group(2))
            continue
        m = re.fullmatch(addr + r"Ordinal\s+(\d+)", line)
        if m:
            result[section][dll].append(f"#{m.group(1)}")
    return result


def parse_supported(path):
    """Returns ({module: set(names)}, {name: set(modules)}) from SupportedAPIs-x64.xml."""
    by_module = defaultdict(set)
    by_name = defaultdict(set)
    count = 0
    for _, elem in ET.iterparse(path):
        attrs = {k.lower(): v for k, v in elem.attrib.items()}
        name = attrs.get("name")
        module = attrs.get("modulename") or attrs.get("module") or attrs.get("dll")
        if name and module:
            by_module[module.lower()].add(name)
            by_name[name].add(module.lower())
            count += 1
        elem.clear()
    return by_module, by_name, count


def header_facts(text):
    facts = {}
    m = re.search(r"^\s*([0-9A-Fa-f]+) size of stack reserve", text, re.M)
    if m:
        facts["stack reserve"] = int(m.group(1), 16)
    facts["appcontainer"] = "App Container" in text
    m = re.search(r"^\s*([0-9A-Fa-f]+) subsystem \((.+)\)", text, re.M)
    if m:
        facts["subsystem"] = m.group(2)
    return facts


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--imports", required=True)
    ap.add_argument("--headers")
    ap.add_argument("--supported")
    ap.add_argument("--out", required=True)
    ap.add_argument("--strict", action="store_true")
    ap.add_argument("--dll", action="store_true", help="a DLL: no header checks")
    args = ap.parse_args()

    imports = parse_imports(open(args.imports, encoding="utf-8", errors="replace").read())
    supported = None
    if args.supported:
        try:
            supported = parse_supported(args.supported)
        except (OSError, ET.ParseError) as e:
            print(f"warning: could not read {args.supported}: {e}", file=sys.stderr)

    out = []
    problems = []  # start-up imports that are not listed
    notes = []

    if args.dll:
        out.append("A DLL: header not checked")
        out.append("")
    elif not args.headers:
        problems.append("no header text (--headers): the AppContainer flag was not checked")
    else:
        facts = header_facts(open(args.headers, encoding="utf-8", errors="replace").read())
        reserve = facts.get("stack reserve")
        out.append("Header")
        out.append(f"  AppContainer flag: {'yes' if facts.get('appcontainer') else 'NO'}")
        out.append(f"  subsystem: {facts.get('subsystem', '?')}")
        if reserve is not None:
            out.append(f"  stack reserve: {reserve / 1048576:.1f} MiB")
        if not facts.get("appcontainer"):
            problems.append("the exe is not linked with /APPCONTAINER")
        out.append("")

    if supported and supported[2] == 0:
        supported = None
        problems.append(f"the supported-API list ({args.supported}) has no entries this script reads")
    elif not supported:
        problems.append("no supported-API list (--supported): no import was checked")
    if supported:
        by_module, by_name, count = supported
        out.append(f"Supported-API list: {count} entries, {len(by_module)} modules")
    else:
        by_module, by_name = {}, {}
        out.append("Supported-API list: not available; listing imports only")
    out.append("")
    if not imports["imports"]:
        problems.append("no start-up imports found in the dumpbin text: its format may have changed")

    for section, title in (("imports", "Loaded at start-up"), ("delay", "Delay-loaded (loaded on first call)")):
        dlls = imports[section]
        out.append(f"{title}: {len(dlls)} DLLs, {sum(len(v) for v in dlls.values())} functions")
        for dll in sorted(dlls):
            funcs = dlls[dll]
            if dll in DESKTOP_CRT:
                problems.append(f"{dll} is the desktop C runtime; the UWP build must use vcruntime140_app.dll")
            unlisted = []
            elsewhere = []
            native = []
            confirmed = []
            if supported and dll not in PACKAGED and not dll.startswith("api-ms-win-crt-"):
                for f in funcs:
                    if f in by_module.get(dll, ()) or f.startswith("#"):
                        continue  # listed, or imported by ordinal (nothing to check by name)
                    if f in by_name:
                        elsewhere.append(f)
                    elif dll == "ntdll.dll" and re.match(r"(Nt|Zw|Rtl)[A-Z]", f):
                        native.append(f)
                    elif f in CONFIRMED.get(dll, ()):
                        confirmed.append(f)
                    else:
                        unlisted.append(f)
            tag = ""
            if dll in PACKAGED:
                tag = "  (from the VCLibs framework package)"
            elif dll.startswith("api-ms-win-crt-"):
                tag = "  (UCRT, part of the OS)"
            out.append(f"  {dll}: {len(funcs)} functions{tag}")
            if elsewhere:
                out.append(f"    listed under another module name: {', '.join(sorted(elsewhere))}")
            if native:
                # ntdll exports the native API on every Windows, the Xbox's included; the list
                # leaves it out because the Store does not allow it, which Dev Mode does not check.
                out.append(f"    native API, outside the Store list but in every ntdll: {', '.join(sorted(native))}")
                notes.append(f"{dll} native API (present on every Windows): {', '.join(sorted(native))}")
            if confirmed:
                out.append(f"    outside the list, but the phase 0 test found them on the console: {', '.join(sorted(confirmed))}")
                notes.append(f"{dll} (found on the console in phase 0): {', '.join(sorted(confirmed))}")
            if unlisted:
                out.append(f"    NOT in the supported-API list: {', '.join(sorted(unlisted))}")
                if section == "imports":
                    problems.append(f"{dll}: {', '.join(sorted(unlisted))}")
                else:
                    notes.append(f"{dll} (delay-loaded): {', '.join(sorted(unlisted))}")
            out.append("    " + " ".join(sorted(funcs)))
        out.append("")

    out.append("Summary")
    if problems:
        out.append("  Problems (a start-up import the console lacks stops the exe from loading):")
        out.extend(f"    - {p}" for p in problems)
    else:
        out.append("  No start-up problems found.")
    if notes:
        out.append("  Outside the list but not a start-up risk:")
        out.extend(f"    - {n}" for n in notes)

    text = "\n".join(out) + "\n"
    open(args.out, "w", encoding="utf-8").write(text)
    print(text)
    if args.strict and problems:
        sys.exit(1)


if __name__ == "__main__":
    main()

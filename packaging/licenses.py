#!/usr/bin/env python3
"""Collects the notices of every library compiled into the program."""
import json, pathlib, subprocess, sys

def cargo(*args):
    return subprocess.run(["cargo", *args], capture_output=True, text=True, check=True).stdout

folders = {(p["name"], p["version"]): pathlib.Path(p["manifest_path"]).parent
           for p in json.loads(cargo("metadata", "--locked", "--format-version", "1"))["packages"]}
tree = cargo("tree", "--locked", "-e", "normal", "--prefix", "none", "-f", "{p}|{l}")
names = ("LICENSE", "LICENCE", "COPYING", "COPYRIGHT", "NOTICE", "UNLICENSE")
seen, missing = set(), []
print("Santool includes these open-source libraries.\n")
for line in sorted(set(tree.replace(" (*)", "").splitlines())):
    if not line.strip():
        continue
    package, licence = line.split("|")
    name, version = package.split()[:2]
    key = (name, version.lstrip("v"))
    if name == "santool" or key in seen:
        continue
    seen.add(key)
    texts = sorted(f for f in folders[key].iterdir() if f.is_file() and f.name.upper().startswith(names))
    if not texts:
        missing.append(name)
    print("=" * 78 + f"\n{name} {key[1]}\nLicence: {licence}\n" + "=" * 78)
    for f in texts:
        print(f"\n--- {f.name} ---\n{f.read_text(errors='replace').strip()}")
    print()
print(f"{len(seen)} libraries; no separate licence file in: {', '.join(missing) or 'none'}", file=sys.stderr)

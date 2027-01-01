#!/usr/bin/env python3
"""Prints the licences of all crates inside the apps. They must go with every copy of them.

  licences.py [--target TARGET] CRATE...
"""

import json
import subprocess
import sys
from pathlib import Path

LINUX = "x86_64-unknown-linux-gnu"


def cargo(*args):
    return subprocess.run(["cargo", *args], check=True, capture_output=True, text=True).stdout


def main():
    target, names = LINUX, sys.argv[1:]
    if names[:1] == ["--target"]:
        target, names = "".join(names[1:2]), names[2:]
    if not names:
        sys.exit(__doc__)

    def find_used(edges):
        tree = cargo(
            "tree", "--locked", *(arg for name in names for arg in ("-p", name)), "--edges", edges, "--target", target,
            "--prefix", "none", "--no-dedupe", "--format", "{p}",
        )  # fmt: skip
        return {tuple(line.split()[:2]) for line in tree.splitlines() if line.strip()}

    # Crates like openssl-src run only while building, but the library in them goes into the apps.
    used = find_used("normal")
    used |= {crate for crate in find_used("normal,build") if crate[0].endswith("-src")}
    metadata = json.loads(cargo("metadata", "--locked", "--format-version", "1"))
    crates = [
        crate
        for crate in metadata["packages"]
        if crate["source"] and (crate["name"], "v" + crate["version"]) in used
    ]
    if not crates:
        sys.exit("no crates found")
    print("Ferro contains these libraries. Thank you to everyone who works on them.\n")
    texts = {}
    for crate in sorted(crates, key=lambda crate: (crate["name"], crate["version"])):
        print(f"{crate['name']} {crate['version']} ({crate['license']}) {crate['repository'] or ''}")
        # One folder deeper too: some crates contain a C library with its own licence.
        folder = Path(crate["manifest_path"]).parent
        for path in sorted([*folder.glob("*"), *folder.glob("*/*"), *folder.glob("src/zlib/*")]):
            if path.is_file() and path.name.upper().startswith(("LICEN", "COPYING", "NOTICE", "COPYRIGHT")):
                text = path.read_text(errors="replace").strip()
                texts.setdefault(text, []).append(f"{crate['name']} {crate['version']}")
    for text, names in texts.items():
        print(f"\n{'=' * 80}\n{', '.join(names)}\n{'=' * 80}\n\n{text}")


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""Prints the licences of all crates inside the apps. They must go with every copy of them.

  licences.py CRATE...
"""

import json
import subprocess
import sys
from pathlib import Path

TARGET = "x86_64-unknown-linux-gnu"


def cargo(*args):
    return subprocess.run(["cargo", *args], check=True, capture_output=True, text=True).stdout


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    tree = cargo(
        "tree", "--locked", *(arg for crate in sys.argv[1:] for arg in ("-p", crate)), "--edges", "normal", "--target", TARGET,
        "--prefix", "none", "--no-dedupe", "--format", "{p}",
    )  # fmt: skip
    used = {tuple(line.split()[:2]) for line in tree.splitlines() if line.strip()}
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
        for path in sorted([*folder.glob("*"), *folder.glob("*/*")]):
            if path.is_file() and path.name.upper().startswith(("LICEN", "COPYING", "NOTICE", "COPYRIGHT")):
                text = path.read_text(errors="replace").strip()
                texts.setdefault(text, []).append(f"{crate['name']} {crate['version']}")
    for text, names in texts.items():
        print(f"\n{'=' * 80}\n{', '.join(names)}\n{'=' * 80}\n\n{text}")


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""Raises the version in Cargo.toml and Cargo.lock and prints the new one.

  bump-version.py patch|minor|major|none
"""

import re
import sys
from pathlib import Path

VERSION = re.compile(r'(\[workspace\.package\]\n(?:[^\[\n][^\n]*\n)*?version = ")(\d+)\.(\d+)\.(\d+)(")')


def main():
    if len(sys.argv) != 2 or sys.argv[1] not in ("patch", "minor", "major", "none"):
        sys.exit(__doc__)
    manifest, lock = Path("Cargo.toml"), Path("Cargo.lock")
    text = manifest.read_text()
    match = VERSION.search(text)
    if not match:
        sys.exit("no version like 1.2.3 in [workspace.package]")
    major, minor, patch = (int(match[i]) for i in (2, 3, 4))
    old = f"{major}.{minor}.{patch}"
    new = {
        "none": old,
        "patch": f"{major}.{minor}.{patch + 1}",
        "minor": f"{major}.{minor + 1}.0",
        "major": f"{major + 1}.0.0",
    }[sys.argv[1]]
    manifest.write_text(text[: match.end(1)] + new + text[match.start(5) :])

    # The own crates are the only ones without a source.
    blocks = lock.read_text().split("\n\n")
    changed = 0
    for i, block in enumerate(blocks):
        if block.startswith("[[package]]") and "\nsource = " not in block:
            blocks[i] = block.replace(f'\nversion = "{old}"', f'\nversion = "{new}"', 1)
            changed += f'\nversion = "{new}"' in blocks[i]
    if not changed:
        sys.exit("no own crates in Cargo.lock")
    lock.write_text("\n\n".join(blocks))
    print(new)


if __name__ == "__main__":
    main()

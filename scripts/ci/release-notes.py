#!/usr/bin/env python3
"""Reads and adds the notes of one version in RELEASE-NOTES.md.

  release-notes.py VERSION          prints the notes, or fails if there are none
  release-notes.py VERSION FILE     adds them from FILE at the top, if there are none yet
"""

import re
import sys
from pathlib import Path

NOTES = Path("RELEASE-NOTES.md")


def section(text, version):
    match = re.search(rf"^## {re.escape(version)}\n(.*?)(?=^## |\Z)", text, re.M | re.S)
    return match[1].strip() if match else None


def main():
    if len(sys.argv) not in (2, 3):
        sys.exit(__doc__)
    version, text = sys.argv[1], NOTES.read_text()
    if len(sys.argv) == 3 and section(text, version) is None:
        new = Path(sys.argv[2]).read_text().strip()
        if not new:
            sys.exit("the new notes are empty")
        # Larger headings would look like another version.
        new = re.sub(r"^#{1,2} ", "### ", new, flags=re.M)
        first = re.search(r"^## ", text, re.M)
        at = first.start() if first else len(text)
        NOTES.write_text(f"{text[:at].rstrip()}\n\n## {version}\n\n{new}\n\n{text[at:]}".rstrip() + "\n")
        text = NOTES.read_text()
    found = section(text, version)
    if found is None:
        sys.exit(f"no notes for {version}")
    print(found)


if __name__ == "__main__":
    main()

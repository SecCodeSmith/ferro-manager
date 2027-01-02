#!/usr/bin/env python3
"""Says whether tests failed only because the SSH server of the tests froze.

  server-froze.py OUTPUT

The server of MSYS2 imitates how Linux starts programs. About once in 20 runs it stops for good
while it does that, before it has greeted anybody. Ferro then reports after 20 seconds that there
is no answer. Ends with 0 if every failed test has this reason, and with 1 otherwise.
"""

import re
import sys
from pathlib import Path

REASON = "Timed out waiting on socket"


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    text = Path(sys.argv[1]).read_text(errors="replace")
    failed = re.findall(r"^test .* \.\.\. FAILED", text, re.MULTILINE)
    panics = re.findall(r"panicked at [^\n]*\n([^\n]*)", text)
    # A program that crashed has no result.
    targets = re.search(r"(\d+) targets? failed", text)
    crashed = not targets or int(targets[1]) != text.count("test result: FAILED")
    froze = failed and len(panics) == len(failed) and all(REASON in panic for panic in panics)
    if crashed or not froze:
        sys.exit(1)
    print(f"::warning::The SSH server of the tests froze in {len(failed)} test(s). They run again.")


if __name__ == "__main__":
    main()

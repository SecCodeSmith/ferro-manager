#!/usr/bin/env python3
"""Finds tests that a change removes, switches off or makes weaker.

  removed-tests.py BASE HEAD [--report FILE]   compares two commits, prints the number of findings
  removed-tests.py --compiled FILE...          compares the source with `cargo test -- --list`
                                               from one or more systems

A test that only moves to another file is not a finding. A renamed test is one: whether the new
one checks the same is for a reader to say.
"""

import argparse
import re
import subprocess
import sys
from collections import Counter, defaultdict
from pathlib import Path

TEST = re.compile(r"^([ \t]*)#\[test\][^\n]*\n", re.M)
NAME = re.compile(r"[ \t]*(?:pub(?:\([^)]*\))? )?(?:unsafe )?fn (\w+)")
ASSERT = re.compile(r"\b(?:debug_)?assert\w*!")


def tests_in(path, text):
    """The tests of one file. It relies on the layout of rustfmt, which CI enforces."""
    for match in TEST.finditer(text):
        indent = match[1]
        # Other attributes and comments can stand on both sides of #[test].
        before = text[: match.start()].split("\n")[:-1]
        head = []
        while before and before[-1].startswith((indent + "#[", indent + "//")):
            head.insert(0, before.pop() + "\n")
        name, rest = None, text[match.end() :]
        for line in rest.split("\n"):
            if name := NAME.match(line):
                break
        if not name:
            continue
        end = rest.find("\n" + indent + "}", rest.index(name[0]))
        line_end = rest.find("\n", rest.index(name[0]))
        if rest[line_end - 2 : line_end] == "{}" or end < 0:
            end = line_end
        else:
            end += len(indent) + 2
        code = "".join(head) + match[0] + rest[:end]
        attributes = code[: code.index(name[0])]
        yield {
            "name": name[1],
            "path": path,
            "code": code,
            "ignored": "#[ignore" in attributes,
            "asserts": len(ASSERT.findall(code)),
        }


def git(*args):
    return subprocess.run(["git", *args], check=True, capture_output=True, text=True).stdout


def tests_at(commit):
    found = defaultdict(list)
    for path in git("ls-tree", "-r", "-z", "--name-only", commit).split("\0"):
        if path.endswith(".rs"):
            for test in tests_in(path, git("show", f"{commit}:{path}")):
                found[test["name"]].append(test)
    return found


def pairs(old, new):
    """Tests with the same name, those in the same file first."""
    old, new = list(old), list(new)
    for same_file in (True, False):
        for test in list(old):
            for other in new:
                if other["path"] == test["path"] or not same_file:
                    yield test, other
                    old.remove(test)
                    new.remove(other)
                    break
    for test in old:
        yield test, None


def findings(base, head):
    old, new = tests_at(base), tests_at(head)
    for name in sorted(old):
        for before, after in pairs(old[name], new.get(name, [])):
            if after is None:
                yield "removed", before, None
            elif after["ignored"] and not before["ignored"]:
                yield "switched off", before, after
            elif after["asserts"] < before["asserts"]:
                yield "with fewer checks", before, after


def fenced(code):
    longest = max((len(run) for run in re.findall(r"`+", code)), default=0)
    fence = "`" * max(3, longest + 1)
    return f"{fence}rust\n{code}\n{fence}\n"


def report(base, head, found):
    lines = []
    for kind, before, after in found:
        lines.append(f"### `{before['name']}` is {kind}\n\nIt was in `{before['path']}`.\n")
        log = git("log", "--format=- %h %s", "-S", f"fn {before['name']}(", f"{base}..{head}")
        if kind == "removed" and log:
            lines.append(f"Commits:\n\n{log}")
        lines.append("Before:\n\n" + fenced(before["code"]))
        if after:
            lines.append("After:\n\n" + fenced(after["code"]))
    return "\n".join(lines)


def compare_compiled(listings):
    """Tests that stand in the source and never run, for example in a file nobody includes."""
    found = Counter()
    for listing in listings:
        # Examples in the documentation are listed with their line and have no name to look for.
        # Most tests are on every system, and some are only on one.
        found |= Counter(
            line.removesuffix(": test")
            for line in Path(listing).read_text().splitlines()
            if line.endswith(": test") and " (line " not in line
        )
    compiled = Counter()
    for test, count in found.items():
        compiled[test.split("::")[-1]] += count
    source = Counter()
    for path in git("ls-files", "-z", "--cached", "--others", "--exclude-standard").split("\0"):
        if path.endswith(".rs") and Path(path).exists():
            source.update(test["name"] for test in tests_in(path, Path(path).read_text()))
    for name in source - compiled:
        print(f"never compiled: {name}")
    for name in compiled - source:
        print(f"not found in the source: {name}")
    if source != compiled or not source:
        sys.exit(1)
    print(f"all {source.total()} tests in the source are compiled")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("commits", nargs="*")
    parser.add_argument("--report")
    parser.add_argument("--compiled", nargs="+")
    args = parser.parse_args()
    if args.compiled:
        return compare_compiled(args.compiled)
    if len(args.commits) != 2:
        parser.error("two commits are needed")
    base, head = args.commits
    # What the other branch did in the meantime is not part of this change.
    base = git("merge-base", base, head).strip()
    found = list(findings(base, head))
    for kind, test, _ in found:
        print(f"{test['path']}: {test['name']} is {kind}", file=sys.stderr)
    if args.report:
        Path(args.report).write_text(report(base, head, found))
    print(len(found))


if __name__ == "__main__":
    main()

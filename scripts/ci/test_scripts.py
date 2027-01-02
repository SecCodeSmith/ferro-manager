#!/usr/bin/env python3
"""Tests of the scripts for CI and releases, each in its own small repository."""

import os
import re
import subprocess
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent

LIB = """\
#[cfg(test)]
mod tests {
    /// Scenario: Copy
    #[test]
    fn copies() {
        assert!(true);
        assert_eq!(1, 1);
    }

    #[test]
    fn moves() {
        if true {
            assert!(true);
        }
    }
}
"""


class Repository(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)
        self.work = self.folder / "work"
        self.work.mkdir()
        # Nothing from the settings of the person who runs this.
        self.env = os.environ | {
            "GIT_CONFIG_GLOBAL": "/dev/null",
            "GIT_CONFIG_SYSTEM": "/dev/null",
            "GIT_AUTHOR_NAME": "Test",
            "GIT_AUTHOR_EMAIL": "test@example.org",
            "GIT_COMMITTER_NAME": "Test",
            "GIT_COMMITTER_EMAIL": "test@example.org",
        }
        self.run_in("git", "init", "--quiet", "--initial-branch=main")

    def run_in(self, *command, ok=True, **env):
        result = subprocess.run(
            [str(part) for part in command],
            cwd=self.work, env=self.env | env, capture_output=True, text=True,
        )  # fmt: skip
        if ok is not None:
            self.assertEqual(result.returncode == 0, ok, result.stdout + result.stderr)
        return result.stdout.strip()

    def commit(self, message, **files):
        for name, text in files.items():
            path = self.work / (name.replace("__", "/") + ".rs")
            if text is None:
                path.unlink()
            else:
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(text)
        self.run_in("git", "add", "--all")
        self.run_in("git", "commit", "--quiet", "--allow-empty", "-m", message)
        return self.run_in("git", "rev-parse", "HEAD")


class RemovedTests(Repository):
    def setUp(self):
        super().setUp()
        self.base = self.commit("Start", src__lib=LIB)

    def found(self, **files):
        self.commit("Change it", **files)
        count = self.run_in(HERE / "removed-tests.py", self.base, "HEAD", "--report", "../report")
        return int(count), (self.folder / "report").read_text()

    def test_nothing_removed(self):
        self.assertEqual(self.found(src__lib=LIB + "\nfn more() {}\n"), (0, ""))

    def test_removed(self):
        count, report = self.found(src__lib=LIB[: LIB.index("    #[test]\n    fn moves")] + "}\n")
        self.assertEqual(count, 1)
        self.assertIn("`moves` is removed", report)
        self.assertIn("Change it", report)
        self.assertIn("fn moves() {\n        if true {\n            assert!(true);", report)
        self.assertNotIn("fn copies", report)

    def test_removed_with_its_file(self):
        self.assertEqual(self.found(src__lib=None, src__main="fn main() {}\n")[0], 2)

    def test_commented_out(self):
        self.assertEqual(self.found(src__lib=LIB.replace("    #[test]\n    fn moves", "    // #[test]\n    fn moves"))[0], 1)

    def test_renamed(self):
        count, report = self.found(src__lib=LIB.replace("fn moves", "fn moves_files"))
        self.assertEqual(count, 1)
        self.assertIn("`moves` is removed", report)

    def test_moved_to_another_file(self):
        self.assertEqual(self.found(src__lib=None, tests__all=LIB)[0], 0)

    def test_one_of_two_with_the_same_name(self):
        self.base = self.commit("Second", src__other=LIB)
        self.assertEqual(self.found(src__other=None)[0], 2)

    def test_switched_off(self):
        for ignore in ("#[test]\n    #[ignore]", '#[ignore = "slow"]\n    #[test]'):
            text = LIB.replace("#[test]\n    fn moves", ignore + "\n    fn moves")
            count, report = self.found(src__lib=text)
            self.assertEqual(count, 1)
            self.assertIn("`moves` is switched off", report)

    def test_fewer_checks(self):
        count, report = self.found(src__lib=LIB.replace("        assert_eq!(1, 1);\n", ""))
        self.assertEqual(count, 1)
        self.assertIn("`copies` is with fewer checks", report)

    def test_new_tests_on_main_are_not_removed_ones(self):
        self.run_in("git", "checkout", "--quiet", "-b", "change")
        self.commit("Mine", src__mine="fn mine() {}\n")
        self.run_in("git", "checkout", "--quiet", "main")
        self.commit("Theirs", src__theirs=LIB)
        self.assertEqual(self.run_in(HERE / "removed-tests.py", "main", "change"), "0")

    def test_never_compiled(self):
        listing = self.folder / "list"
        listing.write_text("tests::copies: test\ntests::moves: test\nsrc/lib.rs - (line 3): test\n")
        self.run_in(HERE / "removed-tests.py", "--compiled", listing)
        listing.write_text("tests::copies: test\n")
        output = self.run_in(HERE / "removed-tests.py", "--compiled", listing, ok=False)
        self.assertIn("never compiled: moves", output)

    def test_compiled_on_one_system(self):
        linux, windows = self.folder / "linux", self.folder / "windows"
        linux.write_text("tests::copies: test\n")
        windows.write_text("tests::copies: test\ntests::moves: test\n")
        self.run_in(HERE / "removed-tests.py", "--compiled", linux, windows)

    def test_licences_of_gtk(self):
        """Every library in the installer has a licence and a source, and the texts of Ferro's folder exist."""
        lines = [
            line.split(" | ")
            for line in (ROOT / "packaging/gtk-windows.txt").read_text().splitlines()
            if line and not line.startswith("#")
        ]
        self.assertTrue(lines)
        for line in lines:
            self.assertEqual(len(line), 5, line)
            self.assertTrue(line[3].startswith("https://"), line)
            for text in line[4].split(", "):
                if text.startswith("@/"):
                    self.assertTrue((ROOT / "packaging" / text[2:]).is_file(), text)


class Release(Repository):
    def setUp(self):
        super().setUp()
        (self.work / "RELEASE-NOTES.md").write_text("# Release notes\n\n## 0.1.9\n\nOld.\n")
        for name in ("Cargo.toml", "Cargo.lock"):
            text = (ROOT / name).read_text()
            (self.work / name).write_text(text)
        # Always the same start, whatever the version of Ferro is today.
        old = re.search(r'\[workspace\.package\]\nversion = "([^"]+)"', (self.work / "Cargo.toml").read_text())[1]
        self.own = (ROOT / "Cargo.lock").read_text().count('\nname = "ferro-')
        self.run_in(
            "python3", "-c",
            "import re,sys,pathlib\n"
            "m=pathlib.Path('Cargo.toml');m.write_text(m.read_text().replace(f'version = \"{sys.argv[1]}\"','version = \"0.1.9\"',1))\n"
            "l=pathlib.Path('Cargo.lock');l.write_text(re.sub(r'(name = \"ferro-\\w+\"\\nversion = )\"[^\"]+\"',r'\\1\"0.1.9\"',l.read_text()))",
            old,
        )  # fmt: skip
        self.commit("Start")
        self.run_in("git", "clone", "--quiet", "--bare", ".", "../origin.git")
        self.run_in("git", "remote", "add", "origin", self.folder / "origin.git")

    def bump(self, step):
        return self.run_in(HERE / "bump-version.py", step)

    def on_origin(self, *command):
        return self.run_in("git", "-C", self.folder / "origin.git", *command)

    def test_versions(self):
        for step, version in (("none", "0.1.9"), ("patch", "0.1.10"), ("minor", "0.2.0"), ("major", "1.0.0")):
            self.run_in("git", "checkout", "--quiet", ".")
            self.assertEqual(self.bump(step), version)
            self.assertIn(f'[workspace.package]\nversion = "{version}"', (self.work / "Cargo.toml").read_text())
            lock = (self.work / "Cargo.lock").read_text()
            self.assertEqual(len(re.findall(rf'name = "ferro-\w+"\nversion = "{version}"\n', lock)), self.own)
            # One line for the version and one for each own crate, and nothing else.
            changed = 0 if step == "none" else self.own + 1
            numbers = self.run_in("git", "diff", "--numstat").split()[::3]
            self.assertEqual(sum(map(int, numbers)), changed)

    def test_wrong_step(self):
        self.run_in(HERE / "bump-version.py", "huge", ok=False)

    def test_notes(self):
        notes = self.work / "RELEASE-NOTES.md"
        (self.work / "new.md").write_text("More.\n\n## New\n\n- A\n")
        self.run_in(HERE / "release-notes.py", "0.2.0", ok=False)
        for _ in range(2):  # The second time changes nothing.
            shown = self.run_in(HERE / "release-notes.py", "0.2.0", "new.md")
            self.assertEqual(shown, "More.\n\n### New\n\n- A")
            self.assertEqual(
                notes.read_text(),
                "# Release notes\n\n## 0.2.0\n\nMore.\n\n### New\n\n- A\n\n## 0.1.9\n\nOld.\n",
            )
        # Written notes stay.
        self.assertEqual(self.run_in(HERE / "release-notes.py", "0.1.9", "new.md"), "Old.")
        self.run_in(HERE / "publish-tag.sh", self.bump("minor"))
        self.assertIn("More.", self.on_origin("show", "v0.2.0:RELEASE-NOTES.md"))

    def test_publish(self):
        start = self.run_in("git", "rev-parse", "HEAD")
        version = self.bump("minor")
        self.run_in(HERE / "publish-tag.sh", version)
        self.assertEqual(self.on_origin("log", "-1", "--format=%s", "main"), "Release 0.2.0")
        self.assertEqual(self.on_origin("rev-parse", "v0.2.0^{commit}"), self.on_origin("rev-parse", "main"))
        # Run again after a later step failed.
        self.run_in("git", "tag", "-d", "v0.2.0")
        self.run_in("git", "reset", "--quiet", "--hard", start)
        self.bump("minor")
        self.assertIn("there already", self.run_in(HERE / "publish-tag.sh", version))
        self.assertEqual(self.on_origin("rev-list", "--count", "main"), "2")

    def test_first_release_keeps_the_version(self):
        self.run_in(HERE / "publish-tag.sh", self.bump("none"))
        self.assertEqual(self.on_origin("rev-list", "--count", "main"), "1")
        self.on_origin("rev-parse", "v0.1.9")

    def test_main_moved_on(self):
        self.run_in("git", "clone", "--quiet", "../origin.git", "../other")
        self.run_in("git", "-C", "../other", "commit", "--quiet", "--allow-empty", "-m", "Newer")
        self.run_in("git", "-C", "../other", "push", "--quiet", "origin", "main")
        self.run_in(HERE / "publish-tag.sh", self.bump("patch"), ok=False)
        self.assertEqual(self.on_origin("log", "-1", "--format=%s", "main"), "Newer")
        self.assertEqual(self.on_origin("tag"), "")

    def test_tag_of_another_commit(self):
        self.run_in(HERE / "publish-tag.sh", self.bump("patch"))
        self.commit("More work")
        self.commit("Even more")
        self.run_in(HERE / "publish-tag.sh", "0.1.10", ok=False)


class Comment(Repository):
    def setUp(self):
        super().setUp()
        tools = self.folder / "tools"
        tools.mkdir()
        gh = tools / "gh"
        # Stands in for GitHub: it lists the comment in ID and writes down what it is asked.
        gh.write_text('#!/bin/sh\necho "$@" >> "$LOG"\nfor a; do case $a in body=@*) cp "${a#body=@}" "$LOG.body";; esac; done\n'
                      'case "$*" in *--jq*) [ -z "$ID" ] || echo "$ID";; esac\n')  # fmt: skip
        gh.chmod(0o755)
        self.log = self.folder / "log"
        self.env |= {"PATH": f"{tools}:{os.environ['PATH']}", "LOG": str(self.log)}
        self.env |= {"GITHUB_REPOSITORY": "a/b", "PR": "7", "ID": ""}
        (self.work / "text").write_text("Hello @someone\n")

    def test_new_then_changed(self):
        self.run_in(HERE / "comment.sh", "review", "text", "--only-change")
        self.assertEqual(len(self.log.read_text().splitlines()), 1)
        self.run_in(HERE / "comment.sh", "review", "text")
        self.assertIn("--method POST repos/a/b/issues/7/comments", self.log.read_text())
        self.run_in(HERE / "comment.sh", "review", "text", ID="42")
        self.assertIn("--method PATCH repos/a/b/issues/comments/42", self.log.read_text())
        body = Path(f"{self.log}.body").read_text()
        self.assertTrue(body.startswith("<!-- ferro-review -->\nHello "))
        self.assertNotIn("@someone", body)


class ServerFroze(Repository):
    def check(self, ok, text):
        (self.work / "tests.txt").write_text(text)
        self.run_in(HERE / "server-froze.py", "tests.txt", ok=ok)

    def test_reasons(self):
        end = "test result: FAILED. 1 passed\nerror: 1 target failed:\n"
        froze = (
            "thread 'a' (1) panicked at tests\\a.rs:1:2:\n"
            'called `Result::unwrap()` on an `Err` value: Unreachable { host: "127.0.0.1", '
            'reason: "Timed out waiting on socket" }\ntest a ... FAILED\n'
        )
        other = "thread 'b' (1) panicked at tests\\a.rs:3:4:\nassertion failed\ntest b ... FAILED\n"
        self.check(True, froze + end)
        self.check(False, froze + other + end)
        self.check(False, other + end)
        self.check(False, froze + end.replace("1 target", "2 targets"))
        self.check(False, "test a ... ok\nerror: could not compile\n")


if __name__ == "__main__":
    unittest.main()

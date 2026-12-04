import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from mutants_judge import changed_lines, survivors_on_changed_lines

DIFF = """\
diff --git a/crate/src/lib.rs b/crate/src/lib.rs
index 1111111..2222222 100644
--- a/crate/src/lib.rs
+++ b/crate/src/lib.rs
@@ -3 +3 @@ pub fn label(n: i32) -> &'static str {
-    old
+    new
@@ -10,0 +11,3 @@ pub fn label(n: i32) -> &'static str {
+pub fn double(x: i32) -> i32 {
+    x * 2
+}
@@ -20,2 +23,0 @@ fn removed() {
-    gone
-    gone
diff --git a/crate/src/new.rs b/crate/src/new.rs
new file mode 100644
--- /dev/null
+++ b/crate/src/new.rs
@@ -0,0 +1,2 @@
+pub fn a() {}
+pub fn b() {}
diff --git a/crate/src/old.rs b/crate/src/old.rs
deleted file mode 100644
--- a/crate/src/old.rs
+++ /dev/null
@@ -1 +0,0 @@
-pub fn c() {}
"""


def mutant(file, start, end, description="replace x with y"):
    return {"file": file, "start_line": start, "end_line": end, "description": description}


class ChangedLinesTest(unittest.TestCase):
    def test_reads_added_and_modified_lines_of_each_file(self):
        self.assertEqual(
            changed_lines(DIFF),
            {"crate/src/lib.rs": {3, 11, 12, 13}, "crate/src/new.rs": {1, 2}},
        )

    def test_empty_diff_has_no_changed_lines(self):
        self.assertEqual(changed_lines(""), {})


class SurvivorsOnChangedLinesTest(unittest.TestCase):
    changed = {"crate/src/lib.rs": {3, 11, 12, 13}}

    def test_survivor_on_a_changed_line_is_reported(self):
        m = mutant("crate/src/lib.rs", 12, 12)
        self.assertEqual(survivors_on_changed_lines([m], self.changed), [m])

    def test_survivor_whose_span_overlaps_a_changed_line_is_reported(self):
        m = mutant("crate/src/lib.rs", 1, 3)
        self.assertEqual(survivors_on_changed_lines([m], self.changed), [m])

    def test_survivor_outside_changed_lines_is_not_reported(self):
        survivors = [mutant("crate/src/lib.rs", 4, 10), mutant("crate/src/other.rs", 3, 3)]
        self.assertEqual(survivors_on_changed_lines(survivors, self.changed), [])


class MainTest(unittest.TestCase):
    """一時的な git リポジトリで、共通の形式の報告を判定する。"""

    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.repo = Path(self._tmp.name)
        for args in (
            ["init", "-q", "-b", "main"],
            ["config", "user.email", "test@example.com"],
            ["config", "user.name", "test"],
        ):
            self.git(*args)
        (self.repo / "a.rs").write_text("one\ntwo\n")
        self.git("add", "-A")
        self.git("commit", "-q", "-m", "base")
        self.git("branch", "base")
        (self.repo / "a.rs").write_text("one\nTWO\nthree\n")
        self.git("commit", "-q", "-am", "head")

    def tearDown(self):
        self._tmp.cleanup()

    def git(self, *args):
        subprocess.run(["git", *args], cwd=self.repo, check=True, capture_output=True)

    def judge(self, survivors):
        report = self.repo / "survivors.json"
        report.write_text(json.dumps(survivors))
        return subprocess.run(
            [sys.executable, str(Path(__file__).with_name("mutants_judge.py")), "--base", "base", "--report", str(report)],
            cwd=self.repo,
            capture_output=True,
            text=True,
        )

    def test_survivor_on_changed_line_fails(self):
        result = self.judge([mutant("a.rs", 3, 3, "replace three with four")])
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn("a.rs:3 replace three with four", result.stdout)

    def test_survivor_on_unchanged_line_passes(self):
        result = self.judge([mutant("a.rs", 1, 1)])
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_no_survivors_passes(self):
        result = self.judge([])
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)


if __name__ == "__main__":
    unittest.main()

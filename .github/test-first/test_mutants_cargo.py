import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from mutants_cargo import to_common

HERE = Path(__file__).parent


def outcome(summary, file="src/lib.rs", line=6, end=6, name="src/lib.rs:6:7: replace * with + in double"):
    return {
        "scenario": {
            "Mutant": {
                "name": name,
                "file": file,
                "span": {"start": {"line": line, "column": 7}, "end": {"line": end, "column": 8}},
            }
        },
        "summary": summary,
    }


class ToCommonTest(unittest.TestCase):
    def test_missed_mutants_become_survivors_with_repository_paths(self):
        outcomes = {"outcomes": [{"scenario": "Baseline", "summary": "Success"}, outcome("MissedMutant", line=5, end=7)]}
        self.assertEqual(
            to_common(outcomes, "plugins/demo"),
            [
                {
                    "file": "plugins/demo/src/lib.rs",
                    "start_line": 5,
                    "end_line": 7,
                    "description": "replace * with + in double",
                }
            ],
        )

    def test_caught_timeout_and_unviable_mutants_are_not_survivors(self):
        outcomes = {"outcomes": [outcome("CaughtMutant"), outcome("Timeout"), outcome("Unviable")]}
        self.assertEqual(to_common(outcomes, "demo"), [])


CARGO_TOML = '[package]\nname = "demo"\nversion = "0.1.0"\nedition = "2021"\n'
BASE_LIB = "pub fn one() -> i32 {\n    1\n}\n"
HEAD_LIB = BASE_LIB + "\npub fn double(x: i32) -> i32 {\n    x * 2\n}\n"
WEAK_TEST = "#[test]\nfn doubles() {\n    let _ = demo::double(3);\n}\n"
STRONG_TEST = "#[test]\nfn doubles() {\n    assert_eq!(demo::double(3), 6);\n}\n"


class EndToEndTest(unittest.TestCase):
    """一時的な git リポジトリの小さなクレートで、アダプタと共通の判定を続けて動かす。"""

    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.repo = Path(self._tmp.name)
        for args in (
            ["init", "-q", "-b", "main"],
            ["config", "user.email", "test@example.com"],
            ["config", "user.name", "test"],
        ):
            self.git(*args)
        crate = self.repo / "demo"
        (crate / "src").mkdir(parents=True)
        (crate / "tests").mkdir()
        (crate / "Cargo.toml").write_text(CARGO_TOML)
        (crate / "src" / "lib.rs").write_text(BASE_LIB)
        subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=crate, check=True, capture_output=True)
        (self.repo / ".gitignore").write_text("target/\nmutants.out*/\n")
        self.git("add", "-A")
        self.git("commit", "-q", "-m", "base")
        self.git("branch", "base")

    def tearDown(self):
        self._tmp.cleanup()

    def git(self, *args):
        subprocess.run(["git", *args], cwd=self.repo, check=True, capture_output=True)

    def check(self, test, lib=HEAD_LIB):
        crate = self.repo / "demo"
        (crate / "src" / "lib.rs").write_text(lib)
        (crate / "tests" / "double.rs").write_text(test)
        self.git("add", "-A")
        self.git("commit", "-q", "-m", "head")
        report = self.repo.parent / f"{self.repo.name}-survivors.json"
        self.addCleanup(report.unlink, missing_ok=True)
        adapter = subprocess.run(
            [sys.executable, str(HERE / "mutants_cargo.py"), "--crate", "demo", "--base", "base", "--output", str(report)],
            cwd=self.repo,
            capture_output=True,
            text=True,
        )
        self.assertEqual(adapter.returncode, 0, adapter.stdout + adapter.stderr)
        return subprocess.run(
            [sys.executable, str(HERE / "mutants_judge.py"), "--base", "base", "--report", str(report)],
            cwd=self.repo,
            capture_output=True,
            text=True,
        ), json.loads(report.read_text())

    def test_test_that_checks_nothing_fails(self):
        result, survivors = self.check(WEAK_TEST)
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertTrue(all(m["file"] == "demo/src/lib.rs" for m in survivors), survivors)
        self.assertIn("demo/src/lib.rs:6", result.stdout)

    def test_test_that_checks_the_result_passes(self):
        result, survivors = self.check(STRONG_TEST)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(survivors, [])

    def test_change_without_implementation_passes(self):
        result, survivors = self.check("#[test]\nfn one() {\n    let _ = demo::one();\n}\n", lib=BASE_LIB)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(survivors, [])

    def test_source_tree_is_left_unchanged(self):
        self.check(WEAK_TEST)
        status = subprocess.run(["git", "status", "--porcelain"], cwd=self.repo, capture_output=True, text=True)
        self.assertEqual(status.stdout, "")


if __name__ == "__main__":
    unittest.main()

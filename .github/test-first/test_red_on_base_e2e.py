"""一時的な git リポジトリの小さなクレートで、red_on_base.py の全体を動かす。"""

import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("red_on_base.py")

CARGO_TOML = """\
[package]
name = "demo"
version = "0.1.0"
edition = "2021"
"""

BASE_LIB = "pub fn label(n: i32) -> &'static str {\n    if n > 0 { \"positive\" } else { \"other\" }\n}\n"
HEAD_LIB = (
    "pub fn label(n: i32) -> &'static str {\n"
    "    if n > 0 { \"positive\" } else if n < 0 { \"negative\" } else { \"other\" }\n"
    "}\n"
)
EXISTING_TEST = "#[test]\nfn positive() {\n    assert_eq!(demo::label(1), \"positive\");\n}\n"


def git(repo, *args):
    subprocess.run(["git", *args], cwd=repo, check=True, capture_output=True)


class RedOnBaseEndToEndTest(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.repo = Path(self._tmp.name)
        git(self.repo, "init", "-q", "-b", "main")
        git(self.repo, "config", "user.email", "test@example.com")
        git(self.repo, "config", "user.name", "test")
        crate = self.repo / "demo"
        (crate / "src").mkdir(parents=True)
        (crate / "tests").mkdir()
        (crate / "Cargo.toml").write_text(CARGO_TOML)
        (crate / "src" / "lib.rs").write_text(BASE_LIB)
        (crate / "tests" / "label.rs").write_text(EXISTING_TEST)
        subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=crate, check=True, capture_output=True)
        (self.repo / ".gitignore").write_text("target/\n")
        self.commit("base")
        git(self.repo, "branch", "base")

    def tearDown(self):
        self._tmp.cleanup()

    def commit(self, message):
        git(self.repo, "add", "-A")
        git(self.repo, "commit", "-q", "-m", message)

    def change(self, lib, test):
        crate = self.repo / "demo"
        if lib is not None:
            (crate / "src" / "lib.rs").write_text(lib)
        if test is not None:
            (crate / "tests" / "label.rs").write_text(EXISTING_TEST + test)
        self.commit("head")

    def run_check(self):
        return subprocess.run(
            [sys.executable, str(SCRIPT), "--crate", "demo", "--base", "base"],
            cwd=self.repo,
            capture_output=True,
            text=True,
        )

    def test_new_test_failing_on_base_passes(self):
        # 先に head のツリーをビルドしておき、ビルドの結果が他のツリーで使い回されないことも確かめる
        self.change(HEAD_LIB, "#[test]\nfn negative() {\n    assert_eq!(demo::label(-1), \"negative\");\n}\n")
        subprocess.run(["cargo", "test", "--offline"], cwd=self.repo / "demo", check=True, capture_output=True)
        result = self.run_check()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_new_test_passing_on_base_fails(self):
        self.change(HEAD_LIB, "#[test]\nfn zero() {\n    assert_eq!(demo::label(0), \"other\");\n}\n")
        result = self.run_check()
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn("tests/label.rs zero が base の実装でも成功した", result.stdout)

    def test_implementation_change_without_new_test_fails(self):
        self.change(HEAD_LIB, None)
        result = self.run_check()
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn("新しいテストがない", result.stdout)

    def test_test_only_change_is_not_checked(self):
        self.change(None, "#[test]\nfn zero() {\n    assert_eq!(demo::label(0), \"other\");\n}\n")
        result = self.run_check()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_worktrees_are_removed(self):
        self.change(HEAD_LIB, None)
        self.run_check()
        listed = subprocess.run(["git", "worktree", "list"], cwd=self.repo, capture_output=True, text=True)
        self.assertEqual(len(listed.stdout.splitlines()), 1, listed.stdout)


if __name__ == "__main__":
    unittest.main()

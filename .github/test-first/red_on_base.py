"""PR で追加したテストが、base の実装に対して失敗することを確かめる。

実装(<crate>/src)を変えた PR は、次を満たす。

- tests/ に新しいテストがある
- 新しいテストは、head のテストと base の実装を組み合わせたツリーで失敗する(ビルドの失敗を含む)

使い方 python3 red_on_base.py --crate <リポジトリ直下からのクレートのパス> --base <base のコミット>
"""

import argparse
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

BUILD_FAILED = None

_RUNNING = re.compile(r"^\s*Running (.+?) \(")
_LISTED = re.compile(r"^(\S+): test$")
_RESULT = re.compile(r"^test (\S+) \.\.\. (ok|FAILED|ignored)\b")


def parse_listing(output):
    targets = {}
    current = None
    for line in output.splitlines():
        if m := _RUNNING.match(line):
            current = m.group(1)
            targets[current] = set()
        elif current is not None and (m := _LISTED.match(line)):
            targets[current].add(m.group(1))
    return targets


def integration_test_name(target):
    path = Path(target)
    if path.parts[:1] != ("tests",):
        return None
    if len(path.parts) == 2:
        return path.stem
    if len(path.parts) == 3 and path.name == "main.rs":
        return path.parts[1]
    return None


def parse_results(output):
    results = {}
    for line in output.splitlines():
        if m := _RESULT.match(line):
            results.setdefault(m.group(1), m.group(2))
    return results


def new_tests(head, base):
    new = {}
    for target, names in head.items():
        added = names - base.get(target, set())
        if added:
            new[target] = added
    return new


def judge(src_changed, new, outcomes):
    if not src_changed:
        return []
    if not new:
        return ["実装を変えたのに、tests/ に新しいテストがない"]
    violations = []
    for target in sorted(new):
        names = sorted(new[target])
        if integration_test_name(target) is None:
            violations.append(
                f"{target} {', '.join(names)} は実装と同じファイルにあり、base の実装と組み合わせられない。tests/ に置く"
            )
            continue
        outcome = outcomes.get(target, {})
        if outcome is BUILD_FAILED:
            continue
        for name in names:
            status = outcome.get(name)
            if status == "FAILED":
                continue
            if status == "ok":
                reason = " base の実装でも成功した"
            elif status == "ignored":
                reason = "無視されていて、失敗することを確かめられない"
            else:
                reason = " base の実装で実行されなかった"
            violations.append(f"{target} {name} が{reason}")
    return violations


def _run(args, cwd, env=None):
    return subprocess.run(
        args, cwd=cwd, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True
    )


def _git(*args, cwd):
    result = _run(["git", *args], cwd)
    if result.returncode != 0:
        sys.exit(f"git {' '.join(args)} が失敗した\n{result.stdout}")
    return result.stdout


def _cargo_env(target_dir):
    # ツリーごとにビルド先を分ける。共有すると、cargo が別のツリーのビルドの結果を使い回す
    return {**os.environ, "CARGO_TARGET_DIR": str(target_dir)}


def _listing(crate_dir, env):
    result = _run(["cargo", "test", "--locked", "--tests", "--", "--list"], crate_dir, env)
    if result.returncode != 0:
        sys.exit(f"{crate_dir} でテストの一覧を取得できない\n{result.stdout}")
    return parse_listing(result.stdout)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--crate", required=True)
    parser.add_argument("--base", required=True)
    args = parser.parse_args()

    root = Path(_git("rev-parse", "--show-toplevel", cwd=Path.cwd()).strip())
    src = f"{args.crate}/src"
    merge_base = _git("merge-base", args.base, "HEAD", cwd=root).strip()
    src_changed = bool(_git("diff", "--name-only", merge_base, "HEAD", "--", src, cwd=root).strip())
    if not src_changed:
        print(f"{src} は変わっていないため、検査しない")
        return 0

    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)
        base_tree = tmp / "base"
        mixed_tree = tmp / "mixed"
        _git("worktree", "add", "--detach", str(base_tree), merge_base, cwd=root)
        _git("worktree", "add", "--detach", str(mixed_tree), "HEAD", cwd=root)
        try:
            _git("restore", f"--source={merge_base}", "--", src, cwd=mixed_tree)
            head = _listing(root / args.crate, _cargo_env(tmp / "head-target"))
            base = _listing(base_tree / args.crate, _cargo_env(tmp / "base-target"))
            new = new_tests(head, base)
            outcomes = {}
            for target in new:
                name = integration_test_name(target)
                if name is None:
                    continue
                result = _run(
                    ["cargo", "test", "--locked", "--test", name],
                    mixed_tree / args.crate,
                    _cargo_env(tmp / "mixed-target"),
                )
                results = parse_results(result.stdout)
                outcomes[target] = BUILD_FAILED if result.returncode != 0 and not results else results
        finally:
            _git("worktree", "remove", "--force", str(base_tree), cwd=root)
            _git("worktree", "remove", "--force", str(mixed_tree), cwd=root)

    for target in sorted(new):
        state = "ビルドに失敗" if outcomes.get(target, {}) is BUILD_FAILED else "実行"
        print(f"{target} の新しいテスト {', '.join(sorted(new[target]))} を base の実装で{state}した")
    violations = judge(src_changed, new, outcomes)
    for v in violations:
        print(f"::error::{v}")
    return 1 if violations else 0


if __name__ == "__main__":
    sys.exit(main())

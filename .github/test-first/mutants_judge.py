"""PR で変更した行に、生き残ったミュータントがないことを確かめる。言語に依存しない判定。

ミュータントを作って試すのは、言語ごとのアダプタ(mutants_cargo.py など)が行う。アダプタは、
生き残ったミュータント(テストが失敗しなかったもの)を、次の形式の JSON の配列として書き出す。

    [{"file": "<リポジトリ直下からのパス>", "start_line": 1, "end_line": 1, "description": "<変異の内容>"}]

行の範囲は両端を含む。範囲が変更した行と重なるミュータントを違反とする。

使い方 python3 mutants_judge.py --base <base のコミット> --report <アダプタが書き出した JSON>
"""

import argparse
import json
import re
import subprocess
import sys

_FILE = re.compile(r"^\+\+\+ (?:b/(.+)|/dev/null)$")
_HUNK = re.compile(r"^@@ -\S+ \+(\d+)(?:,(\d+))? @@")


def changed_lines(diff):
    """`git diff -U0` の出力から、head の側で追加、変更した行の番号をファイルごとに返す。"""
    changed = {}
    current = None
    for line in diff.splitlines():
        if m := _FILE.match(line):
            current = m.group(1)
        elif current is not None and (m := _HUNK.match(line)):
            start = int(m.group(1))
            count = 1 if m.group(2) is None else int(m.group(2))
            if count:
                changed.setdefault(current, set()).update(range(start, start + count))
    return changed


def survivors_on_changed_lines(survivors, changed):
    return [
        m
        for m in survivors
        if any(line in changed.get(m["file"], ()) for line in range(m["start_line"], m["end_line"] + 1))
    ]


def _git(*args):
    result = subprocess.run(["git", *args], capture_output=True, text=True)
    if result.returncode != 0:
        sys.exit(f"git {' '.join(args)} が失敗した\n{result.stderr}")
    return result.stdout


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--base", required=True)
    parser.add_argument("--report", required=True)
    args = parser.parse_args()

    with open(args.report, encoding="utf-8") as f:
        survivors = json.load(f)
    merge_base = _git("merge-base", args.base, "HEAD").strip()
    changed = changed_lines(_git("-c", "core.quotePath=false", "diff", "-U0", "--no-color", merge_base, "HEAD"))
    violations = survivors_on_changed_lines(survivors, changed)
    for m in violations:
        print(f"::error::{m['file']}:{m['start_line']} {m['description']} が生き残った。テストがこの変更を確かめていない")
    print(f"変更した行で生き残ったミュータント {len(violations)} 件")
    return 1 if violations else 0


if __name__ == "__main__":
    sys.exit(main())

"""Rust のクレートで、PR の差分にミュータントを作って試し、生き残ったものを共通の形式で書き出す。

ミュータントの生成と実行は cargo-mutants が行う。共通の形式は mutants_judge.py に書いてある。

ソースのツリーの上で変異させる(--in-place)。テストがクレートの外のファイルを参照していると、
クレートを複製して試す既定の方法では、テストが動かないため。cargo-mutants は試し終えると元に戻す。

使い方 python3 mutants_cargo.py --crate <リポジトリ直下からのクレートのパス> --base <base のコミット> --output <JSON>
"""

import argparse
import json
import subprocess
import sys
import tempfile
from pathlib import Path

# cargo-mutants の終了コード。0 はすべて検出、2 は生き残りあり、3 は時間切れあり。それ以外は実行の失敗
_COMPLETED = {0, 2, 3}


def to_common(outcomes, crate):
    survivors = []
    for o in outcomes["outcomes"]:
        if o["summary"] != "MissedMutant":
            continue
        mutant = o["scenario"]["Mutant"]
        survivors.append(
            {
                "file": f"{crate}/{mutant['file']}",
                "start_line": mutant["span"]["start"]["line"],
                "end_line": mutant["span"]["end"]["line"],
                "description": mutant["name"].split(": ", 1)[1],
            }
        )
    return survivors


def _run(args, cwd):
    return subprocess.run(args, cwd=cwd, capture_output=True, text=True)


def _git(*args, cwd):
    result = _run(["git", *args], cwd)
    if result.returncode != 0:
        sys.exit(f"git {' '.join(args)} が失敗した\n{result.stderr}")
    return result.stdout


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--crate", required=True)
    parser.add_argument("--base", required=True)
    parser.add_argument("--output", required=True)
    args = parser.parse_args()

    root = Path(_git("rev-parse", "--show-toplevel", cwd=Path.cwd()).strip())
    crate_dir = root / args.crate
    merge_base = _git("merge-base", args.base, "HEAD", cwd=root).strip()
    # cargo-mutants は差分のパスをクレートからの相対として読む
    diff = _git("diff", "--relative", merge_base, "HEAD", "--", ".", cwd=crate_dir)

    survivors = []
    if diff:
        with tempfile.TemporaryDirectory() as tmp:
            diff_file = Path(tmp) / "pr.diff"
            diff_file.write_text(diff)
            result = _run(
                ["cargo", "mutants", "--in-place", "--in-diff", str(diff_file), "--output", tmp],
                crate_dir,
            )
            if result.returncode not in _COMPLETED:
                sys.exit(f"cargo mutants が失敗した (終了コード {result.returncode})\n{result.stdout}{result.stderr}")
            outcomes_file = Path(tmp) / "mutants.out" / "outcomes.json"
            if outcomes_file.exists():
                survivors = to_common(json.loads(outcomes_file.read_text()), args.crate)
            print(result.stdout)

    Path(args.output).write_text(json.dumps(survivors, ensure_ascii=False, indent=2))
    print(f"生き残ったミュータント {len(survivors)} 件を {args.output} に書き出した")
    return 0


if __name__ == "__main__":
    sys.exit(main())

# test-gate

PR で変更した実装が、テストで確かめられていることを検査する。判定は決定的で、同じ入力は常に同じ結果になる。

## 検査

| 検査 | 確かめること | 落ちる例 |
|---|---|---|
| `diff-coverage` | 変更した実装の行が、すべてテストで実行されている | 新しい分岐を通るテストがない |
| `red-on-base` | 新しく足したテストが、base の実装に対して失敗する(結果が出ない場合を含む)。実装を変えたのに新しいテストがなければ落ちる | 振る舞いを変えたのに、既存の振る舞いしか確かめないテストを足した |
| `mutants` | 変更した行に作ったミュータント(わざと入れたバグ)を、テストが検出する | 新しい関数を呼ぶだけで、結果を確かめないテスト |

テストを実装より先に書いたかという作業の順序は、成果物からは確かめられないため、検査しない。

`red-on-base` は、新しい関数を呼ぶテストについては、base でビルドや読み込みに失敗するだけで通る。そのテストが結果を確かめているかは `mutants` が受け持つ。逆に、定数やデータだけの変更にはミュータントが作られないため、`mutants` では確かめられず、`red-on-base` が受け持つ。

## 仕組み

言語に依存する部分は、プロジェクトの設定のコマンドと、ミューテーションテストの道具のアダプタだけにしている。

- カバレッジは lcov で、テストの結果は JUnit XML で受け取る。どちらも多くの言語の道具が出せる形式なので、言語を足すときは設定のコマンドを書くだけで済む
- ミューテーションテストには共通の形式が普及していないため、道具ごとにアダプタ(`src/adapters/`)を持つ。アダプタがするのは、ミュータントの候補の一覧(ファイルと行の範囲)を返すことと、選ばれたものを試して生き残ったものを返すことの 2 つだけ。どれを試すかは共通の部分が決める

### red-on-base のツリー

テストのコマンドを 3 回実行する。どのツリーも head から作るので、テストの実行に使う設定(`.config/nextest.toml` など)は、base でも head のものを使う。

| ツリー | 実装 | テスト | 使い方 |
|---|---|---|---|
| head | head | head | 新しいテストを求める |
| base | base | base | head にしかないテストを、新しいテストとする |
| 組み合わせ | base | head | 新しいテストが失敗するかを見る |

実装とテストの区別は、設定の glob で決める。テストの glob に一致するファイルは、実装の glob に一致しても実装とみなさない(Go の `*_test.go` など)。実装と同じファイルに書いたテスト(Rust の `#[cfg(test)]` など)は、実装と切り離せないため、新しいテストとして扱えない。

### red-on-base で実行するテスト

設定に `test_files_command` があれば、まず、差分で変更したテストのファイルにあるテストだけを実行する。ファイルは、テストの glob に一致するもののうち、それぞれのツリーにあるものに限る。base にひとつもなければ、base では実行せず、テストがないとみなす。

新しいテストは、ふつうは変更したテストのファイルにある。それでも、絞った実行で新しいテストが見つからないとき、または結果が得られないときは、テストをすべて実行して判定し直す。共有の fixture やテストの補助のファイルを変えると、変更していないファイルのテストが新しくなることがあるため。新しいテストが見つかれば、すべて実行することはない。

head と base で新しいテストがなければ、組み合わせたツリーではテストを実行しない。

### mutants の上限

変更した行と重なるミュータントだけを対象にし、行ごとに 1 つ、PR ごとに `max` 個まで試す。多すぎるときは、ファイルと行の順に並べて等間隔に選ぶ。同じ差分からは常に同じミュータントを選ぶ。

時間は、おおよそ `max` × テスト全体の時間で頭打ちになる。同じ行に作る 2 つ目以降のミュータントは、その行が確かめられていないことを示すうえで、新しい情報をほとんど足さないため、行ごとに 1 つに絞っている。

## 使い方

### 設定

プロジェクトのディレクトリに `test-gate.toml` を置く。パスと glob は、そのディレクトリからの相対パス。

```toml
implementation = ["src/**"]   # 実装のファイル
tests = ["tests/**"]          # テストのファイル
# テストをすべて実行し、JUnit XML を $TEST_GATE_JUNIT に書き出す。終了コードは問わない
test_command = "..."
# 省いてよい。$TEST_GATE_TEST_FILES(改行で区切ったファイルのパス)のファイルにあるテストだけを実行し、
# JUnit XML を $TEST_GATE_JUNIT に書き出す。red-on-base が使う
test_files_command = "..."
# テストを実行してカバレッジを測り、lcov を $TEST_GATE_LCOV に書き出す。失敗すると検査を実行できない
coverage_command = "..."

[mutants]
tool = "cargo-mutants"        # cargo-mutants または mutmut
max = 20                      # 1 つの PR で試すミュータントの上限(既定は 20)
```

### ワークフロー

呼び出し元のリポジトリに、次のようなワークフローを置く。`setup` はシェルのコマンドで、言語のツールチェーンや依存を入れる。`setup-coverage`、`setup-tests`、`setup-mutants` は、それぞれの検査だけで実行する。

```yaml
on:
  pull_request:
    types: [opened, synchronize, reopened, labeled, unlabeled]
jobs:
  test-gate:
    uses: koicro/agent-plugins/.github/workflows/test-gate.yml@<コミット>
    with:
      project: path/to/project
      setup: ...
```

振る舞いを変えない PR(リファクタリングなど)には、ラベル `no-behavior-change` を付けると、`red-on-base` だけを省く。`diff-coverage` と `mutants` は省かない。

ブランチの保護で、3 つの検査を必須にする。

### 手元で使う

リポジトリに何も置かずに、手元で使える。test-gate はプラグイン `koicro-dev` に同梱していて、プラグインを入れると、
Claude Code のセッションの開始時に `cargo` でビルドされる。Rust のツールチェーン(cargo)が要る。

#### Claude Code の push の前に、必ず検査する

プラグインの hook(PreToolUse)は、Claude Code が Bash で `git push` を実行する前に、`test-gate all` を実行する。

| 状況 | 扱い |
|---|---|
| 設定がない | 何もせず通す |
| 違反がある | push を止め、違反を Claude Code に伝える |
| 検査を実行できない(pytest がない、ビルドできない、など) | push を通し、実行できなかったことを Claude Code と利用者に警告する |
| hook の制限時間(30 分)を超えた | push を通す |

一部の検査を実行できなくても、ほかの検査で違反が見つかれば止める。`git push` は、コマンドを `;`、`&`、`|`、
改行で区切り、`git`(大域のオプション `-C` などを含む)の次が `push` のものを探す。git の別名や、内部で push
する別のコマンドは見つけられない。人が端末から push する場合は検査しない。

#### 設定の置き場所

リポジトリに設定を置かないときは、利用者の設定を、リモート(`origin`)の URL から決まる名前で置く。

```text
~/.config/test-gate/<ホスト>/<パス>.toml
```

例えば `https://github.com/acme/demo.git` と `git@github.com:acme/demo.git` は、どちらも
`~/.config/test-gate/github.com/acme/demo.toml` になる。`$XDG_CONFIG_HOME` があれば、`~/.config` の代わりに使う。
利用者の設定では、`project` でプロジェクトのディレクトリ(リポジトリのルートからの相対パス)を指定する。
省くとリポジトリのルートになる。

```toml
project = "services/api"
implementation = ["src/**/*.py"]
# 以下、test-gate.toml と同じ
```

利用者の設定がなければ、リポジトリのルートの `test-gate.toml` を使う。

#### コマンドとして実行する

hook を通さずに実行するときは、ソースからビルドして入れる。

```bash
git clone https://github.com/koicro/agent-plugins.git
```

```bash
cargo install --locked --path agent-plugins/plugins/koicro-dev/tools/test-gate
```

`all` は 3 つの検査を順に実行し、違反をまとめて出す。`--project` を省くと、上の置き場所から設定を探す。
`--config` で設定のファイルを直接指定することもできる。`--base` を省くと `origin/HEAD`(リモートの既定の
ブランチ)を base にする。検査するのは、base と HEAD の差分で、コミットしていない変更は含まない。

```bash
test-gate all
```

ひとつの検査だけを実行するときは、`all` の代わりに `diff-coverage`、`red-on-base`、`mutants` を指定する。
違反は標準出力に、途中の経過は標準エラー出力に出す。

検査のツール(pytest、coverage、mutmut など)は、プロジェクトの環境(venv など)に入れる。hook から実行するときも
見つかるように、設定のコマンドでは venv の中のコマンドを指定するとよい(`.venv/bin/pytest` など)。
`diff-coverage` と `red-on-base` はテストのコマンドを作業ツリーで実行するので、`.coverage` などを残すことがある。
リポジトリの `.gitignore` を変えずに隠すには、手元だけで効く `.git/info/exclude` に書く。

```text
.coverage
```

終了コードは、0 が違反なし、1 が違反あり、2 が検査を実行できなかったこと。

## 言語ごとの設定

### Rust

JUnit XML は cargo-nextest で、lcov は cargo-llvm-cov で出す。プロジェクトに `.config/nextest.toml` を置く。

```toml
[profile.ci.junit]
path = "junit.xml"
```

```toml
implementation = ["src/**"]
tests = ["tests/**"]
test_command = "rm -f target/nextest/ci/junit.xml; cargo nextest run --locked --profile ci --no-fail-fast; cp target/nextest/ci/junit.xml \"$TEST_GATE_JUNIT\""
test_files_command = "rm -f target/nextest/ci/junit.xml; set --; for f in $TEST_GATE_TEST_FILES; do case $f in tests/*/*) ;; tests/*.rs) f=${f#tests/}; set -- \"$@\" --test \"${f%.rs}\" ;; esac; done; [ $# -gt 0 ] && cargo nextest run --locked --profile ci --no-fail-fast \"$@\"; cp target/nextest/ci/junit.xml \"$TEST_GATE_JUNIT\""
coverage_command = "cargo llvm-cov --locked --lcov --output-path \"$TEST_GATE_LCOV\""

[mutants]
tool = "cargo-mutants"
```

`test_files_command` は、`tests/<名前>.rs` を `--test <名前>` にして、その統合テストだけを実行する。`tests/common/mod.rs` のような補助のファイルだけを変えたときは、何も実行せずに JUnit XML を出さないので、test-gate はテストをすべて実行し直す。

```yaml
      setup-coverage: |
        rustup component add llvm-tools-preview
        cargo install cargo-llvm-cov --locked --version 0.9.3
      setup-tests: cargo install cargo-nextest --locked --version 0.9.152
      setup-mutants: cargo install cargo-mutants --locked --version 27.1.0
```

cargo-mutants は、ソースのツリーの上でそのまま変異させる(`--in-place`)。テストがクレートの外のファイルを参照していても動くようにするため。

### Python

JUnit XML は pytest で、lcov は coverage.py で出す。ミューテーションテストは mutmut(3.x)で、`pyproject.toml` に `[tool.mutmut]` の `source_paths` を書く。mutmut が作業用の複製(`mutants/`)を作るとき、pytest がそこのテストを集めないように、pytest の `testpaths` でテストの場所を限る。

```toml
implementation = ["src/**/*.py"]
tests = ["tests/**"]
test_command = "pytest -q --junitxml=\"$TEST_GATE_JUNIT\""
test_files_command = "pytest -q --junitxml=\"$TEST_GATE_JUNIT\" $TEST_GATE_TEST_FILES"
coverage_command = "coverage run --source=src -m pytest -q && coverage lcov -o \"$TEST_GATE_LCOV\""

[mutants]
tool = "mutmut"
```

```yaml
      setup: |
        python3 -m venv "$RUNNER_TEMP/venv"
        "$RUNNER_TEMP/venv/bin/pip" install -e . pytest coverage mutmut
        echo "$RUNNER_TEMP/venv/bin" >> "$GITHUB_PATH"
```

test-gate は mutmut を、作業ツリーではなく `.git/test-gate/mutmut` に置く HEAD の worktree で動かす。そのため、作業ツリーに `mutants/` は残らず、コミットしていない変更は mutmut に使われない。worktree では、`[tool.mutmut]` に `only_mutate` を足して、変更したファイルだけを変異させる。プロジェクトが `only_mutate` を決めているとき、また mutmut の設定が `setup.cfg` だけにあるときは足さない。worktree は消さずに次の実行でも使うので、2 回目からは mutmut の作業の結果が再利用されて速くなる。不要になったら `git worktree remove --force .git/test-gate/mutmut` で消せる。

mutmut は、テストを計測する実行を pytest-xdist で並列にできる。プロジェクトの `pyproject.toml` の `[tool.mutmut]` に `pytest_add_cli_args_stats_run = ["-n", "auto"]` を書く。4 コアの環境の pypa/packaging では、縮んだのは 5 秒ほどだった。

mutmut は、`[tool.mutmut]` がなくても `src/` などの決まった場所を見つけて対象にする。手元で使うときに、リポジトリの設定を変えずに pytest の引数を足すには、環境変数 `PYTEST_ADDOPTS` を使う。

mutmut は関数の呼び出しのたびに中継の関数を挟むため、呼び出しの深さが Python の上限に近いテスト(再帰の上限を確かめるテストなど)が、mutmut の下でだけ失敗する。そのときは、そのテストを `PYTEST_ADDOPTS="-k 'not ...'"` などで外す。

coverage.py は、一度も読み込まれないファイルを報告しない。`--source` を付けると、読み込まれないファイルも実行 0 回として報告するので、新しいファイルを読み込むテストがない場合も `diff-coverage` で落ちる。

## 限界

- 等価ミュータント(元のコードと同じ振る舞いになり、どのテストでも検出できないもの)が変更した行に作られると、正しい PR でも `mutants` が落ちる。除外の仕組みは、まだ用意していない
- `red-on-base` は、既存のテストを書き換えただけの変更を検査しない。仕様の変更を表すテストは、新しいテストとして足す
- `test_files_command` を使うと、変更したテストのファイルに新しいテストがひとつでもあれば、ほかのファイルで新しくなったテスト(共有の fixture を変えた場合など)は検査しない。それらが base の実装でも成功しても、違反にならない
- 例の `test_files_command` は、`$TEST_GATE_TEST_FILES` を空白でも区切るため、空白を含むパスのテストのファイルを扱えない
- lcov に載らない行(コメントや宣言など)は、`diff-coverage` で判定しない
- mutmut は、変更した行のミュータントだけを試すときも、変更したファイルのすべてのミュータントを作り、すべてのテストを計測しながら一度実行する。また、ミュータントを試す前に、変異させていないコードでテストを実行する。そのため `mutants` の時間は、元のテストの時間のおよそ 2 倍になる。pypa/packaging(約 2,000 件のテスト、mutmut を使わずに約 40 秒)では、初回が約 80 秒、mutmut の作業の結果を再利用する 2 回目が約 45 秒だった
- test-gate 自体には test-gate をかけていない。test-gate のテストは中で cargo-llvm-cov や cargo-mutants を呼ぶため、それらの下で入れ子に動かすと、計測用の設定を引き継いで暴走する

## 開発

```bash
cd plugins/koicro-dev/tools/test-gate
cargo test
```

テストは、一時的な git リポジトリに小さな Rust と Python のプロジェクトを作って、3 つの検査を動かす。cargo-nextest、cargo-llvm-cov、cargo-mutants と、pytest、coverage、mutmut が PATH にある必要がある。

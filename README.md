# agent-plugins

Claude Code 用のプラグインのマーケットプレイスです。

## プラグイン

### koicro-dev

- `coding-conventions` コーディング規約(シンプルさ、モデリング、テストファースト、計算量とリソース)
- `data-coverage-review` データの性質に対するテストの網羅性をレビューする
- `storage-crud-review` ストレージの作成・読み取り・更新・削除の正当性と網羅性をレビューする
- `data-confidentiality-review` 機密データ(個人情報、認証情報など)がログやレスポンスなどに不要に出力されていないかをレビューする
- `pii-safe-data-access` 本番のデータを調べるときに、個人情報が Claude のコンテキスト(外部のサーバに送られる内容)に入っていない状態を定める
- `compatibility-migration-review` スキーマ、データの形式、API などの変更が、新旧の版の共存、既存データ、古い利用者に対して壊れないか、移行とロールバックが安全かをレビューする
- `dependency-failure-review` 外部の API やサービスなどの依存先が失敗、遅延、仕様に反する応答をしたときの振る舞い(タイムアウト、再試行、冪等性、失敗の伝わり方)をレビューする
- `observability-review` 本番で問題が起きたときに、ログ、メトリクス、トレース、アラートから気付けるか、原因を追えるか、出力の量とレベルが適切かをレビューする
- `concurrency-review` 複数のスレッド、非同期処理、インスタンスで同時に動くときの、共有する状態の競合、ロックや非同期処理の誤り、順序と重複の前提をレビューする
- `test-reliability-review` テストの結果が揺れないか、コードが壊れたときに失敗するか、仕様が変わらないのに壊れないか、独立しているかをレビューする
- `spec-test-cases` 仕様から、実装に依存しない入力と期待する出力の組を作る
- `runbook-quality` 運用の手順書などを、上から下へ読むだけで理解と実行ができ、書いた人に依存せず再現性が高い状態にする
- `stable-references` いつ誰が読んでも参照が同じ対象を指す、コミットメッセージ、PR の本文、ドキュメントの定義
- `pr-description` PR の本文に、レビュアーの判断に必要な情報だけを書く
- `decision-record` 判断の場にいなかった人が、なぜそう決めたか、その判断がまだ成り立つかを後から判断できる、判断の記録(ADR など)の定義
- `japanese-tech-writing` 日本語の技術文書・書籍原稿の文章規範(k16shikano による gist を同梱。Unlicense)

### hook

プラグインは hook を同梱しています。インストールすると、次の hook が有効になります。

- `PreToolUse` と `PostToolUse` (Bash) データベースのクライアント(`psql`、`mysql` など)を使うコマンドを、`tools/pii-guard` で検査します。個人情報の列や値を含む SQL は実行前に止め、出力の個人情報の形の値は伏せ字にします
- `SessionStart` `tools/pii-guard` をビルドし、`psql` などと同じ名前の代替の実行ファイル(shim)を PATH の先頭に置きます。`cargo` が必要です。ビルドできない環境では、データベースのクライアントを使うコマンドは止まります。それ以外のコマンドには影響しません

## 組み合わせ方

各スキルは単体で完結します。他のスキルと組み合わせると、次の作業ができます。

- `data-coverage-review` で見つけたテストの漏れを、`spec-test-cases` で入力と期待する出力の組にする
- 日本語の手順書を書くとき、`runbook-quality` に加えて `stable-references` と `japanese-tech-writing` も使う。`runbook-quality` と `japanese-tech-writing` の決まりが食い違うとき(前方参照を置いてよいか、固有名を書くか、など)は、手順書では `runbook-quality` を優先する
- `runbook-quality` が対象にしない、手順の実行で出力、転送、保存されるデータの機密性は、`data-confidentiality-review` で確かめる
- 本番のデータを調べるときに個人情報が Claude のコンテキストに入っていない状態は `pii-safe-data-access` が、変更したコードが個人情報をログやレスポンスに出していないかは `data-confidentiality-review` が見る。前者は作業中に満たす状態、後者は差分のレビューで、対象の場面が異なる
- データベースへの変更を含む PR では、`storage-crud-review` で操作の正当性を、`compatibility-migration-review` でスキーマの変更と移行の安全性を確かめる
- `data-coverage-review` は、データの値のバリエーションに対するテストの漏れだけを見る。古い形式のデータへの対応は `compatibility-migration-review`、権限や他のテナント、操作の対象が存在しないときのテストは `storage-crud-review`、外部依存が失敗したときや仕様に反する応答を返したときのテストは `dependency-failure-review` で確かめる。同じ PR に複数のレビューをかけても、同じ漏れが重ねて報告されないように範囲を分けている
- 外部のサービスに副作用を起こし、その結果をデータベースに記録する処理では、`dependency-failure-review` で失敗時の振る舞いを、`storage-crud-review` で記録の操作の正当性を確かめる。ストレージへの操作が再試行や失敗で重複したり不整合を残したりしないかは `storage-crud-review` が見る。`dependency-failure-review` は、ストレージについては通信の失敗の検知、再試行の上限と間隔、失敗の伝わり方だけを見る
- ログやメトリクスへの出力は、`observability-review` で足りているかを、`data-confidentiality-review` で機密データを含めていないかを確かめる。両者が食い違うときは `data-confidentiality-review` を優先し、機密データの値の代わりに識別子や件数を出す
- 外部依存の失敗を扱う処理では、`dependency-failure-review` で失敗の検知と扱いを、`observability-review` で失敗が記録されて気付けるかを確かめる
- 同時に動く処理の競合は、ストレージの同じデータへの同時の更新を `storage-crud-review` が、プロセスのメモリ上の状態やインスタンスの間の排他、ロック、非同期処理、順序の前提を `concurrency-review` が見る
- 各レビューはそれぞれの観点でテストがあるか、その観点に必要な確かめ方をしているかを見る。そのテストを信頼できるか(揺れ、見逃し、実装への結合、独立性)は `test-reliability-review` で確かめる
- PR の本文を書くとき、`pr-description` で何を書くかを、`stable-references` で参照が後から変わらないかを確かめる。`stable-references` は、背景や確認した結果などの事実を書くかどうかを判定しない
- 判断の記録を書くとき、`decision-record` で何を書くかを、`stable-references` で参照が後から変わらないかを確かめる。PR で設計の判断をしたときは、判断の理由を `decision-record` に沿った記録に残し、PR の本文にはその記録への参照と、承認の判断に必要なことだけを書く
- `data-confidentiality-review` は機密データの出力だけを見る。インジェクションや認可の漏れなど、それ以外の脆弱性は Claude Code 組み込みの `/security-review` で確かめる

## スキルを足す、直すときの決め事

スキルの独立性を保つため、次を守ります。

- SKILL.md の本文に他のスキルの名前を書かない。名前の変更や削除、単体での利用で、参照が成り立たなくなるのを防ぐため
- 他の観点との境界を示すときは、スキルの名前ではなく観点の名前で書く(例 「データの機密性という別の観点であり、このスキルでは判定しない」)
- スキルの組み合わせ方は、この README の「組み合わせ方」に書く
- 読む時点で指す先が変わる表現(「最新」「昨日」「さきほどの」など)の決まりは、`stable-references` と `runbook-quality` の両方にある。`runbook-quality` を単体でも使えるようにするための意図した重複である。直すときは `stable-references` を基準にし、`runbook-quality` もそれに合わせる

## テストの検査

`tools/pii-guard` の実装(`src/`)を変える PR は、CI(`.github/workflows/test-first.yml`)で、テストが変更を確かめていることを検査します。

- `diff-coverage` 変更した実装の行が、すべてテストで実行されている
- `mutants` 変更した実装の行に作ったミュータント(わざと入れたバグ)が、すべてテストで検出される。何も確かめないテストを見つける
- `red-on-base` 新しく足したテストが、base の実装に対して失敗する(ビルドの失敗を含む)。実装を変えたのに新しいテストがない PR も落ちる

テストを実装より先に書いたかという作業の順序は、コミットなどの成果物からは確かめられないため、検査していません。

`mutants` は、言語に依存しない判定(`mutants_judge.py`)と、言語ごとのアダプタ(Rust は `cargo-mutants` を使う `mutants_cargo.py`)に分かれています。アダプタは、生き残ったミュータントのファイル、行の範囲、変異の内容を共通の形式の JSON で書き出し、判定は変更した行と重なるものを違反とします。別の言語を足すときは、アダプタだけを書きます。定数やデータだけの変更にはミュータントが作られないため、`mutants` では確かめられません。

新しいテストは `tests/` に置きます。`src/` の中のテストは base の実装と切り離せないため、`red-on-base` では扱えません。既存のテストを書き換えただけの変更は、`red-on-base` の対象になりません。仕様の変更を表すテストは、新しいテストとして足します。

リファクタリングなど、振る舞いを変えない PR には、ラベル `no-behavior-change` を付けます。`red-on-base` だけを省き、`diff-coverage` と `mutants` は省きません。

## ライセンス

このリポジトリは MIT License で提供します。全文はリポジトリ直下の `LICENSE` にあります。

ただし `japanese-tech-writing` は例外です。[k16shikano の gist](https://gist.github.com/k16shikano/fd287c3133457c4fd8f5601d34aa817d) を改変せずに同梱したもので、Unlicense で提供されています。出典とライセンスの根拠は `plugins/koicro-dev/skills/japanese-tech-writing/NOTICE.md`、ライセンス全文は同じディレクトリの `LICENSE` にあります。

## インストール

```bash
claude plugin marketplace add koicro/agent-plugins
claude plugin install koicro-dev@koicro-agent-plugins
```

スキルは `/koicro-dev:<スキル名>` で呼び出せます。

## 更新

```bash
claude plugin marketplace update koicro-agent-plugins
```

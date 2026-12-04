# agent-plugins

Claude Code 用のプラグインのマーケットプレイスです。

## プラグイン

### koicro-dev

- `coding-conventions` コーディング規約(シンプルさ、モデリング、テストファースト、計算量)
- `data-coverage-review` データの性質に対するテストの網羅性をレビューする
- `storage-crud-review` ストレージの作成・読み取り・更新・削除の正当性と網羅性をレビューする
- `data-confidentiality-review` 機密データ(個人情報、認証情報など)がログやレスポンスなどに不要に出力されていないかをレビューする
- `spec-test-cases` 仕様から、実装に依存しない入力と期待する出力の組を作る
- `runbook-quality` 運用の手順書などを、上から下へ読むだけで理解と実行ができ、書いた人に依存せず再現性が高い状態にする
- `stable-references` いつ誰が読んでも参照が同じ対象を指す、コミットメッセージ、PR の本文、ドキュメントの定義
- `japanese-tech-writing` 日本語の技術文書・書籍原稿の文章規範(k16shikano による gist を同梱。Unlicense)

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

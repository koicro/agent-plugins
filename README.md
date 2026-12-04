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
- `stable-references` コミットメッセージ、PR の本文、ドキュメントに、コミットハッシュや行番号など後から指す先が変わる参照を書かない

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

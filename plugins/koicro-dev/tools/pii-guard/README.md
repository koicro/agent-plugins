# pii-guard

Claude Code の hook として動き、Claude が本番のデータを調べるときに、個人情報が Claude のコンテキスト(外部のサーバに送られる内容)に入らないようにする。`pii-safe-data-access` スキルの決まりのうち、機械で判定できる部分を強制する。

判定は決定的で、LLM も外部への通信も使わない。同じ入力は常に同じ結果になる。

## 動作

| hook | 対象 | 動作 |
|---|---|---|
| PreToolUse | Bash で `psql` `mysql` `mariadb` `pg_dump` `pg_dumpall` `mysqldump` `mariadb-dump` `pgcli` `mycli` を呼ぶコマンド | 下の検査に通らなければ実行を止め、理由を Claude に返す |
| PreToolUse(検査に通ったとき) | 同上 | PATH 先頭の shim を通らない呼び出し(絶対パス、`sudo`、`ssh`、コンテナの中、`PATH=` の変更)だけ、コマンドを `pii-guard run '<元のコマンド>'` に書き換える。標準出力と標準エラー出力の個人情報や認証情報の形の値を `[REDACTED:種類]` に置き換えてから返し、終了コードはそのまま返す |
| PostToolUse | 同上 | 成功したコマンドの出力の伏せ字(二重の保護) |
| SessionStart | | pii-guard をビルドし、shim を作って、PATH の先頭に置く |

### 実行前の検査

- SQL を `psql -c`、`mysql -e` などの引数から取り出し、PostgreSQL と MySQL の構文として解析する。`bash -c`、`ssh`、`docker exec` の中の呼び出しも辿る(入れ子は 3 段まで)
- 標準入力、ファイル(`-f`)、変数やコマンド置換を含む SQL、解析できない SQL は、検査できないため止める
- データベースのクライアントの呼び出しは、コマンドの位置で見分ける。`sudo`、`env`、`xargs` などの中継は読み飛ばす。`find`、`ssh`、`eval`、`docker exec`、`kubectl exec`、`sh -c` の引数の中も辿る。`systemctl restart mysql`、`docker restart mysql`、`git commit -m "... psql ..."` のように、名前が引数にあるだけのコマンドは対象にしない
- ヒアドキュメントの本文は読み飛ばして、後ろのコマンドを続けて検査する。`sh` や `ssh` に渡す本文と、引用符のない区切りの本文の `$(...)` は、コマンドとして検査する
- `awk`、`sed`、`python -c` などの文字列のスクリプトや、`$PSQL` のような変数に、クライアント名が含まれるときは、検査できないため止める
- 次の SQL を止める
  - `SELECT *`、`t.*`(`EXISTS` の中を除く)
  - 個人情報の列の値を返す射影(`email`、`LOWER(email)`、`MAX(email)`、サブクエリや CTE の中を含む)。`COUNT(email)`、`LENGTH(email)`、`email IS NULL`、`email LIKE ...` のような件数、長さ、真偽値は通す
  - `INSERT` `UPDATE` `DELETE` の `RETURNING` に個人情報の列や `*`
  - `LIMIT` なしで行を返す SELECT(集約だけ、`GROUP BY` ありは除く)
  - `COPY`、`pg_dump` と `mysqldump` のデータ出力、`\copy` などの psql メタコマンド(`\d` `\l` のスキーマ表示は通す)
  - 上記以外の種類の文(DDL など)。検査の対象にしていないため
- 取り出した SQL の中から、メールアドレス、電話番号、カード番号、マイナンバー、IBAN、IP アドレス、認証情報の形の値を探し、あれば止める。接続先のホスト、URL、オプションは対象にしない。`example.com` などの予約済みドメインと、決済事業者のテスト用のカード番号、`000-0000-0000` は例として通す

### 検出できる値の形

| 種類 | 検証 | 出力の伏せ字 |
|---|---|---|
| email | 予約済みドメインを除く | する |
| phone | ハイフン区切りの国内番号、国際番号。区切りなしの携帯電話は弱い検出 | 区切りありだけする |
| credit_card | 桁数、先頭の数字、Luhn | する |
| iban | mod 97 | する |
| secret | 秘密鍵、AWS、GitHub、Slack のトークン、JWT、`sk-`、bcrypt と argon2 のハッシュ | する |
| my_number | 検査用数字 | しない(誤検出が多いため。SQL の検査では止める) |
| ip_address | 公開されうるアドレスのみ | しない(同上) |

## 設定

プロジェクトの `.claude/pii-guard.json` で、個人情報の列名を足したり除いたりできる。

```json
{
  "pii_columns": ["nickname"],
  "pii_column_substrings": ["secret_question"],
  "allow_columns": ["name"]
}
```

- 既定では、`name` や `memo` のような、個人情報を含みやすい一般的な列名と、`email` や `phone` を含む列名を個人情報として扱う。見逃しより止めすぎを選んでいる。`products.name` のような個人情報でない列は `allow_columns` で除く
- 設定の形が正しくないときは、検査できないため止める

### 出力を実行の時点で伏せる理由

失敗した Bash(終了コードが 0 以外)は PostToolUse ではなく PostToolUseFailure で処理され、その hook は出力を置き換えられない。`ERROR: Key (email)=(...) already exists.` のようなエラー文がそのまま Claude に届くため、コマンドの実行の時点で出力を伏せる。方法は 2 つある。

- **shim(通常の呼び出し)** SessionStart が、`psql`、`mysql`、`mariadb`、`pg_dump`、`pg_dumpall`、`mysqldump`、`mariadb-dump` と同じ名前の代替の実行ファイルを作り、`CLAUDE_ENV_FILE` を通じて PATH の先頭に置く。shim は、PATH にある元の実行ファイルを実行して、出力を伏せ字にする。コマンドの文字列を変えないので、利用者の許可ルール(`Bash(psql:*)` など)がそのまま効く
- **コマンドの書き換え(shim を通らない呼び出し)** 絶対パス、`sudo`、`ssh`、`docker exec` や `kubectl exec`、`PATH=` の変更は、shim を通らない。この形のときだけ、PreToolUse がコマンドを `pii-guard run '<元のコマンド>'` に書き換える

どちらも、出力は終了まで溜めてから返す。標準出力と標準エラー出力の出力順は保たない。長く動き続けるコマンドの途中経過は見えない。

書き換えた呼び出しには、次の副作用がある。

- 元のコマンドは `bash -c` で実行する。Claude Code の Bash が持つシェルの状態(別名、関数、`cd` の履歴)は引き継がない。環境変数と作業ディレクトリは引き継ぐ
- 権限のルールは、書き換えたコマンドに対して評価される。`Bash(psql:*)` を許可していても、この形の呼び出しは一致せず、確認が出る。非対話の実行(`-p`)では、確認に答えられず、実行されない

shim が PATH に入らないとき(SessionStart が動かなかった、`CLAUDE_ENV_FILE` が使えないなど)は、成功したコマンドの出力は PostToolUse が伏せるが、失敗したコマンドの出力は伏せられない。

## 検出できないもの

次は、この hook では防げない。スキルの決まりと、利用者の確認に頼る。

- 氏名、住所、自由入力の本文など、決まった形のない値。列名の一覧に載っていない列も見逃す
- クライアントを間接的に呼ぶ形。スクリプトの中の `psql`、シェルの別名、`$PSQL` のような変数、`python -c` や ORM を使うコード、MCP のデータベースツール
- Bash 以外の経路。`Read` で読むダンプや CSV、スクリーンショット
- 条件を変えて繰り返し問い合わせ、真偽値から値を推測する方法(`email LIKE 'a%'` を 1 文字ずつ変えるなど)
- 集計のグループが少人数で、個人を特定できる結果。グループの人数の下限は、スキルが SQL の書き方として求める
- 出力の置き換えは、コマンドの実行後に行われる。クライアントが接続先に送った内容や、Claude Code のテレメトリに残る内容は変えられない
- `docker run` では、最後の語が `mysql` のようにクライアント名と同じで引数がないとき、イメージの名前とみなして呼び出しとは扱わない
- `.claude/pii-guard.json` は Claude も書き換えられる。強制したい場合は、管理者の設定で hook の入力ごと保護する

## ビルドとテスト

ビルドとテストには Rust が要る。hook は、同梱のソースから `cargo build --release --locked` でビルドして `${CLAUDE_PLUGIN_DATA}` に置く。`${CLAUDE_PLUGIN_DATA}` がないときは `~/.cache/koicro-dev-data` に置き、自分の所有で、他の利用者が書き込めず、記号リンクでない場合だけ使う。ラッパーは、コマンドの文字列にデータベースのクライアント名がないときは、バイナリを使わずに通す。ソースが変わると別のバイナリとしてビルドし直す。初回のビルドは数十秒かかるため、SessionStart で先に行う。

```bash
cd plugins/koicro-dev/tools/pii-guard
cargo test --locked
cargo clippy --all-targets -- -D warnings
```

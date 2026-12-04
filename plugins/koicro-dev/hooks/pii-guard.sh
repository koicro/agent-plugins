#!/bin/sh
# Claude Code の hook から呼ばれ、pii-guard (Rust) に hook の入力を渡す。
#   pii-guard.sh pre|post   PreToolUse / PostToolUse の入力を標準入力から受け取る
#   pii-guard.sh ensure     pii-guard をビルドしておく(SessionStart 用)
#
# バイナリはリポジトリに含めず、同梱のソースから cargo でビルドして
# ${CLAUDE_PLUGIN_DATA} に置く。ソースの内容が変わると、別のバイナリとして作り直す。
# データベースのクライアントに触れない Bash のコマンドは、バイナリなしで素通しにする。
# 触れるコマンドでバイナリを用意できないときは、検査できないため止める(exit 2)。

mode=$1
root=${CLAUDE_PLUGIN_ROOT:-$(cd "$(dirname "$0")/.." && pwd)}
# CLAUDE_PLUGIN_DATA が無いときは、利用者だけが書き込める自分のキャッシュに置く
# (共有の /tmp に、予測できる名前の実行ファイルを置かれるのを避ける)
data=${CLAUDE_PLUGIN_DATA:-${XDG_CACHE_HOME:-${HOME:-/nonexistent}/.cache}/koicro-dev-data}
src=$root/tools/pii-guard

key=$(cat "$src/Cargo.toml" "$src/Cargo.lock" "$src"/src/*.rs 2>/dev/null | cksum | cut -d' ' -f1)
bin=${PII_GUARD_BIN:-$data/pii-guard-$key-$(uname -s)-$(uname -m)}

# 実行ファイルを置く場所が、自分のもので、他の利用者に書き込まれないことを確かめる
safe_data_dir() {
  [ -d "$data" ] && [ ! -L "$data" ] && [ -O "$data" ] || return 1
  [ -z "$(find "$data" -maxdepth 0 \( -perm -020 -o -perm -002 \) 2>/dev/null)" ]
}

build() {
  # CLAUDE_PLUGIN_DATA は Claude Code が利用者ごとに用意する場所なので、そのまま使う
  if [ -z "$PII_GUARD_BIN" ] && [ -z "$CLAUDE_PLUGIN_DATA" ]; then
    if [ ! -e "$data" ]; then
      (umask 077 && mkdir -p "$data") 2>/dev/null
    fi
    if ! safe_data_dir; then
      echo "pii-guard: $data が、自分の所有でない、または他の利用者が書き込める場所のため、実行ファイルを置かない" >&2
      return 1
    fi
  fi
  [ -x "$bin" ] && { [ -n "$PII_GUARD_BIN" ] || [ -O "$bin" ]; } && return 0
  if [ -n "$PII_GUARD_BIN" ]; then
    echo "pii-guard: PII_GUARD_BIN=$PII_GUARD_BIN は実行できない" >&2
    return 1
  fi
  if ! command -v cargo >/dev/null 2>&1; then
    echo "pii-guard: cargo が無く、ビルドできない。Rust (https://rustup.rs) を入れる" >&2
    return 1
  fi
  mkdir -p "$data" || return 1
  tmp=$data/build-$key-$$
  if ! cargo build --release --locked --quiet \
      --manifest-path "$src/Cargo.toml" --target-dir "$tmp" >&2; then
    rm -rf "$tmp"
    echo "pii-guard: ビルドに失敗した" >&2
    return 1
  fi
  mv "$tmp/release/pii-guard" "$bin.$$" && mv "$bin.$$" "$bin"
  rm -rf "$tmp"
  [ -x "$bin" ]
}

case "$mode" in
  ensure)
    if build; then exit 0; fi
    echo "pii-guard を使えない。データベースのクライアント(psql、mysql など)を使うコマンドは、検査できないため止まる。"
    exit 0
    ;;
  pre | post)
    input=$(cat)
    # コマンドだけで判定する。取り出せないときは、入力の全体で判定する(広く拾う側に倒す)。
    # JSON の文字列の中の引用符は \" と書かれるため、最初の "command":"..." は tool_input のものになる
    scope=$(printf '%s' "$input" | grep -Eo '"command":"([^"\\]|\\.)*"' | head -n 1)
    [ -n "$scope" ] || scope=$input
    if ! printf '%s' "$scope" | grep -Eiq 'psql|mysql|mariadb|pg_dump|pgcli|mycli'; then
      exit 0
    fi
    if ! build; then
      echo "pii-guard を用意できないため、データベースのクライアントを使うコマンドを止めた" >&2
      exit 2
    fi
    printf '%s' "$input" | "$bin" "$mode"
    ;;
  *)
    echo "使い方 pii-guard.sh pre|post|ensure" >&2
    exit 2
    ;;
esac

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
data=${CLAUDE_PLUGIN_DATA:-${TMPDIR:-/tmp}/koicro-dev-data}
src=$root/tools/pii-guard

key=$(cat "$src/Cargo.toml" "$src/Cargo.lock" "$src"/src/*.rs 2>/dev/null | cksum | cut -d' ' -f1)
bin=${PII_GUARD_BIN:-$data/pii-guard-$key-$(uname -s)-$(uname -m)}

build() {
  [ -x "$bin" ] && return 0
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
    if ! printf '%s' "$input" | grep -Eiq 'psql|mysql|mariadb|pg_dump|pgcli|mycli'; then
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

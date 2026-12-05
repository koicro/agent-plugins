#!/bin/sh
# Claude Code の hook から呼ばれ、test-gate (Rust) に hook の入力を渡す。
#   test-gate.sh pre      PreToolUse の入力を標準入力から受け取る。git push の前に検査する
#   test-gate.sh ensure   test-gate をビルドしておく(SessionStart 用)
#
# バイナリはリポジトリに含めず、同梱のソースから cargo でビルドして ${CLAUDE_PLUGIN_DATA} に置く。
# ソースの内容が変わると、別のバイナリとして作り直し、同じ OS と CPU 向けの古いバイナリを消す。
# 検査を実行できないとき(ビルドできない、など)は、push を止めずに警告する。止めるのは違反があるときだけ。

mode=$1
root=${CLAUDE_PLUGIN_ROOT:-$(cd "$(dirname "$0")/.." && pwd)}
# CLAUDE_PLUGIN_DATA が無いときは、利用者だけが書き込める自分のキャッシュに置く
# (共有の /tmp に、予測できる名前の実行ファイルを置かれるのを避ける)
data=${CLAUDE_PLUGIN_DATA:-${XDG_CACHE_HOME:-${HOME:-/nonexistent}/.cache}/koicro-dev-data}
src=$root/tools/test-gate

key=$(cat "$src/Cargo.toml" "$src/Cargo.lock" "$src"/src/*.rs "$src"/src/*/*.rs 2>/dev/null | cksum | cut -d' ' -f1)
bin=$data/test-gate-$key-$(uname -s)-$(uname -m)

# 実行ファイルを置く場所が、自分のもので、他の利用者に書き込まれないことを確かめる
safe_data_dir() {
  [ -d "$data" ] && [ ! -L "$data" ] && [ -O "$data" ] || return 1
  [ -z "$(find "$data" -maxdepth 0 \( -perm -020 -o -perm -002 \) 2>/dev/null)" ]
}

build() {
  # CLAUDE_PLUGIN_DATA は Claude Code が利用者ごとに用意する場所なので、そのまま使う
  if [ -z "$CLAUDE_PLUGIN_DATA" ]; then
    if [ ! -e "$data" ]; then
      (umask 077 && mkdir -p "$data") 2>/dev/null
    fi
    if ! safe_data_dir; then
      echo "test-gate: $data が、自分の所有でない、または他の利用者が書き込める場所のため、実行ファイルを置かない" >&2
      return 1
    fi
  fi
  [ -x "$bin" ] && [ -O "$bin" ] && return 0
  if ! command -v cargo >/dev/null 2>&1; then
    echo "test-gate: cargo が無く、ビルドできない。Rust (https://rustup.rs) を入れる" >&2
    return 1
  fi
  mkdir -p "$data" || return 1
  tmp=$data/build-test-gate-$key-$$
  if ! cargo build --release --locked --quiet \
      --manifest-path "$src/Cargo.toml" --target-dir "$tmp" >&2; then
    rm -rf "$tmp"
    echo "test-gate: ビルドに失敗した" >&2
    return 1
  fi
  mv "$tmp/release/test-gate" "$bin.$$" && mv "$bin.$$" "$bin"
  rm -rf "$tmp"
  [ -x "$bin" ] || return 1
  # ソースが変わる前の、同じ OS と CPU 向けの古い実行ファイルを消す
  for old in "$data"/test-gate-*-"$(uname -s)-$(uname -m)"; do
    case "${old#"$data"/}" in
      test-gate-*[!0-9]*-"$(uname -s)-$(uname -m)") ;;
      test-gate-?*-"$(uname -s)-$(uname -m)") [ "$old" = "$bin" ] || rm -f "$old" ;;
    esac
  done
}

case "$mode" in
  ensure)
    build 2>/dev/null || echo "test-gate を用意できない。git push の前の検査は、実行できずに警告だけになる。"
    exit 0
    ;;
  pre)
    input=$(cat)
    # push を含まないコマンドは、ビルドもせずに通す
    if ! printf '%s' "$input" | grep -q 'push'; then
      exit 0
    fi
    if ! reason=$(build 2>&1); then
      reason=$(printf '%s' "test-gate を用意できないため、検査せずに push を通した。$reason" | tr '\n"\\' '   ')
      printf '{"systemMessage":"%s","hookSpecificOutput":{"hookEventName":"PreToolUse","additionalContext":"%s"}}\n' \
        "$reason" "$reason"
      exit 0
    fi
    printf '%s' "$input" | "$bin" hook
    ;;
  *)
    echo "使い方 test-gate.sh pre|ensure" >&2
    exit 2
    ;;
esac

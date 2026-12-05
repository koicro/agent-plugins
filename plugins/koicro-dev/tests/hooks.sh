#!/bin/sh
# hooks/ のスクリプトを確かめる。
#   新しくビルドしたときに、同じ OS と CPU 向けの古い実行ファイルと shim だけを消し、
#   ほかの環境向けの実行ファイル、名前の形が違うもの、無関係なファイルを残すこと
# 使い方 sh tests/hooks.sh (cargo が要る)
set -u
plugin=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
fail=0
ng() { echo "NG $1"; fail=1; }

for f in "$plugin"/hooks/*.sh; do
  sh -n "$f" || ng "$f: 構文の誤り"
done

target=$(uname -s)-$(uname -m)
other=Plan9-mips   # 実行する環境と重ならない OS と CPU
for tool in test-gate pii-guard; do
  data=$work/$tool
  mkdir -p "$data/shims-1" "$data/shims-abc"
  touch "$data/$tool-1-$target" "$data/$tool-old-$target" "$data/$tool-2-$other" "$data/keep.txt"
  if ! CLAUDE_PLUGIN_ROOT=$plugin CLAUDE_PLUGIN_DATA=$data \
      "$plugin/hooks/$tool.sh" ensure >"$work/$tool.log" 2>&1; then
    ng "$tool: ensure が失敗した"
  fi
  new=$(ls "$data" | grep -E "^$tool-[0-9]+-$target\$" | grep -v "^$tool-1-")
  [ -n "$new" ] || ng "$tool: 新しい実行ファイルが無い"
  [ ! -e "$data/$tool-1-$target" ] || ng "$tool: 古い実行ファイルが残った"
  [ -e "$data/$tool-old-$target" ] || ng "$tool: 名前の形が違うファイルを消した"
  [ -e "$data/$tool-2-$other" ] || ng "$tool: ほかの環境向けの実行ファイルを消した"
  [ -e "$data/keep.txt" ] || ng "$tool: 無関係なファイルを消した"
  [ -e "$data/shims-abc" ] || ng "$tool: 名前の形が違う shim を消した"
  if [ "$tool" = pii-guard ]; then
    [ ! -e "$data/shims-1" ] || ng "$tool: 古い shim が残った"
    [ -n "$(ls "$data" | grep -E '^shims-[0-9]+$' | grep -v '^shims-1$')" ] || ng "$tool: 新しい shim が無い"
  else
    [ -e "$data/shims-1" ] || ng "$tool: pii-guard の shim を消した"
  fi
  [ $fail = 0 ] || cat "$work/$tool.log"
done

[ $fail = 0 ] && echo OK
exit $fail

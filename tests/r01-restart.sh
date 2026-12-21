#!/usr/bin/env bash
set -euo pipefail
bin="${1:-target/debug/philinux}"
t=$(mktemp -d); trap 'rm -rf -- "$t"' EXIT
"$bin" vfs initial > "$t/start"
"$bin" vfs run mkdir persistent < "$t/start" > "$t/next"
"$bin" vfs run touch persistent/FILE < "$t/next" > "$t/last"
"$bin" vfs run stat persistent/FILE < "$t/last" > "$t/check" 2>"$t/receipt"
cmp "$t/last" "$t/check"
grep -q '"class":"SIMULATED"' "$t/receipt"
cp "$t/last" "$t/tampered"
printf 'bad' >> "$t/tampered"
if "$bin" vfs run pwd < "$t/tampered" > "$t/refused" 2>/dev/null; then exit 1; fi
test ! -s "$t/refused"
echo 'Independent CLI process recovery, byte equality and corruption refusal: PASS'

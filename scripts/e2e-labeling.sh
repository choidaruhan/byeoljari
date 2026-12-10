#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --locked -q
bin=target/debug/byeol
tmp=$(mktemp -d)
export XDG_DATA_HOME="$tmp"
trap 'rm -rf "$tmp"' EXIT

$bin find "e2e labeling probe alpha" >/dev/null
$bin find "e2e labeling probe alpha" >/dev/null
log="$tmp/byeoljari/queries.jsonl"
id1=$(grep -o '"event_id":"[^"]*"' "$log" | head -1 | cut -d'"' -f4)
id2=$(grep -o '"event_id":"[^"]*"' "$log" | tail -1 | cut -d'"' -f4)
if [ -z "$id1" ] || [ -z "$id2" ] || [ "$id1" = "$id2" ]; then
  echo "e2e: expected two distinct event ids" >&2
  exit 1
fi

$bin label "$id1" --verdict bad --issue ranking_failure --skills code-review-and-quality
$bin label --stats > "$tmp/stats1.txt"
grep -q '^ready: 1$' "$tmp/stats1.txt"
$bin label --export --out "$tmp/promoted.json"
grep -q '"code-review-and-quality"' "$tmp/promoted.json"
$bin eval --file "$tmp/promoted.json" > "$tmp/eval.txt"
grep -q '^cases: 1$' "$tmp/eval.txt"

$bin label "$id2" --verdict good --skills code-review-and-quality
$bin label --stats > "$tmp/stats2.txt"
grep -q '^conflicted: 1$' "$tmp/stats2.txt"
$bin label --export --out "$tmp/conflicted.json"
grep -q '^\[\]$' "$tmp/conflicted.json"
echo "e2e ok"

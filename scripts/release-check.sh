#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --release --locked
want=$(awk -F'"' '/^version = /{print $2; exit}' Cargo.toml)
got=$(./target/release/byeol version)
if [ "$want" != "$got" ]; then
  echo "release binary version '$got' != manifest '$want'" >&2
  exit 1
fi
echo "release version ok: $got"

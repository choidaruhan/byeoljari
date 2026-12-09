#!/bin/sh
# Install the judge wrappers on PATH using absolute paths.
#
# A symlink made with $PWD breaks as soon as the checkout moves; this script
# resolves the repository once and links to the absolute file.
#
#   sh scripts/install-judge-wrappers.sh [target-dir]
#
# Default target: ~/.local/bin
set -eu

repo=$(cd "$(dirname "$0")/.." && pwd)
target=${1:-$HOME/.local/bin}

mkdir -p "$target"

for name in byeol-judge-jev byeol-judge-local; do
    src="$repo/scripts/$name"
    dst="$target/$name"
    if [ ! -f "$src" ]; then
        echo "missing $src" >&2
        exit 1
    fi
    chmod +x "$src"
    ln -sf "$src" "$dst"
    echo "linked $dst -> $src"
done

echo
echo "Judges found on your PATH now:"
command -v byeol-judge-jev || true
command -v byeol-judge-local || true
echo
echo "Jev needs an OpenCode Console key (OPENCODE_API_KEY or the keychain item)."
echo "Local needs a running server:"
echo "  strands-decider serve StrandsAgents/strands-decider-2B-qwen3.5-v1-2610 --device mps --port 8765"

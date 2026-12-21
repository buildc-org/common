#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"

if [ "${1:-}" = "--fix" ]; then
    cargo fmt --all
    echo "lint: formatted the source"
    exit
fi

cargo fmt --all --check || {
    echo "lint: unformatted, run ./lint.sh --fix" >&2
    exit 1
}
echo "lint: the source is clean"

cargo deny --locked check bans licenses sources
echo "lint: the dependency policy accepts the locked graph"

cargo check --locked --features fuzzing
echo "lint: the fuzz entry points compile"

cargo clippy --locked --workspace --all-targets -- -D warnings
echo "lint: clippy accepts every target"

cargo clippy --locked --all-targets --features test-support -- -D warnings
echo "lint: clippy accepts the test-support surface"

cargo nextest run --locked --workspace
echo "lint: the components do what they did"

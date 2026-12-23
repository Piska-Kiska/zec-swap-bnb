#!/bin/sh
# Everything that has to pass before a change is taken.
set -eu
cd "$(dirname "$0")"
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
sh web/build.sh
node --check web/app.js

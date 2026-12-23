#!/bin/sh
# Builds the WebAssembly the page loads into web/pkg.
# Needs the wasm32-unknown-unknown target and wasm-bindgen-cli 0.2.130;
# WASM_BINDGEN names another copy of the tool.
set -eu
cd "$(dirname "$0")/.."
target="${CARGO_TARGET_DIR:-$PWD/target}"
# Keeps the folders of this computer out of the file the page loads.
if [ -z "${RUSTFLAGS:-}" ]; then
  CARGO_ENCODED_RUSTFLAGS="$(printf -- '--remap-path-prefix=%s=cargo\037--remap-path-prefix=%s=.' "${CARGO_HOME:-$HOME/.cargo}" "$PWD")"
  export CARGO_ENCODED_RUSTFLAGS
fi
cargo build --release --target wasm32-unknown-unknown -p zec-swap-web
"${WASM_BINDGEN:-wasm-bindgen}" --target web --no-typescript --out-dir web/pkg \
  "$target/wasm32-unknown-unknown/release/zec_swap_web.wasm"
echo "built web/pkg"

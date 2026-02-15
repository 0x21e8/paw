#!/usr/bin/env bash
set -euo pipefail

package_name="${1:-backend}"
output_did="${2:-agent-wallet.did}"
wasm_path="target/wasm32-unknown-unknown/release/${package_name}.wasm"

if ! command -v cargo >/dev/null 2>&1; then
  echo "generate-candid: cargo is required but not found in PATH." >&2
  exit 1
fi

if ! command -v candid-extractor >/dev/null 2>&1; then
  echo "generate-candid: candid-extractor is required but not found in PATH." >&2
  echo "generate-candid: install with: cargo install candid-extractor" >&2
  exit 1
fi

echo "generate-candid: building ${package_name} for wasm32-unknown-unknown"
cargo build --target wasm32-unknown-unknown --release --package "${package_name}"

if [ ! -f "${wasm_path}" ]; then
  echo "generate-candid: expected wasm not found at ${wasm_path}" >&2
  exit 1
fi

echo "generate-candid: extracting Candid from ${wasm_path} -> ${output_did}"
candid-extractor "${wasm_path}" > "${output_did}"

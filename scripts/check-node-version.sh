#!/usr/bin/env bash
set -euo pipefail

required_major="${1:-20}"
required_minor="${2:-19}"
required_patch="${3:-0}"

if ! command -v node >/dev/null 2>&1; then
  echo "Node.js is required but was not found in PATH." >&2
  exit 1
fi

current_version="$(node -p 'process.versions.node')"
IFS='.' read -r current_major current_minor current_patch <<<"${current_version}"

current_major="${current_major:-0}"
current_minor="${current_minor:-0}"
current_patch="${current_patch:-0}"

if (( current_major < required_major )) || \
  (( current_major == required_major && current_minor < required_minor )) || \
  (( current_major == required_major && current_minor == required_minor && current_patch < required_patch )); then
  echo "Node.js ${required_major}.${required_minor}.${required_patch}+ is required. Current version: ${current_version}." >&2
  echo "Install a compatible Node.js version (for example with: nvm install ${required_major}.${required_minor}.${required_patch} && nvm use)." >&2
  exit 1
fi

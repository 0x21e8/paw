#!/usr/bin/env bash
set -euo pipefail

if [[ $# -eq 0 ]]; then
  echo "Usage: scripts/run-with-node.sh <command> [args...]" >&2
  exit 1
fi

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(cd -- "${SCRIPT_DIR}/.." && pwd)"
required_major="${AGENT_WALLET_NODE_MAJOR:-20}"
required_minor="${AGENT_WALLET_NODE_MINOR:-19}"
required_patch="${AGENT_WALLET_NODE_PATCH:-0}"

nvm_dir="${NVM_DIR:-${HOME}/.nvm}"
if [[ -f "${PROJECT_ROOT}/.nvmrc" ]]; then
  pinned_version="$(tr -d '[:space:]' < "${PROJECT_ROOT}/.nvmrc")"
  pinned_version="${pinned_version#v}"
  pinned_nvm_bin="${nvm_dir}/versions/node/v${pinned_version}/bin"
  if [[ -x "${pinned_nvm_bin}/node" ]]; then
    PATH="${pinned_nvm_bin}:${PATH}"
  fi
fi

if [[ -n "${NVM_BIN:-}" && -x "${NVM_BIN}/node" ]]; then
  case ":${PATH}:" in
    *":${NVM_BIN}:"*) ;;
    *)
      PATH="${NVM_BIN}:${PATH}"
      ;;
  esac
fi

"${SCRIPT_DIR}/check-node-version.sh" "${required_major}" "${required_minor}" "${required_patch}"
exec "$@"

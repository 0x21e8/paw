#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(cd -- "${SCRIPT_DIR}/.." && pwd)"
BACKEND_WASM_PATH="${PROJECT_ROOT}/.icp/cache/artifacts/backend"

usage() {
  cat <<'EOF'
Usage: scripts/deploy-local.sh [options]

Deploy frontend and backend canisters to a running local ICP network.

Backend install modes:
  - install/reinstall expects InitArgs
  - upgrade expects post_upgrade args (defaults to `opt RuntimeConfigInput` disabling signup invite code)

Options:
  --environment <name>            ICP environment (default: local)
  --backend-mode <mode>           auto|install|reinstall|upgrade (default: auto)
  --reinstall-backend             Shortcut for --backend-mode reinstall
  --approver <principal>          Approver principal for generated InitArgs (repeatable)
  --init-args-file <path>         File with backend InitArgs (Candid text or hex)
  --upgrade-args <value-or-path>  Upgrade args for backend (default: disable signup invite code)
  -h, --help                      Show this help message
EOF
}

environment="local"
backend_mode="auto"
reinstall_backend="false"
init_args_file=""
upgrade_args="(opt record { require_signup_invite_code = opt false })"
declare -a approvers=()

is_anonymous_principal() {
  [[ "$1" == "2vxsx-fae" ]]
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --environment)
      environment="$2"
      shift 2
      ;;
    --backend-mode)
      backend_mode="$2"
      shift 2
      ;;
    --reinstall-backend)
      reinstall_backend="true"
      shift
      ;;
    --approver)
      approvers+=("$2")
      shift 2
      ;;
    --init-args-file)
      init_args_file="$2"
      shift 2
      ;;
    --upgrade-args)
      upgrade_args="$2"
      shift 2
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "Unknown option: $1" >&2
      usage >&2
      exit 1
      ;;
  esac
done

if [[ "${reinstall_backend}" == "true" ]]; then
  if [[ "${backend_mode}" != "auto" && "${backend_mode}" != "reinstall" ]]; then
    echo "--reinstall-backend conflicts with --backend-mode ${backend_mode}" >&2
    exit 1
  fi
  backend_mode="reinstall"
fi

case "$backend_mode" in
  auto|install|reinstall|upgrade)
    ;;
  *)
    echo "Invalid --backend-mode: ${backend_mode}" >&2
    echo "Expected one of: auto, install, reinstall, upgrade" >&2
    exit 1
    ;;
esac

if [[ -n "${init_args_file}" && ! -f "${init_args_file}" ]]; then
  echo "--init-args-file not found: ${init_args_file}" >&2
  exit 1
fi

echo "Checking local network (${environment})..."
icp network status -e "${environment}" >/dev/null

echo "Ensuring canisters exist..."
icp canister create backend -e "${environment}"
icp canister create frontend -e "${environment}"

echo "Building backend wasm..."
icp build backend -e "${environment}"

if [[ ! -f "${BACKEND_WASM_PATH}" ]]; then
  echo "Backend WASM not found at ${BACKEND_WASM_PATH}." >&2
  echo "Run from the project checkout and ensure 'icp build backend -e ${environment}' succeeds." >&2
  exit 1
fi

echo "Deploying frontend..."
icp deploy frontend -e "${environment}"

backend_status="$(icp canister status backend -e "${environment}")"
resolved_mode="${backend_mode}"
if [[ "${backend_mode}" == "auto" ]]; then
  if grep -q "Module hash: <none>" <<<"${backend_status}"; then
    resolved_mode="install"
  else
    resolved_mode="upgrade"
  fi
fi

build_init_args() {
  local principal
  local candid="(record { approvers = vec {"

  if [[ "${#approvers[@]}" -eq 0 ]]; then
    principal="$(icp identity principal)"
    if is_anonymous_principal "${principal}"; then
      echo "Default identity principal is anonymous (${principal}), which is not allowed for approvers." >&2
      echo "Use --approver <principal> (repeatable) or --init-args-file <path>." >&2
      exit 1
    fi
    approvers+=("${principal}")
  fi

  for principal in "${approvers[@]}"; do
    if is_anonymous_principal "${principal}"; then
      echo "Anonymous principal is not allowed in approvers: ${principal}" >&2
      exit 1
    fi
    candid+=" principal \"${principal}\";"
  done

  candid+=" }; config = opt record { require_signup_invite_code = opt false; }; })"
  printf '%s' "${candid}"
}

backend_args=""
case "${resolved_mode}" in
  install|reinstall)
    if [[ -n "${init_args_file}" ]]; then
      backend_args="${init_args_file}"
    else
      backend_args="$(build_init_args)"
    fi
    ;;
  upgrade)
    backend_args="${upgrade_args}"
    ;;
  *)
    echo "Unexpected resolved backend mode: ${resolved_mode}" >&2
    exit 1
    ;;
esac

echo "Installing backend (mode=${resolved_mode})..."
icp canister install backend \
  -e "${environment}" \
  -m "${resolved_mode}" \
  --wasm "${BACKEND_WASM_PATH}" \
  --args "${backend_args}"

echo "Deployment complete."
icp canister list -e "${environment}"

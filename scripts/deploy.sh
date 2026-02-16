#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(cd -- "${SCRIPT_DIR}/.." && pwd)"
BACKEND_WASM_PATH="${PROJECT_ROOT}/.icp/cache/artifacts/backend"
CHAIN_KEY_TESTING_CANISTER_ID="vrqyr-saaaa-aaaan-qzn4q-cai"

usage() {
  cat <<'EOF'
Usage: scripts/deploy.sh [options]

Deploy frontend and backend canisters to local or public ICP networks.

Backend install modes:
  - install/reinstall expects InitArgs
  - upgrade expects post_upgrade args (defaults to profile-specific RuntimeConfigInput)

Options:
  --environment <name>            ICP environment/network name (default: local)
  --profile <name>                Deployment profile: local|playground|production
                                  Default by environment:
                                    local        -> local
                                    playground   -> playground
                                    ic           -> production
                                    anything else -> production
  --public-playground             Shortcut for --environment playground --profile playground
  --backend-mode <mode>           auto|install|reinstall|upgrade (default: auto)
  --reinstall-backend             Shortcut for --backend-mode reinstall
  --approver <principal>          Approver principal for generated InitArgs (repeatable)
  --init-args-file <path>         File with backend InitArgs (Candid text or hex)
  --upgrade-args <value-or-path>  Upgrade args for backend (overrides profile default)
  -h, --help                      Show this help message
EOF
}

environment="local"
profile=""
backend_mode="auto"
reinstall_backend="false"
init_args_file=""
upgrade_args=""
custom_upgrade_args="false"
declare -a approvers=()

declare -A PROFILE_REQUIRE_SIGNUP=(
  [local]="opt false"
  [playground]="opt false"
  [production]="opt true"
)

declare -A PROFILE_ECDSA_KEY_NAME=(
  [local]="dfx_test_key"
  [playground]="insecure_test_key_1"
  [production]="key_1"
)

declare -A PROFILE_SIGNING_BACKEND=(
  [local]='opt variant { ManagementCanister }'
  [playground]="opt variant { ChainKeyTestingCanister = record { canister_id = principal \"${CHAIN_KEY_TESTING_CANISTER_ID}\" } }"
  [production]='opt variant { ManagementCanister }'
)

is_anonymous_principal() {
  [[ "$1" == "2vxsx-fae" ]]
}

resolve_default_profile() {
  case "$1" in
    local)
      echo "local"
      ;;
    playground)
      echo "playground"
      ;;
    ic)
      echo "production"
      ;;
    *)
      echo "production"
      ;;
  esac
}

validate_profile() {
  case "$1" in
    local|playground|production)
      ;;
    *)
      echo "Invalid --profile: $1" >&2
      echo "Expected one of: local, playground, production" >&2
      exit 1
      ;;
  esac
}

build_runtime_config_input() {
  local selected_profile="$1"
  local signup_default="${PROFILE_REQUIRE_SIGNUP[$selected_profile]}"
  local ecdsa_key_name="${PROFILE_ECDSA_KEY_NAME[$selected_profile]}"
  local signing_backend="${PROFILE_SIGNING_BACKEND[$selected_profile]}"

  printf 'record { require_signup_invite_code = %s; ecdsa_key_name = opt "%s"; signing_backend = %s; }' \
    "${signup_default}" \
    "${ecdsa_key_name}" \
    "${signing_backend}"
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --environment)
      environment="$2"
      shift 2
      ;;
    --profile)
      profile="$2"
      shift 2
      ;;
    --public-playground)
      environment="playground"
      profile="playground"
      shift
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
      custom_upgrade_args="true"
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

if [[ -z "${profile}" ]]; then
  profile="$(resolve_default_profile "${environment}")"
fi
validate_profile "${profile}"

if [[ "${custom_upgrade_args}" == "false" ]]; then
  upgrade_args="(opt $(build_runtime_config_input "${profile}"))"
fi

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

if [[ "${environment}" == "local" ]]; then
  echo "Checking local network (${environment})..."
  icp network status -e "${environment}" >/dev/null
else
  echo "Skipping explicit local network health check for environment ${environment}."
fi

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
  local runtime_config_input
  runtime_config_input="$(build_runtime_config_input "${profile}")"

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

  candid+=" }; config = opt ${runtime_config_input}; })"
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

echo "Installing backend (mode=${resolved_mode}, profile=${profile}, environment=${environment})..."
icp canister install backend \
  -e "${environment}" \
  -m "${resolved_mode}" \
  --wasm "${BACKEND_WASM_PATH}" \
  --args "${backend_args}"

echo "Deployment complete."
icp canister list -e "${environment}"

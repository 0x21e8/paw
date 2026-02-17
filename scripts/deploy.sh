#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(cd -- "${SCRIPT_DIR}/.." && pwd)"
ORIGINAL_PWD="$(pwd)"
BACKEND_WASM_PATH="${PROJECT_ROOT}/.icp/cache/artifacts/backend"
CHAIN_KEY_TESTING_CANISTER_ID="vrqyr-saaaa-aaaan-qzn4q-cai"
DFX_PLAYGROUND_PROJECT_DIR="${PROJECT_ROOT}"
DFX_PLAYGROUND_CONFIG_PATH="${PROJECT_ROOT}/dfx.json"
DFX_PLAYGROUND_CONFIG_CREATED="false"
DFX_PLAYGROUND_CONFIG_BACKUP_PATH=""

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
  --create-cycles <value>         Cycles used for `icp canister create` (default: icp-cli default: 2000000000000; non-playground only)
  --init-args-file <path>         File with backend InitArgs (Candid text or hex)
  --upgrade-args <value-or-path>  Upgrade args for backend (overrides profile default)
  -h, --help                      Show this help message
EOF
}

cleanup_playground_manifest() {
  if [[ "${DFX_PLAYGROUND_CONFIG_CREATED}" != "true" ]]; then
    return
  fi

  if [[ -n "${DFX_PLAYGROUND_CONFIG_BACKUP_PATH}" && -f "${DFX_PLAYGROUND_CONFIG_BACKUP_PATH}" ]]; then
    mv "${DFX_PLAYGROUND_CONFIG_BACKUP_PATH}" "${DFX_PLAYGROUND_CONFIG_PATH}"
  elif [[ -f "${DFX_PLAYGROUND_CONFIG_PATH}" ]]; then
    rm -f "${DFX_PLAYGROUND_CONFIG_PATH}"
  fi
}

trap cleanup_playground_manifest EXIT

environment="local"
profile=""
backend_mode="auto"
reinstall_backend="false"
create_cycles=""
init_args_file=""
upgrade_args=""
custom_upgrade_args="false"

profile_require_signup() {
  case "$1" in
    local|playground)
      printf 'opt false'
      ;;
    production)
      printf 'opt true'
      ;;
    *)
      echo "Unsupported profile for require_signup_invite_code: $1" >&2
      exit 1
      ;;
  esac
}

profile_ecdsa_key_name() {
  case "$1" in
    local)
      printf 'dfx_test_key'
      ;;
    playground)
      printf 'insecure_test_key_1'
      ;;
    production)
      printf 'key_1'
      ;;
    *)
      echo "Unsupported profile for ecdsa_key_name: $1" >&2
      exit 1
      ;;
  esac
}

profile_signing_backend() {
  case "$1" in
    local|production)
      printf 'opt variant { ManagementCanister }'
      ;;
    playground)
      printf 'opt variant { ChainKeyTestingCanister = record { canister_id = principal "%s" } }' \
        "${CHAIN_KEY_TESTING_CANISTER_ID}"
      ;;
    *)
      echo "Unsupported profile for signing_backend: $1" >&2
      exit 1
      ;;
  esac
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
  local signup_default
  local ecdsa_key_name
  local signing_backend

  signup_default="$(profile_require_signup "${selected_profile}")"
  ecdsa_key_name="$(profile_ecdsa_key_name "${selected_profile}")"
  signing_backend="$(profile_signing_backend "${selected_profile}")"

  printf 'record { require_signup_invite_code = %s; ecdsa_key_name = opt "%s"; signing_backend = %s; }' \
    "${signup_default}" \
    "${ecdsa_key_name}" \
    "${signing_backend}"
}

resolve_user_path() {
  local input_path="$1"

  case "${input_path}" in
    /*)
      printf '%s' "${input_path}"
      ;;
    *)
      printf '%s/%s' "${ORIGINAL_PWD}" "${input_path}"
      ;;
  esac
}

build_init_args() {
  local candid="(record {"
  local runtime_config_input
  runtime_config_input="$(build_runtime_config_input "${profile}")"

  candid+=" config = opt ${runtime_config_input}; })"
  printf '%s' "${candid}"
}

create_canister() {
  local canister_name="$1"

  if [[ -n "${create_cycles}" ]]; then
    icp canister create "${canister_name}" -e "${environment}" --cycles "${create_cycles}"
  else
    icp canister create "${canister_name}" -e "${environment}"
  fi
}

write_dfx_playground_manifest() {
  if [[ -f "${DFX_PLAYGROUND_CONFIG_PATH}" ]]; then
    DFX_PLAYGROUND_CONFIG_BACKUP_PATH="${DFX_PLAYGROUND_CONFIG_PATH}.deploy-sh-backup"
    cp "${DFX_PLAYGROUND_CONFIG_PATH}" "${DFX_PLAYGROUND_CONFIG_BACKUP_PATH}"
  fi

  cat > "${DFX_PLAYGROUND_CONFIG_PATH}" <<EOF
{
  "version": 1,
  "canisters": {
    "backend": {
      "type": "custom",
      "candid": "agent-wallet.did",
      "wasm": "target/wasm32-unknown-unknown/release/backend.wasm",
      "build": [
        "cargo build -p backend --target wasm32-unknown-unknown --release --manifest-path Cargo.toml"
      ]
    },
    "frontend": {
      "type": "assets",
      "source": [
        "frontend/dist"
      ],
      "build": [
        "npm --prefix frontend install",
        "npm --prefix frontend run build"
      ]
    }
  }
}
EOF

  DFX_PLAYGROUND_CONFIG_CREATED="true"
}

run_dfx_playground() {
  (
    cd "${DFX_PLAYGROUND_PROJECT_DIR}"
    "$@"
  )
}

extract_canister_id() {
  local raw_output="$1"
  local canister_id=""

  canister_id="$(printf '%s\n' "${raw_output}" | awk 'NF { line = $0 } END { print line }')"
  if [[ -z "${canister_id}" ]]; then
    echo "Failed to resolve canister ID: command returned empty output." >&2
    exit 1
  fi
  if [[ "${canister_id}" =~ [[:space:]] ]]; then
    echo "Invalid canister ID output: '${canister_id}'" >&2
    exit 1
  fi

  printf '%s' "${canister_id}"
}

ensure_playground_canister_id() {
  local canister_name="$1"
  local canister_id_output=""

  if canister_id_output="$(run_dfx_playground dfx canister id "${canister_name}" --playground 2>/dev/null)"; then
    extract_canister_id "${canister_id_output}"
    return 0
  fi

  echo "Reserving canister '${canister_name}' in playground..." >&2
  run_dfx_playground dfx canister create "${canister_name}" --playground
  canister_id_output="$(run_dfx_playground dfx canister id "${canister_name}" --playground)"
  extract_canister_id "${canister_id_output}"
}

deploy_playground_with_dfx() {
  local resolved_mode="${backend_mode}"
  local backend_args=""
  local backend_args_file=""
  local backend_status_output=""
  local possible_args_file=""
  local backend_id=""
  local frontend_id=""
  local -a backend_deploy_cmd=()

  if ! command -v dfx >/dev/null 2>&1; then
    echo "dfx is required for --environment playground but was not found in PATH." >&2
    exit 1
  fi

  if [[ -n "${create_cycles}" ]]; then
    echo "--create-cycles is not supported with --environment playground." >&2
    echo "The playground path uses dfx --playground borrowed canisters." >&2
    exit 1
  fi

  write_dfx_playground_manifest
  backend_id="$(ensure_playground_canister_id backend)"

  if [[ "${resolved_mode}" == "auto" ]]; then
    if backend_status_output="$(run_dfx_playground dfx canister status backend --playground 2>/dev/null)"; then
      if grep -q "Module hash: None" <<<"${backend_status_output}"; then
        resolved_mode="install"
      else
        resolved_mode="upgrade"
      fi
    else
      resolved_mode="install"
    fi
  fi

  case "${resolved_mode}" in
    install|reinstall)
      if [[ -n "${init_args_file}" ]]; then
        backend_args_file="${init_args_file}"
      else
        backend_args="$(build_init_args)"
      fi
      ;;
    upgrade)
      possible_args_file="$(resolve_user_path "${upgrade_args}")"
      if [[ -f "${possible_args_file}" ]]; then
        backend_args_file="${possible_args_file}"
      else
        backend_args="${upgrade_args}"
      fi
      ;;
    *)
      echo "Unexpected resolved backend mode: ${resolved_mode}" >&2
      exit 1
      ;;
  esac

  echo "Deploying frontend with dfx playground..."
  run_dfx_playground env \
    CANISTER_ID_BACKEND="${backend_id}" \
    VITE_BACKEND_CANISTER_ID="${backend_id}" \
    dfx deploy frontend --playground --yes

  echo "Installing backend with dfx playground (mode=${resolved_mode}, profile=${profile})..."
  backend_deploy_cmd=(dfx deploy backend --playground --yes --mode "${resolved_mode}")
  if [[ -n "${backend_args_file}" ]]; then
    backend_deploy_cmd+=(--argument-file "${backend_args_file}")
  else
    backend_deploy_cmd+=(--argument "${backend_args}")
  fi
  run_dfx_playground "${backend_deploy_cmd[@]}"

  backend_id="$(run_dfx_playground dfx canister id backend --playground)"
  frontend_id="$(run_dfx_playground dfx canister id frontend --playground)"

  echo "Deployment complete."
  echo "backend: ${backend_id}"
  echo "frontend: ${frontend_id}"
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
    --create-cycles)
      create_cycles="$2"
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

if [[ -n "${init_args_file}" ]]; then
  init_args_file="$(resolve_user_path "${init_args_file}")"
  if [[ ! -f "${init_args_file}" ]]; then
    echo "--init-args-file not found: ${init_args_file}" >&2
    exit 1
  fi
fi

echo "Checking Node.js version for frontend build tooling..."
"${PROJECT_ROOT}/scripts/run-with-node.sh" true

if [[ "${environment}" == "playground" ]]; then
  deploy_playground_with_dfx
  exit 0
fi

if [[ "${environment}" == "local" ]]; then
  echo "Checking local network (${environment})..."
  icp network status -e "${environment}" >/dev/null
else
  echo "Skipping explicit local network health check for environment ${environment}."
fi

echo "Ensuring canisters exist..."
if [[ -n "${create_cycles}" ]]; then
  echo "Using create cycles: ${create_cycles}"
fi
create_canister backend
create_canister frontend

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

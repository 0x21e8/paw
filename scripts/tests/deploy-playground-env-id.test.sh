#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(cd -- "${SCRIPT_DIR}/../.." && pwd)"

workdir="$(mktemp -d)"
trap 'rm -rf "${workdir}"' EXIT

fake_bin="${workdir}/bin"
mkdir -p "${fake_bin}"
log_file="${workdir}/dfx.log"
state_file="${workdir}/backend-created"
env_capture_file="${workdir}/frontend-env.txt"

cat > "${fake_bin}/dfx" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail

log_file="${FAKE_DFX_LOG_FILE:?missing FAKE_DFX_LOG_FILE}"
state_file="${FAKE_DFX_STATE_FILE:?missing FAKE_DFX_STATE_FILE}"
env_capture_file="${FAKE_DFX_ENV_CAPTURE_FILE:?missing FAKE_DFX_ENV_CAPTURE_FILE}"

printf 'dfx %s\n' "$*" >> "${log_file}"

if [[ "$1" == "canister" && "$2" == "id" && "$3" == "backend" && "$4" == "--playground" ]]; then
  if [[ -f "${state_file}" ]]; then
    printf 'mdwwn-niaaa-aaaab-qabta-cai\n'
    exit 0
  fi
  exit 1
fi

if [[ "$1" == "canister" && "$2" == "create" && "$3" == "backend" && "$4" == "--playground" ]]; then
  : > "${state_file}"
  exit 0
fi

if [[ "$1" == "canister" && "$2" == "status" && "$3" == "backend" && "$4" == "--playground" ]]; then
  printf 'Module hash: None\n'
  exit 0
fi

if [[ "$1" == "deploy" && "$2" == "frontend" && "$3" == "--playground" && "$4" == "--yes" ]]; then
  printf 'CANISTER_ID_BACKEND=%s\n' "${CANISTER_ID_BACKEND:-}" > "${env_capture_file}"
  printf 'VITE_BACKEND_CANISTER_ID=%s\n' "${VITE_BACKEND_CANISTER_ID:-}" >> "${env_capture_file}"
  exit 0
fi

if [[ "$1" == "deploy" && "$2" == "backend" && "$3" == "--playground" && "$4" == "--yes" ]]; then
  exit 0
fi

if [[ "$1" == "canister" && "$2" == "id" && "$3" == "frontend" && "$4" == "--playground" ]]; then
  printf 't63gs-up777-77776-aaaba-cai\n'
  exit 0
fi

printf 'Unexpected fake dfx invocation: %s\n' "$*" >&2
exit 1
STUB
chmod +x "${fake_bin}/dfx"

export FAKE_DFX_LOG_FILE="${log_file}"
export FAKE_DFX_STATE_FILE="${state_file}"
export FAKE_DFX_ENV_CAPTURE_FILE="${env_capture_file}"

PATH="${fake_bin}:${PATH}" "${PROJECT_ROOT}/scripts/deploy.sh" --environment playground --profile playground >/dev/null

if [[ ! -f "${env_capture_file}" ]]; then
  echo "did not capture frontend deploy env"
  exit 1
fi

expected='mdwwn-niaaa-aaaab-qabta-cai'
actual_canister_id="$(sed -n 's/^CANISTER_ID_BACKEND=//p' "${env_capture_file}")"
actual_vite_id="$(sed -n 's/^VITE_BACKEND_CANISTER_ID=//p' "${env_capture_file}")"

if [[ "${actual_canister_id}" != "${expected}" ]]; then
  echo "CANISTER_ID_BACKEND mismatch"
  echo "expected: ${expected}"
  echo "actual:   ${actual_canister_id}"
  exit 1
fi

if [[ "${actual_vite_id}" != "${expected}" ]]; then
  echo "VITE_BACKEND_CANISTER_ID mismatch"
  echo "expected: ${expected}"
  echo "actual:   ${actual_vite_id}"
  exit 1
fi

echo "ok"

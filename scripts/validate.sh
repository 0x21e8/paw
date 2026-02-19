#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(cd -- "${SCRIPT_DIR}/.." && pwd)"

if [[ $# -lt 1 ]]; then
  cat <<'EOF' >&2
Usage: scripts/validate.sh <mode> [options]

Modes:
  fast      Run quick local gate (format/lint + changed-scope tests)
  full      Run full local gate (format/lint + all tests + sdk/frontend checks)
  security  Run dependency/security audits
  release   Run full + security + coverage + mutation tests

Options:
  --staged             Use staged file set for changed-scope checks (fast mode)
  --working-tree       Use working tree file set for changed-scope checks (fast mode)
  --run-ignored-e2e    Include ignored e2e_x402_real_http test in full/release

Environment:
  AGENT_WALLET_STRICT_OPTIONAL_TOOLS=1  Fail if optional tools are missing
EOF
  exit 1
fi

mode="$1"
shift

staged="false"
working_tree="false"
run_ignored_e2e="false"
strict_optional_tools="${AGENT_WALLET_STRICT_OPTIONAL_TOOLS:-0}"
pocket_ic_server_pid=""
pocket_ic_server_port_file=""
pocket_ic_server_log_file=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    --staged)
      staged="true"
      shift
      ;;
    --working-tree)
      working_tree="true"
      shift
      ;;
    --run-ignored-e2e)
      run_ignored_e2e="true"
      shift
      ;;
    *)
      echo "validate: unknown option '$1'" >&2
      exit 1
      ;;
  esac
done

if [[ "${staged}" == "true" && "${working_tree}" == "true" ]]; then
  echo "validate: --staged and --working-tree are mutually exclusive" >&2
  exit 1
fi

cd "${PROJECT_ROOT}"

log() {
  echo "validate[${mode}]: $*"
}

cleanup_pocket_ic_server() {
  if [[ -n "${pocket_ic_server_pid}" ]]; then
    kill "${pocket_ic_server_pid}" >/dev/null 2>&1 || true
    wait "${pocket_ic_server_pid}" >/dev/null 2>&1 || true
  fi
  if [[ -n "${pocket_ic_server_port_file}" ]]; then
    rm -f "${pocket_ic_server_port_file}" || true
  fi
  if [[ -n "${pocket_ic_server_log_file}" ]]; then
    rm -f "${pocket_ic_server_log_file}" || true
  fi
}

trap cleanup_pocket_ic_server EXIT

have_cmd() {
  command -v "$1" >/dev/null 2>&1
}

have_cargo_subcommand() {
  cargo "$1" --version >/dev/null 2>&1
}

resolve_pocket_ic_version() {
  sed -nE 's/^pocket-ic[[:space:]]*=[[:space:]]*"([^"]+)".*/\1/p' Cargo.toml | head -n 1
}

resolve_pocket_ic_bin() {
  if [[ -n "${POCKET_IC_BIN:-}" ]]; then
    printf '%s\n' "${POCKET_IC_BIN}"
    return 0
  fi

  local version
  version="$(resolve_pocket_ic_version)"
  if [[ -z "${version}" ]]; then
    return 0
  fi

  local candidate="${TMPDIR:-/tmp}/pocket-ic-server-${version}/pocket-ic"
  if [[ -x "${candidate}" ]]; then
    printf '%s\n' "${candidate}"
  fi
}

start_shared_pocket_ic_server() {
  if [[ -n "${AGENT_WALLET_POCKET_IC_SERVER_URL:-}" ]]; then
    return 0
  fi
  if [[ -n "${POCKET_IC_SERVER_URL:-}" ]]; then
    export AGENT_WALLET_POCKET_IC_SERVER_URL="${POCKET_IC_SERVER_URL}"
    return 0
  fi
  if [[ -n "${pocket_ic_server_pid}" ]]; then
    return 0
  fi

  local pocket_ic_bin
  pocket_ic_bin="$(resolve_pocket_ic_bin)"
  if [[ -z "${pocket_ic_bin}" ]]; then
    log "POCKET_IC_BIN not set and cached PocketIC binary not found; tests will use in-process PocketIC startup"
    return 0
  fi
  if [[ ! -x "${pocket_ic_bin}" ]]; then
    echo "validate: POCKET_IC_BIN path is not executable: ${pocket_ic_bin}" >&2
    exit 1
  fi

  local startup_timeout_secs="${AGENT_WALLET_POCKET_IC_BOOT_TIMEOUT_SECS:-20}"
  local ttl_secs="${AGENT_WALLET_POCKET_IC_TTL_SECS:-300}"
  pocket_ic_server_port_file="$(mktemp "${TMPDIR:-/tmp}/agent-wallet-pocket-ic-port.XXXXXX")"
  rm -f "${pocket_ic_server_port_file}"
  pocket_ic_server_log_file="$(mktemp "${TMPDIR:-/tmp}/agent-wallet-pocket-ic-log.XXXXXX")"

  "${pocket_ic_bin}" \
    --port-file "${pocket_ic_server_port_file}" \
    --ttl "${ttl_secs}" \
    >"${pocket_ic_server_log_file}" 2>&1 &
  pocket_ic_server_pid="$!"

  local deadline=$((SECONDS + startup_timeout_secs))
  local port=""
  while (( SECONDS < deadline )); do
    if [[ -s "${pocket_ic_server_port_file}" ]]; then
      port="$(tr -d '[:space:]' < "${pocket_ic_server_port_file}")"
      if [[ "${port}" =~ ^[0-9]+$ ]]; then
        break
      fi
      port=""
    fi

    if ! kill -0 "${pocket_ic_server_pid}" >/dev/null 2>&1; then
      echo "validate: shared PocketIC server failed to start." >&2
      tail -n 40 "${pocket_ic_server_log_file}" >&2 || true
      exit 1
    fi
    sleep 0.05
  done

  if [[ -z "${port}" ]]; then
    echo "validate: timed out waiting ${startup_timeout_secs}s for shared PocketIC server startup." >&2
    tail -n 40 "${pocket_ic_server_log_file}" >&2 || true
    exit 1
  fi

  export AGENT_WALLET_POCKET_IC_SERVER_URL="http://127.0.0.1:${port}"
  export POCKET_IC_SERVER_URL="${AGENT_WALLET_POCKET_IC_SERVER_URL}"
  log "started shared PocketIC server at ${AGENT_WALLET_POCKET_IC_SERVER_URL}"
}

require_command() {
  local cmd="$1"
  local guidance="$2"
  if have_cmd "${cmd}"; then
    return 0
  fi
  echo "validate: required command '${cmd}' not found. ${guidance}" >&2
  exit 1
}

handle_optional_missing() {
  local tool="$1"
  local install_hint="$2"
  if [[ "${strict_optional_tools}" == "1" ]]; then
    echo "validate: optional tool '${tool}' is required in strict mode. ${install_hint}" >&2
    exit 1
  fi
  log "skipping '${tool}' (${install_hint})"
}

enable_rust_acceleration() {
  if have_cmd sccache; then
    export RUSTC_WRAPPER="${RUSTC_WRAPPER:-sccache}"
    export SCCACHE_CACHE_SIZE="${SCCACHE_CACHE_SIZE:-10G}"
    log "enabled sccache via RUSTC_WRAPPER=${RUSTC_WRAPPER}"
  fi
}

rust_test_runner() {
  if have_cargo_subcommand nextest; then
    printf 'nextest'
  else
    printf 'cargo'
  fi
}

run_rust_full_tests() {
  local test_path
  local target

  start_shared_pocket_ic_server

  log "running cargo test --lib --all-features"
  cargo test --lib --all-features
  log "running cargo test --doc --all-features"
  cargo test --doc --all-features

  for test_path in tests/*.rs; do
    target="$(basename "${test_path}" .rs)"
    log "running cargo test --test ${target} --all-features -- --test-threads 1"
    cargo test --test "${target}" --all-features -- --test-threads 1
  done
}

run_rust_smoke_tests() {
  local runner
  runner="$(rust_test_runner)"
  if [[ "${runner}" == "nextest" ]]; then
    log "running rust smoke suite via cargo nextest --lib"
    cargo nextest run --lib --all-features
  else
    log "running rust smoke suite via cargo test --lib"
    cargo test --lib --all-features
  fi
}

run_rust_test_target() {
  local target="$1"
  start_shared_pocket_ic_server
  log "running mapped integration target '${target}' via cargo test"
  cargo test --test "${target}" --all-features -- --test-threads 1
}

collect_changed_files() {
  if [[ "${staged}" == "true" ]]; then
    git diff --cached --name-only --diff-filter=ACMR
    return
  fi
  if [[ "${working_tree}" == "true" ]]; then
    git diff --name-only --diff-filter=ACMR
    return
  fi
  git diff --cached --name-only --diff-filter=ACMR
}

run_format_and_lint() {
  log "running cargo fmt --all -- --check"
  cargo fmt --all -- --check
  log "running cargo clippy --all-targets --all-features -- -D warnings"
  cargo clippy --all-targets --all-features -- -D warnings
}

run_candid_generation() {
  log "generating candid from rust canister wasm"
  ./scripts/generate-candid.sh backend agent-wallet.did
}

run_frontend_tests() {
  log "running frontend test/typecheck"
  npm --prefix frontend test
}

run_frontend_build() {
  log "running frontend build"
  npm --prefix frontend run build
}

run_sdk_tests() {
  log "running sdk tests"
  npm --prefix agent-wallet-sdk test
}

run_script_tests() {
  log "running shell script regression tests"
  bash scripts/tests/deploy-playground-env-id.test.sh
}

run_changed_scope_rust_tests() {
  mapped_test_files=()
  selector_args=()
  if [[ "${staged}" == "true" ]]; then
    selector_args+=("--staged")
  fi
  if [[ "${working_tree}" == "true" ]]; then
    selector_args+=("--working-tree")
  fi

  while IFS= read -r line; do
    if [[ -n "${line}" ]]; then
      mapped_test_files+=("${line}")
    fi
  done < <(
    bash "${SCRIPT_DIR}/run-with-node.sh" node "${SCRIPT_DIR}/select-rust-tests.mjs" "${selector_args[@]}"
  )

  if [[ ${#mapped_test_files[@]} -eq 0 ]]; then
    log "no mapped rust integration tests from ARK index; falling back to rust smoke suite"
    run_rust_smoke_tests
    return
  fi

  seen_targets=()
  for test_file in "${mapped_test_files[@]}"; do
    local_target="$(basename "${test_file}" .rs)"
    if [[ ${#seen_targets[@]} -gt 0 ]] && [[ " ${seen_targets[*]} " == *" ${local_target} "* ]]; then
      continue
    fi
    seen_targets+=("${local_target}")
    run_rust_test_target "${local_target}"
  done
}

run_fast_mode() {
  local rust_changed="false"
  local sdk_changed="false"
  local frontend_changed="false"
  local scripts_changed="false"
  changed_files=()
  while IFS= read -r line; do
    if [[ -n "${line}" ]]; then
      changed_files+=("${line}")
    fi
  done < <(collect_changed_files)

  if [[ ${#changed_files[@]} -eq 0 ]]; then
    log "no changed files detected; running rust smoke suite as a safety baseline"
    run_rust_smoke_tests
    return
  fi

  for file in "${changed_files[@]}"; do
    case "${file}" in
      src/*.rs|tests/*.rs|Cargo.toml|Cargo.lock|agent-wallet.did|scripts/generate-candid.sh)
        rust_changed="true"
        ;;
    esac
    case "${file}" in
      agent-wallet-sdk/*)
        sdk_changed="true"
        ;;
    esac
    case "${file}" in
      frontend/*)
        frontend_changed="true"
        ;;
    esac
    case "${file}" in
      scripts/*.sh|scripts/tests/*)
        scripts_changed="true"
        ;;
    esac
  done

  if [[ "${rust_changed}" == "true" ]]; then
    run_format_and_lint
    run_changed_scope_rust_tests
  fi

  if [[ "${sdk_changed}" == "true" ]]; then
    run_sdk_tests
  fi

  if [[ "${frontend_changed}" == "true" ]]; then
    run_frontend_tests
  fi

  if [[ "${scripts_changed}" == "true" ]]; then
    run_script_tests
  fi

  if [[ "${rust_changed}" != "true" && "${sdk_changed}" != "true" && "${frontend_changed}" != "true" && "${scripts_changed}" != "true" ]]; then
    log "no rust/sdk/frontend/scripts scope changes detected; no additional fast checks required"
  fi
}

run_security_mode() {
  if have_cargo_subcommand audit; then
    log "running cargo audit"
    cargo audit
  else
    handle_optional_missing "cargo-audit" "install with: cargo install cargo-audit"
  fi

  if have_cargo_subcommand deny; then
    log "running cargo deny check advisories bans licenses"
    cargo deny check advisories bans licenses
  else
    handle_optional_missing "cargo-deny" "install with: cargo install cargo-deny"
  fi
}

run_coverage_gate() {
  if have_cargo_subcommand llvm-cov; then
    log "running coverage gate via cargo llvm-cov"
    cargo llvm-cov --all-features --lcov --output-path target/llvm-cov/lcov.info
  else
    handle_optional_missing "cargo-llvm-cov" "install with: cargo install cargo-llvm-cov"
  fi
}

run_mutation_gate() {
  if have_cargo_subcommand mutants; then
    log "running mutation gate via cargo mutants (critical policy/x402 modules)"
    cargo mutants \
      --file src/domain/policy.rs \
      --file src/domain/request.rs \
      --file src/domain/execution.rs \
      --file src/domain/x402.rs
  else
    handle_optional_missing "cargo-mutants" "install with: cargo install cargo-mutants"
  fi
}

run_full_mode() {
  run_candid_generation
  run_format_and_lint
  run_rust_full_tests
  run_sdk_tests
  run_frontend_tests
  run_frontend_build
  run_script_tests

  if [[ "${run_ignored_e2e}" == "true" ]]; then
    start_shared_pocket_ic_server
    log "running ignored e2e x402 test"
    cargo test --test e2e_x402_real_http --all-features -- --ignored --nocapture --test-threads 1
  fi
}

require_command cargo "Install Rust and Cargo first."
require_command npm "Install Node.js/npm first."

enable_rust_acceleration

case "${mode}" in
  fast)
    run_fast_mode
    ;;
  full)
    run_full_mode
    ;;
  security)
    run_security_mode
    ;;
  release)
    run_full_mode
    run_security_mode
    run_coverage_gate
    run_mutation_gate
    ;;
  *)
    echo "validate: unknown mode '${mode}'" >&2
    exit 1
    ;;
esac

log "completed successfully"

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

have_cmd() {
  command -v "$1" >/dev/null 2>&1
}

have_cargo_subcommand() {
  cargo "$1" --version >/dev/null 2>&1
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
  local runner
  runner="$(rust_test_runner)"
  if [[ "${runner}" == "nextest" ]]; then
    log "running cargo nextest (all targets, all features)"
    cargo nextest run --all-targets --all-features
  else
    log "running cargo test (all targets, all features)"
    cargo test --all-targets --all-features
  fi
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
  local runner
  runner="$(rust_test_runner)"
  if [[ "${runner}" == "nextest" ]]; then
    log "running mapped integration target '${target}' via cargo nextest"
    cargo nextest run --test "${target}" --all-features
  else
    log "running mapped integration target '${target}' via cargo test"
    cargo test --test "${target}" --all-features
  fi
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
  npm --prefix frontend build
}

run_sdk_tests() {
  log "running sdk tests"
  npm --prefix agent-wallet-sdk test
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

  if [[ "${rust_changed}" != "true" && "${sdk_changed}" != "true" && "${frontend_changed}" != "true" ]]; then
    log "no rust/sdk/frontend scope changes detected; no additional fast checks required"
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

  if [[ "${run_ignored_e2e}" == "true" ]]; then
    log "running ignored e2e x402 test"
    cargo test --test e2e_x402_real_http -- --ignored --nocapture --test-threads 1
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
